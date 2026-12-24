//! Tiny `MAVLink` simulator for local UI development.
//!
//! Run `cargo run -p carteuv-common-link --example sim` and then start `CarteUV`.
//! The example broadcasts to `udpout:127.0.0.1:14550` and follows a short
//! circular path around Kyiv.
//!
//! Only one simulator instance can publish to a given UDP port: a TCP listener
//! on the same port acts as a cross-platform instance lock. Two simulators send
//! interleaved positions, which makes the vehicle marker and trails jump.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::needless_update
)]

use std::{
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::Context as _;
use mavlink::{
    AsyncConnection, AsyncMavConnection, MavHeader,
    dialects::ardupilotmega::{
        ATTITUDE_DATA, BATTERY_STATUS_DATA, COMMAND_ACK_DATA, GLOBAL_POSITION_INT_DATA,
        GPS_RAW_INT_DATA, GPS2_RAW_DATA, HEARTBEAT_DATA, HOME_POSITION_DATA, MISSION_ACK_DATA,
        MISSION_ITEM_INT_DATA, MavAutopilot, MavCmd, MavFrame, MavMessage, MavMissionResult,
        MavModeFlag, MavResult, MavState, MavType, NAV_CONTROLLER_OUTPUT_DATA, PARAM_VALUE_DATA,
        STATUSTEXT_DATA, VFR_HUD_DATA,
    },
    types::CharArray,
};
use tokio::time;

use carteuv_common_link::{mission::count_message, text::char_array as char_array_string};

const SYSTEM_ID: u8 = 1;
const COMPONENT_ID: u8 = 1;
const HOME_LAT: f64 = 50.450_1;
const HOME_LON: f64 = 30.523_4;
const HOME_ALT: f32 = 150.0;
static SEQUENCE: AtomicU8 = AtomicU8::new(0);
const MISSION: [(f64, f64, f32); 5] = [
    (HOME_LAT + 0.000_8, HOME_LON - 0.000_6, 60.0),
    (HOME_LAT + 0.001_2, HOME_LON + 0.000_4, 60.0),
    (HOME_LAT + 0.000_2, HOME_LON + 0.001_0, 70.0),
    (HOME_LAT - 0.000_8, HOME_LON + 0.000_5, 70.0),
    (HOME_LAT - 0.000_6, HOME_LON - 0.000_8, 55.0),
];

const SIM_PARAMS: [(&str, f32); 16] = [
    ("SYSID_THISMAV", 1.0),
    ("WPNAV_SPEED", 500.0),
    ("RTL_ALT", 1500.0),
    ("BATT_CAPACITY", 5200.0),
    ("BATT_AMP_PERVLT", 18.0),
    ("BATT4_MONITOR", 1.0),
    ("INS_ACCOFFS_X", 0.1),
    ("INS_ACCOFFS_Y", -0.2),
    ("INS_ACCOFFS_Z", 0.3),
    ("INS_ACCSCAL_X", 1.0),
    ("INS_ACCSCAL_Y", 1.0),
    ("INS_ACCSCAL_Z", 1.0),
    ("INS_GYROFFS_X", 0.01),
    ("INS_GYROFFS_Y", -0.01),
    ("INS_GYROFFS_Z", 0.02),
    ("INS_USE", 1.0),
];

#[allow(clippy::too_many_lines)]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port: u16 = match std::env::var("CARTEUV_SIM_PORT") {
        Ok(value) => value
            .parse()
            .with_context(|| format!("invalid CARTEUV_SIM_PORT value: {value}"))?,
        Err(_) => 14550,
    };
    let url = format!("udpout:127.0.0.1:{port}");

    // TCP and UDP ports are separate namespaces. Holding a TCP listener on the
    // same port gives us a cross-platform lock that is released automatically
    // if the process exits or crashes.
    let _instance_lock = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .with_context(|| {
            format!(
                "another CarteUV simulator is already using port {port}; stop it before starting another"
            )
        })?;

    let connection = Arc::new(mavlink::connect_async::<MavMessage>(&url).await?);
    let armed = Arc::new(AtomicBool::new(true));
    let custom_mode = Arc::new(AtomicU32::new(3));
    let param_values = Arc::new(Mutex::new(SIM_PARAMS.map(|(_, value)| value)));
    let receive_connection = Arc::clone(&connection);
    let receive_armed = Arc::clone(&armed);
    let receive_mode = Arc::clone(&custom_mode);
    let receive_params = Arc::clone(&param_values);

    tokio::spawn(async move {
        loop {
            match receive_connection.recv().await {
                Ok((_header, MavMessage::COMMAND_LONG(data))) => {
                    let result = match data.command {
                        MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => {
                            receive_armed.store(data.param1 > 0.5, Ordering::Relaxed);
                            MavResult::MAV_RESULT_ACCEPTED
                        }
                        MavCmd::MAV_CMD_DO_SET_MODE => {
                            let custom_mode_flag = (data.param1.round() as u32) & 1 != 0;
                            if custom_mode_flag && data.param2.is_finite() && data.param2 >= 0.0 {
                                receive_mode.store(data.param2 as u32, Ordering::Relaxed);
                                MavResult::MAV_RESULT_ACCEPTED
                            } else {
                                MavResult::MAV_RESULT_FAILED
                            }
                        }
                        _ => MavResult::MAV_RESULT_UNSUPPORTED,
                    };

                    let ack = MavMessage::COMMAND_ACK(COMMAND_ACK_DATA {
                        command: data.command,
                        result,
                    });
                    send_sim_message(&receive_connection, &ack).await;
                }
                Ok((_header, MavMessage::PARAM_SET(data))) => {
                    let name = char_array_string(&data.param_id);

                    let Some(index) = SIM_PARAMS.iter().position(|(param, _)| *param == name)
                    else {
                        tracing::debug!(name, "simulator ignoring PARAM_SET for unknown parameter");
                        continue;
                    };

                    match receive_params.lock() {
                        Ok(mut values) => values[index] = data.param_value,
                        Err(poisoned) => poisoned.into_inner()[index] = data.param_value,
                    }

                    let message = MavMessage::PARAM_VALUE(PARAM_VALUE_DATA {
                        param_id: data.param_id,
                        param_value: data.param_value,
                        param_type:
                            mavlink::dialects::ardupilotmega::MavParamType::MAV_PARAM_TYPE_REAL32,
                        param_count: SIM_PARAMS.len() as u16,
                        param_index: index as u16,
                    });
                    send_sim_message(&receive_connection, &message).await;
                }
                Ok((header, MavMessage::MISSION_REQUEST_LIST(_))) => {
                    let Some(target_system) = target_system(header) else {
                        continue;
                    };
                    let message =
                        count_message(MISSION.len() as u16, target_system, header.component_id);
                    send_sim_message(&receive_connection, &message).await;
                }
                Ok((header, MavMessage::MISSION_REQUEST_INT(data))) => {
                    let Some(target_system) = target_system(header) else {
                        continue;
                    };

                    if let Some(&(lat, lon, alt)) = MISSION.get(data.seq as usize) {
                        let message = MavMessage::MISSION_ITEM_INT(MISSION_ITEM_INT_DATA {
                            x: (lat * 10_000_000.0) as i32,
                            y: (lon * 10_000_000.0) as i32,
                            z: alt,
                            seq: data.seq,
                            command: MavCmd::MAV_CMD_NAV_WAYPOINT,
                            target_system,
                            target_component: header.component_id,
                            frame: MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT,
                            current: 0,
                            autocontinue: 1,
                            ..Default::default()
                        });
                        send_sim_message(&receive_connection, &message).await;
                    } else {
                        let message = MavMessage::MISSION_ACK(MISSION_ACK_DATA {
                            target_system,
                            target_component: header.component_id,
                            mavtype: MavMissionResult::MAV_MISSION_INVALID,
                        });
                        send_sim_message(&receive_connection, &message).await;
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::debug!(error = ?error, "simulator receive failed");
                    time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    });

    let mut interval = time::interval(Duration::from_millis(500));
    let started = time::Instant::now();
    let mut status_index = 0_usize;

    println!("simulating MAVLink on {url}");
    let video_streams = Arc::new(std::sync::Mutex::new(spawn_video_streams()));
    spawn_video_shutdown(Arc::clone(&video_streams));

    loop {
        interval.tick().await;

        if let Ok(mut streams) = video_streams.lock() {
            streams.reap();
        }
        let elapsed = started.elapsed().as_secs_f64();
        let angle = elapsed * 0.12;
        let radius = 0.000_45;
        let lat = HOME_LAT + radius * angle.sin();
        let lon = HOME_LON + radius * angle.cos() * 0.65;
        let alt = HOME_ALT + 8.0 * (angle * 2.0).sin() as f32;
        let heading = (90.0 - angle.to_degrees()).rem_euclid(360.0) as f32;
        let header = MavHeader {
            system_id: u32::from(SYSTEM_ID),
            component_id: COMPONENT_ID,
            sequence: next_sequence(),
        };
        let sequence = header.sequence;

        let base_mode = if armed.load(Ordering::Relaxed) {
            MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED
        } else {
            MavModeFlag::empty()
        };
        let messages = vec![
            MavMessage::HEARTBEAT(HEARTBEAT_DATA {
                custom_mode: custom_mode.load(Ordering::Relaxed),
                mavtype: MavType::MAV_TYPE_QUADROTOR,
                autopilot: MavAutopilot::MAV_AUTOPILOT_ARDUPILOTMEGA,
                base_mode,
                system_status: MavState::MAV_STATE_ACTIVE,
                mavlink_version: 3,
            }),
            MavMessage::GLOBAL_POSITION_INT(GLOBAL_POSITION_INT_DATA {
                time_boot_ms: started.elapsed().as_millis() as u32,
                lat: (lat * 10_000_000.0) as i32,
                lon: (lon * 10_000_000.0) as i32,
                alt: (alt * 1000.0) as i32,
                relative_alt: ((alt - HOME_ALT) * 1000.0) as i32,
                hdg: (heading * 100.0) as u16,
                ..Default::default()
            }),
            MavMessage::GPS_RAW_INT(GPS_RAW_INT_DATA {
                time_usec: started.elapsed().as_micros() as u64,
                fix_type: mavlink::dialects::ardupilotmega::GpsFixType::GPS_FIX_TYPE_3D_FIX,
                lat: (lat * 10_000_000.0) as i32,
                lon: (lon * 10_000_000.0) as i32,
                alt: (alt * 1000.0) as i32,
                eph: 85,
                epv: 120,
                vel: 500,
                cog: (heading * 100.0) as u16,
                satellites_visible: 17,
                ..Default::default()
            }),
            MavMessage::GPS2_RAW(GPS2_RAW_DATA {
                time_usec: started.elapsed().as_micros() as u64,
                fix_type: mavlink::dialects::ardupilotmega::GpsFixType::GPS_FIX_TYPE_3D_FIX,
                lat: ((lat + 0.000_03) * 10_000_000.0) as i32,
                lon: ((lon - 0.000_03) * 10_000_000.0) as i32,
                alt: ((alt + 1.5) * 1000.0) as i32,
                eph: 105,
                epv: 150,
                vel: 500,
                cog: (heading * 100.0) as u16,
                satellites_visible: 14,
                ..Default::default()
            }),
            MavMessage::HOME_POSITION(HOME_POSITION_DATA {
                latitude: (HOME_LAT * 10_000_000.0) as i32,
                longitude: (HOME_LON * 10_000_000.0) as i32,
                altitude: (HOME_ALT * 1000.0) as i32,
                ..Default::default()
            }),
            MavMessage::ATTITUDE(ATTITUDE_DATA {
                time_boot_ms: started.elapsed().as_millis() as u32,
                roll: 0.03 * (elapsed * 1.7).sin() as f32,
                pitch: 0.02 * (elapsed * 1.1).cos() as f32,
                yaw: heading.to_radians(),
                ..Default::default()
            }),
            MavMessage::VFR_HUD(VFR_HUD_DATA {
                airspeed: 5.2,
                groundspeed: 5.0,
                heading: heading as i16,
                throttle: 42,
                alt,
                climb: 0.4,
            }),
            MavMessage::NAV_CONTROLLER_OUTPUT(NAV_CONTROLLER_OUTPUT_DATA {
                nav_roll: 1.2,
                nav_pitch: -0.4,
                nav_bearing: heading as i16,
                target_bearing: heading as i16,
                wp_dist: 120,
                alt_error: 1.5,
                aspd_error: 0.2,
                xtrack_error: -0.3,
                ..Default::default()
            }),
            MavMessage::BATTERY_STATUS(BATTERY_STATUS_DATA {
                id: 0,
                temperature: 250,
                voltages: [4100, 4110, 4090, 4105, 0, 0, 0, 0, 0, 0],
                current_battery: 1250,
                current_consumed: 120,
                battery_remaining: 87,
                ..Default::default()
            }),
            // Deliberately report a second battery with no cells; the UI must
            // not show it as an active battery.
            MavMessage::BATTERY_STATUS(BATTERY_STATUS_DATA {
                id: 1,
                voltages: [0; 10],
                current_battery: -1,
                battery_remaining: -1,
                ..Default::default()
            }),
        ];

        for message in messages {
            connection.send(&header, &message).await?;
        }

        if sequence.is_multiple_of(8) {
            let labels = [
                "CarteUV simulator active",
                "GPS1 and GPS2 trails are separate",
                "Forward targets mirror this stream",
            ];
            let text = labels[status_index % labels.len()];
            status_index += 1;
            connection
                .send(
                    &header,
                    &MavMessage::STATUSTEXT(STATUSTEXT_DATA {
                        severity: mavlink::dialects::ardupilotmega::MavSeverity::MAV_SEVERITY_INFO,
                        text: char_array(text),
                        ..Default::default()
                    }),
                )
                .await?;
        }

        if sequence.is_multiple_of(10) {
            let values = match param_values.lock() {
                Ok(values) => *values,
                Err(poisoned) => *poisoned.into_inner(),
            };

            for (index, (name, _)) in SIM_PARAMS.iter().enumerate() {
                connection
                    .send(
                        &header,
                        &MavMessage::PARAM_VALUE(PARAM_VALUE_DATA {
                            param_id: char_array(name),
                            param_value: values[index],
                            param_type:
                                mavlink::dialects::ardupilotmega::MavParamType::MAV_PARAM_TYPE_REAL32,
                            param_count: SIM_PARAMS.len() as u16,
                            param_index: index as u16,
                        }),
                    )
                    .await?;
            }
        }
    }
}

fn next_sequence() -> u8 {
    SEQUENCE.fetch_add(1, Ordering::Relaxed)
}

fn target_system(header: MavHeader) -> Option<u8> {
    match u8::try_from(header.system_id) {
        Ok(system_id) if system_id != 0 => Some(system_id),
        _ => {
            tracing::warn!(
                system_id = header.system_id,
                "simulator cannot address a mission response to this requester"
            );
            None
        }
    }
}

async fn send_sim_message(connection: &Arc<AsyncConnection<MavMessage>>, message: &MavMessage) {
    let header = MavHeader {
        system_id: u32::from(SYSTEM_ID),
        component_id: COMPONENT_ID,
        sequence: next_sequence(),
    };

    if let Err(error) = connection.send(&header, message).await {
        tracing::debug!(error = ?error, "simulator mission response failed");
    }
}

struct VideoStreams(Vec<(u16, &'static str, Child)>);

impl VideoStreams {
    fn stop(&mut self) {
        for (_, _, child) in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.0.clear();
    }

    fn reap(&mut self) {
        self.0
            .retain_mut(|(port, codec, child)| match child.try_wait() {
                Ok(Some(status)) => {
                    println!("video test stream {codec} on port {port} exited ({status})");
                    false
                }
                Ok(None) => true,
                Err(error) => {
                    println!(
                        "video test stream {codec} on port {port} could not be polled ({error})"
                    );
                    let _ = child.kill();
                    let _ = child.wait();
                    false
                }
            });
    }
}

impl Drop for VideoStreams {
    fn drop(&mut self) {
        self.stop();
    }
}

fn spawn_video_shutdown(streams: Arc<std::sync::Mutex<VideoStreams>>) {
    tokio::spawn(async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};

            if let Ok(mut terminate) = signal(SignalKind::terminate()) {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = terminate.recv() => {}
                }
            } else {
                let _ = tokio::signal::ctrl_c().await;
            }
        }

        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }

        let streams = Arc::clone(&streams);
        let _ = tokio::task::spawn_blocking(move || match streams.lock() {
            Ok(mut streams) => streams.stop(),
            Err(poisoned) => poisoned.into_inner().stop(),
        })
        .await;
        std::process::exit(0);
    });
}

fn spawn_video_streams() -> VideoStreams {
    if std::env::var("CARTEUV_SIM_VIDEO")
        .is_ok_and(|value| matches!(value.as_str(), "0" | "false" | "off"))
    {
        return VideoStreams(Vec::new());
    }

    let base_port = std::env::var("CARTEUV_SIM_VIDEO_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(5600);

    if base_port > 65534 {
        println!("CARTEUV_SIM_VIDEO_PORT must leave room for two ports (maximum 65534)");
        return VideoStreams(Vec::new());
    }

    let streams = [
        (base_port, "H264", "ball", "x264enc", "rtph264pay"),
        (base_port + 1, "H265", "smpte", "x265enc", "rtph265pay"),
    ];
    let mut children = Vec::new();
    let mut started = Vec::new();

    for (port, codec, pattern, encoder, payloader) in streams {
        let port_arg = format!("port={port}");
        let result = Command::new("gst-launch-1.0")
            .args([
                "-q",
                "videotestsrc",
                "is-live=true",
                &format!("pattern={pattern}"),
                "!",
                "video/x-raw,width=640,height=360,framerate=30/1",
                "!",
                encoder,
                "tune=zerolatency",
                "speed-preset=ultrafast",
                "key-int-max=12",
                "!",
                payloader,
                "pt=96",
                "config-interval=-1",
                "!",
                "udpsink",
                "host=127.0.0.1",
                &port_arg,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn();

        match result {
            Ok(child) => {
                children.push((port, codec, child));
                started.push((port, codec));
            }
            Err(error) => {
                println!(
                    "video test stream {codec} on port {port} unavailable ({error}); \
                     install GStreamer and its good/libav plugins"
                );
            }
        }
    }

    for (port, codec) in started {
        println!("simulating video: udp://127.0.0.1:{port} ({codec})");
    }

    VideoStreams(children)
}

fn char_array<const N: usize>(text: &str) -> CharArray<N> {
    let mut bytes = [0_u8; N];
    let mut bytes_to_copy = text.len().min(N);

    while !text.is_char_boundary(bytes_to_copy) {
        bytes_to_copy -= 1;
    }

    bytes[..bytes_to_copy].copy_from_slice(&text.as_bytes()[..bytes_to_copy]);
    CharArray::new(bytes)
}

//! MAVLink transport, decoding and fan-out.
//!
//! One incoming stream is fanned out to:
//! - the Crux core (as structured events),
//! - the message inspector,
//! - the map trails,
//! - any configured forwarding endpoints.
//!
//! Forwarding intentionally works at the decoded-message level, in the same
//! spirit as `mavgps`' broadcast fan-out. Messages are re-encoded with the
//! original header, so sequence numbers and payloads are preserved.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicU8, Ordering},
    },
    time::Duration,
};

use carteuv_core::{
    Event, GeoPoint, GpsSample, GpsSource, LinkEvent, MessageSample, ParamValue, PositionSample,
    Stats, StatusText, VehicleInfo,
};
use mavlink::{
    AsyncConnection, AsyncMavConnection, MavHeader, Message,
    dialects::ardupilotmega::{
        GLOBAL_POSITION_INT_DATA, GPS2_RAW_DATA, GPS_RAW_INT_DATA, HEARTBEAT_DATA,
        HOME_POSITION_DATA, MavMessage, MavModeFlag, MavState, MavType, PARAM_REQUEST_LIST_DATA,
    },
};
use tokio::{
    runtime::Handle,
    sync::{Mutex, RwLock, mpsc::UnboundedSender},
    task::JoinHandle,
    time::{self, Instant},
};

const RECV_TIMEOUT: Duration = Duration::from_secs(5);
const RECOVERY_DELAY: Duration = Duration::from_millis(500);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(1);
const STATS_INTERVAL: Duration = Duration::from_millis(500);
const GCS_SYSTEM_ID: u32 = 255;
const GCS_COMPONENT_ID: u8 = 190;

type MavConnection = Arc<AsyncConnection<MavMessage>>;

#[derive(Debug)]
struct Counters {
    messages: AtomicU64,
    bytes: AtomicU64,
    window_messages: AtomicU64,
    window_bytes: AtomicU64,
}

impl Counters {
    fn new() -> Self {
        Self {
            messages: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            window_messages: AtomicU64::new(0),
            window_bytes: AtomicU64::new(0),
        }
    }

    fn record(&self, bytes: u64) {
        self.messages.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        self.window_messages.fetch_add(1, Ordering::Relaxed);
        self.window_bytes.fetch_add(bytes, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct Forwarder {
    targets: Arc<RwLock<HashMap<String, MavConnection>>>,
}

impl Forwarder {
    fn new() -> Self {
        Self {
            targets: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    async fn set_targets(&self, urls: Vec<String>) {
        let existing = {
            let targets = self.targets.read().await;
            targets.keys().cloned().collect::<Vec<_>>()
        };

        for url in &existing {
            if !urls.contains(url) {
                self.targets.write().await.remove(url);
                tracing::info!(url, "removed MAVLink forward target");
            }
        }

        for url in urls {
            if self.targets.read().await.contains_key(&url) {
                continue;
            }

            match connect(normalize_url(&url)).await {
                Ok(connection) => {
                    self.targets
                        .write()
                        .await
                        .insert(url.clone(), Arc::new(connection));
                    tracing::info!(url, "added MAVLink forward target");
                }
                Err(error) => {
                    tracing::warn!(url, error = ?error, "failed to open MAVLink forward target");
                }
            }
        }
    }

    async fn forward(&self, header: MavHeader, message: &MavMessage) {
        let targets = {
            let targets = self.targets.read().await;
            targets.values().cloned().collect::<Vec<_>>()
        };

        for connection in targets {
            if let Err(error) = connection.send(&header, message).await {
                tracing::debug!(error = ?error, "failed to forward MAVLink message");
            }
        }
    }
}

struct ActiveLink {
    connection: MavConnection,
    tasks: Vec<JoinHandle<()>>,
}

pub struct LinkManager {
    active: Arc<Mutex<Option<ActiveLink>>>,
    forwarder: Forwarder,
    events: UnboundedSender<Event>,
    handle: Handle,
    system_id: Arc<AtomicU8>,
    component_id: Arc<AtomicU8>,
    targets: Arc<RwLock<Vec<String>>>,
}

impl Clone for LinkManager {
    fn clone(&self) -> Self {
        Self {
            active: Arc::clone(&self.active),
            forwarder: self.forwarder.clone(),
            events: self.events.clone(),
            handle: self.handle.clone(),
            system_id: Arc::clone(&self.system_id),
            component_id: Arc::clone(&self.component_id),
            targets: Arc::clone(&self.targets),
        }
    }
}

impl LinkManager {
    pub fn new(events: UnboundedSender<Event>, handle: Handle) -> Self {
        Self {
            active: Arc::new(Mutex::new(None)),
            forwarder: Forwarder::new(),
            events,
            handle,
            system_id: Arc::new(AtomicU8::new(1)),
            component_id: Arc::new(AtomicU8::new(1)),
            targets: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub async fn connect(&self, url: String) {
        self.disconnect().await;

        let url = normalize_url(&url);
        let _ = self.events.send(Event::Link(LinkEvent::Connecting {
            url: url.clone(),
        }));

        let connection = match connect(url.clone()).await {
            Ok(connection) => Arc::new(connection),
            Err(error) => {
                let _ = self.events.send(Event::Link(LinkEvent::Error(format!(
                    "Failed to connect to {url}: {error}"
                ))));
                return;
            }
        };

        let counters = Arc::new(Counters::new());
        let system_id = Arc::clone(&self.system_id);
        let component_id = Arc::clone(&self.component_id);
        let events = self.events.clone();
        let forwarder = self.forwarder.clone();
        let reader_connection = Arc::clone(&connection);
        let reader_counters = Arc::clone(&counters);

        let reader = self.handle.spawn(async move {
            read_loop(
                reader_connection,
                reader_counters,
                events,
                forwarder,
                system_id,
                component_id,
            )
            .await;
        });

        let heartbeat_connection = Arc::clone(&connection);
        let heartbeat = self.handle.spawn(async move {
            heartbeat_loop(heartbeat_connection).await;
        });

        let stats_events = self.events.clone();
        let stats_task = self.handle.spawn(async move {
            stats_loop(counters, stats_events).await;
        });

        *self.active.lock().await = Some(ActiveLink {
            connection,
            tasks: vec![reader, heartbeat, stats_task],
        });

        let _ = self.events.send(Event::Link(LinkEvent::Connected {
            url,
            system_id: self.system_id.load(Ordering::Relaxed),
            component_id: self.component_id.load(Ordering::Relaxed),
        }));
    }

    pub async fn disconnect(&self) {
        let active = self.active.lock().await.take();

        if let Some(active) = active {
            for task in active.tasks {
                task.abort();
            }

            let _ = self
                .events
                .send(Event::Link(LinkEvent::Disconnected));
        }
    }

    pub async fn set_forwarding(&self, targets: Vec<String>) {
        *self.targets.write().await = targets.clone();
        self.forwarder.set_targets(targets).await;
    }

    pub async fn request_params(&self) {
        let active = self.active.lock().await;
        let Some(active) = active.as_ref() else {
            return;
        };

        let message = MavMessage::PARAM_REQUEST_LIST(PARAM_REQUEST_LIST_DATA {
            target_system: self.system_id.load(Ordering::Relaxed),
            target_component: self.component_id.load(Ordering::Relaxed),
        });
        let header = MavHeader {
            system_id: GCS_SYSTEM_ID,
            component_id: GCS_COMPONENT_ID,
            sequence: 0,
        };

        if let Err(error) = active.connection.send(&header, &message).await {
            tracing::warn!(error = ?error, "failed to request MAVLink parameters");
        }
    }
}

async fn connect(url: String) -> anyhow::Result<AsyncConnection<MavMessage>> {
    mavlink::connect_async::<MavMessage>(&url)
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))
}

async fn read_loop(
    connection: MavConnection,
    counters: Arc<Counters>,
    events: UnboundedSender<Event>,
    forwarder: Forwarder,
    system_id: Arc<AtomicU8>,
    component_id: Arc<AtomicU8>,
) {
    loop {
        match time::timeout(RECV_TIMEOUT, connection.recv()).await {
            Ok(Ok((header, message))) => {
                counters.record(encoded_size(&header, &message));

                if matches!(message, MavMessage::HEARTBEAT(_)) {
                    system_id.store(
                        u8::try_from(header.system_id).unwrap_or(0),
                        Ordering::Relaxed,
                    );
                    component_id.store(
                        u8::try_from(header.component_id).unwrap_or(0),
                        Ordering::Relaxed,
                    );
                }

                for event in decode_message(header, &message) {
                    if events.send(event).is_err() {
                        return;
                    }
                }

                forwarder.forward(header, &message).await;
            }
            Ok(Err(error)) => {
                tracing::error!(error = ?error, "MAVLink receive failed");
                time::sleep(RECOVERY_DELAY).await;
            }
            Err(_) => {
                tracing::trace!("no MAVLink traffic within {RECV_TIMEOUT:?}");
            }
        }
    }
}

async fn heartbeat_loop(connection: MavConnection) {
    let mut sequence = 0_u8;
    let mut interval = time::interval(HEARTBEAT_INTERVAL);

    loop {
        interval.tick().await;

        let message = MavMessage::HEARTBEAT(HEARTBEAT_DATA {
            custom_mode: 0,
            mavtype: MavType::MAV_TYPE_GCS,
            autopilot: mavlink::dialects::ardupilotmega::MavAutopilot::MAV_AUTOPILOT_INVALID,
            base_mode: MavModeFlag::empty(),
            system_status: MavState::MAV_STATE_ACTIVE,
            mavlink_version: 3,
        });

        let header = MavHeader {
            system_id: GCS_SYSTEM_ID,
            component_id: GCS_COMPONENT_ID,
            sequence,
        };
        sequence = sequence.wrapping_add(1);

        if let Err(error) = connection.send(&header, &message).await {
            tracing::debug!(error = ?error, "failed to send GCS heartbeat");
        }
    }
}

async fn stats_loop(counters: Arc<Counters>, events: UnboundedSender<Event>) {
    let mut interval = time::interval(STATS_INTERVAL);
    let mut last = Instant::now();

    loop {
        interval.tick().await;

        let elapsed = last.elapsed().as_secs_f64().max(0.001);
        last = Instant::now();

        let window_messages = counters.window_messages.swap(0, Ordering::Relaxed);
        let window_bytes = counters.window_bytes.swap(0, Ordering::Relaxed);

        let stats = Stats {
            messages_per_sec: window_messages as f64 / elapsed,
            bytes_per_sec: window_bytes as f64 / elapsed,
            total_messages: counters.messages.load(Ordering::Relaxed),
            total_bytes: counters.bytes.load(Ordering::Relaxed),
        };

        if events.send(Event::Stats(stats)).is_err() {
            return;
        }
    }
}

fn encoded_size(header: &MavHeader, message: &MavMessage) -> u64 {
    let mut buffer = Vec::with_capacity(300);
    mavlink::write_v2_msg(&mut buffer, *header, message).map_or(0, |length| length as u64)
}

fn decode_message(header: MavHeader, message: &MavMessage) -> Vec<Event> {
    let mut events = vec![Event::Message(MessageSample {
        id: message.message_id(),
        name: message.message_name().to_owned(),
        system_id: u8::try_from(header.system_id).unwrap_or(0),
        component_id: u8::try_from(header.component_id).unwrap_or(0),
        fields: compact_fields(message),
    })];

    match message {
        MavMessage::GPS_RAW_INT(data) => {
            if let Some(sample) = gps_sample(GpsSource::Gps1, data) {
                events.push(Event::Gps(sample));
            }
        }
        MavMessage::GPS2_RAW(data) => {
            if let Some(sample) = gps2_sample(data) {
                events.push(Event::Gps(sample));
            }
        }
        MavMessage::GLOBAL_POSITION_INT(data) => {
            if let Some(sample) = position_sample(data) {
                events.push(Event::Position(sample));
            }
        }
        MavMessage::HOME_POSITION(data) => {
            if let Some(point) = home_point(data) {
                events.push(Event::Home(point));
            }
        }
        MavMessage::STATUSTEXT(data) => {
            events.push(Event::StatusText(StatusText {
                severity: enum_label(&format!("{:?}", data.severity), "MAV_SEVERITY_"),
                text: char_array(&data.text),
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            }));
        }
        MavMessage::PARAM_VALUE(data) => {
            let name = char_array(&data.param_id);
            if !name.is_empty() {
                events.push(Event::Param(ParamValue {
                    name,
                    value: data.param_value,
                    value_type: enum_label(&format!("{:?}", data.param_type), "MAV_PARAM_TYPE_"),
                    index: data.param_index,
                    count: data.param_count,
                }));
            }
        }
        MavMessage::HEARTBEAT(data) => {
            let vehicle = VehicleInfo {
                system_id: u8::try_from(header.system_id).unwrap_or(0),
                component_id: u8::try_from(header.component_id).unwrap_or(0),
                vehicle_type: enum_label(&format!("{:?}", data.mavtype), "MAV_TYPE_"),
                autopilot: enum_label(&format!("{:?}", data.autopilot), "MAV_AUTOPILOT_"),
                armed: data
                    .base_mode
                    .contains(MavModeFlag::MAV_MODE_FLAG_SAFETY_ARMED),
                custom_mode: data.custom_mode,
            };
            events.push(Event::Heartbeat(vehicle));
        }
        _ => {}
    }

    events
}

fn gps_sample(source: GpsSource, data: &GPS_RAW_INT_DATA) -> Option<GpsSample> {
    let point = GeoPoint::new(
        f64::from(data.lat) / 10_000_000.0,
        f64::from(data.lon) / 10_000_000.0,
        f64::from(data.alt) / 1000.0,
    );

    Some(GpsSample {
        source,
        point,
        fix_type: data.fix_type as u8,
        satellites: (data.satellites_visible != u8::MAX).then_some(data.satellites_visible),
        hdop: (data.eph != u16::MAX).then_some(f32::from(data.eph) / 100.0),
    })
}

fn gps2_sample(data: &GPS2_RAW_DATA) -> Option<GpsSample> {
    let point = GeoPoint::new(
        f64::from(data.lat) / 10_000_000.0,
        f64::from(data.lon) / 10_000_000.0,
        f64::from(data.alt) / 1000.0,
    );

    Some(GpsSample {
        source: GpsSource::Gps2,
        point,
        fix_type: data.fix_type as u8,
        satellites: (data.satellites_visible != u8::MAX).then_some(data.satellites_visible),
        hdop: (data.eph != u16::MAX).then_some(f32::from(data.eph) / 100.0),
    })
}

fn position_sample(data: &GLOBAL_POSITION_INT_DATA) -> Option<PositionSample> {
    if data.lat == i32::MIN || data.lon == i32::MIN {
        return None;
    }

    Some(PositionSample {
        point: GeoPoint::new(
            f64::from(data.lat) / 10_000_000.0,
            f64::from(data.lon) / 10_000_000.0,
            f64::from(data.alt) / 1000.0,
        ),
        heading_deg: (data.hdg != u16::MAX).then_some(f64::from(data.hdg) / 100.0),
    })
}

fn home_point(data: &HOME_POSITION_DATA) -> Option<GeoPoint> {
    Some(GeoPoint::new(
        f64::from(data.latitude) / 10_000_000.0,
        f64::from(data.longitude) / 10_000_000.0,
        f64::from(data.altitude) / 1000.0,
    ))
}

fn compact_fields(message: &MavMessage) -> Arc<str> {
    let text = format!("{message:#?}");
    Arc::from(text)
}

fn char_array<const N: usize>(value: &mavlink::types::CharArray<N>) -> String {
    String::from_utf8_lossy(value.as_slice())
        .trim_end_matches('\0')
        .trim()
        .to_owned()
}

fn enum_label(value: &str, prefix: &str) -> String {
    value.strip_prefix(prefix).unwrap_or(value).to_owned()
}

pub fn normalize_url(url: &str) -> String {
    let url = url.trim();

    if url.starts_with("udp")
        || url.starts_with("tcp")
        || url.starts_with("serial")
        || url.starts_with("file")
    {
        return url.to_owned();
    }

    if url.chars().all(|character| character.is_ascii_digit()) {
        return format!("udpin:0.0.0.0:{url}");
    }

    format!("udpin:{url}")
}

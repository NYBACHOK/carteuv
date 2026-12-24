//! `MAVLink` transport, decoding and fan-out.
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
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use carteuv_core::{
    BatteryInfo, CommandAckKind, CommandAckResult, Event, GeoPoint, GpsSample, GpsSource,
    LinkEvent, PositionSample, Stats, StatusText, VehicleInfo,
};
use mavlink::{
    AsyncConnection, AsyncMavConnection, MavHeader,
    dialects::ardupilotmega::{
        BATTERY_STATUS_DATA, COMMAND_LONG_DATA, GLOBAL_POSITION_INT_DATA, GPS_RAW_INT_DATA,
        GPS2_RAW_DATA, HEARTBEAT_DATA, HOME_POSITION_DATA, MavAutopilot, MavCmd, MavMessage,
        MavModeFlag, MavParamType, MavResult, MavState, MavType, PARAM_SET_DATA,
    },
};
use tokio::{
    runtime::Handle,
    sync::{
        Mutex,
        mpsc::{self, error::TrySendError},
        oneshot,
    },
    task::JoinHandle,
    time::{self, Instant},
};

use crate::{
    messages::{MessageJob, start_field_worker},
    text::{char_array, enum_label},
};

const RECOVERY_DELAY: Duration = Duration::from_millis(500);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PARAM_CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_RECV_ERRORS: u32 = 10;
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(1);
const HEARTBEAT_CHECK_INTERVAL: Duration = Duration::from_secs(1);
const HEARTBEAT_TIMEOUT_MS: u64 = 10_000;
const STATS_INTERVAL: Duration = Duration::from_millis(500);
const MISSION_REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
const MISSION_REQUEST_ATTEMPTS: u8 = 3;
const GCS_SYSTEM_ID: u32 = 255;
const GCS_COMPONENT_ID: u8 = 190;
const AUTOPILOT_COMPONENT_ID: u8 = 1;
const TARGET_FAILOVER_MS: u64 = 3_000;
const FORWARD_QUEUE_CAPACITY: usize = 256;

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

enum ForwardCommand {
    SetTargets(Vec<String>),
    TargetReady {
        url: String,
        connection: Option<MavConnection>,
    },
    Message(MavHeader, Arc<MavMessage>),
}

#[derive(Clone)]
struct Forwarder {
    tx: mpsc::Sender<ForwardCommand>,
}

impl Forwarder {
    fn new(handle: &Handle) -> Self {
        let (tx, rx) = mpsc::channel(FORWARD_QUEUE_CAPACITY);
        handle.spawn(forward_loop(rx, tx.clone()));
        Self { tx }
    }

    async fn set_targets(&self, urls: Vec<String>) {
        if let Err(error) = self.tx.send(ForwardCommand::SetTargets(urls)).await {
            tracing::warn!(error = ?error, "failed to update MAVLink forward targets");
        }
    }

    fn forward(&self, header: MavHeader, message: Arc<MavMessage>) {
        if let Err(error) = self.tx.try_send(ForwardCommand::Message(header, message)) {
            tracing::debug!(error = ?error, "forward queue full or closed; dropping message");
        }
    }
}

async fn forward_loop(mut rx: mpsc::Receiver<ForwardCommand>, tx: mpsc::Sender<ForwardCommand>) {
    let mut targets = HashMap::<String, MavConnection>::new();
    let mut wanted = HashSet::<String>::new();
    let mut connecting = HashSet::<String>::new();

    while let Some(command) = rx.recv().await {
        match command {
            ForwardCommand::SetTargets(urls) => {
                wanted = urls.iter().cloned().collect();
                targets.retain(|url, _| {
                    let keep = wanted.contains(url);

                    if !keep {
                        tracing::info!(url, "removed MAVLink forward target");
                    }

                    keep
                });
                connecting.retain(|url| wanted.contains(url));

                for url in urls {
                    if targets.contains_key(&url) || !connecting.insert(url.clone()) {
                        continue;
                    }

                    // Connect off the forwarding loop so queued messages keep
                    // flowing to established targets during a slow connect.
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        let result = connect(normalize_url(&url)).await;

                        if let Err(error) = &result {
                            tracing::warn!(
                                url,
                                error = ?error,
                                "failed to open MAVLink forward target"
                            );
                        }

                        let _ = tx
                            .send(ForwardCommand::TargetReady {
                                url,
                                connection: result.ok().map(Arc::new),
                            })
                            .await;
                    });
                }
            }
            ForwardCommand::TargetReady { url, connection } => {
                connecting.remove(&url);

                if !wanted.contains(&url) {
                    continue;
                }

                if let Some(connection) = connection {
                    targets.insert(url.clone(), connection);
                    tracing::info!(url, "added MAVLink forward target");
                }
            }
            ForwardCommand::Message(header, message) => {
                for connection in targets.values() {
                    if let Err(error) = connection.send(&header, message.as_ref()).await {
                        tracing::debug!(error = ?error, "failed to forward MAVLink message");
                    }
                }
            }
        }
    }
}

#[derive(Debug, Default)]
struct CommandAcks {
    pending: Mutex<Vec<PendingCommand>>,
}

#[derive(Debug, Clone, Copy)]
struct PendingCommand {
    kind: CommandAckKind,
    request_id: u64,
}

impl CommandAcks {
    async fn register(&self, kind: CommandAckKind, request_id: u64) {
        self.pending
            .lock()
            .await
            .push(PendingCommand { kind, request_id });
    }

    async fn forget(&self, kind: CommandAckKind, request_id: u64) {
        self.pending
            .lock()
            .await
            .retain(|pending| pending.kind != kind || pending.request_id != request_id);
    }

    async fn acknowledge(&self, kind: CommandAckKind) -> Option<u64> {
        let mut pending = self.pending.lock().await;
        let index = pending.iter().position(|pending| pending.kind == kind)?;
        Some(pending.remove(index).request_id)
    }

    async fn clear(&self) {
        self.pending.lock().await.clear();
    }
}

#[derive(Default)]
struct ParamAcks {
    waiters: Mutex<Vec<ParamWaiter>>,
}

struct ParamWaiter {
    name: String,
    value: f32,
    sender: Option<oneshot::Sender<()>>,
}

impl ParamAcks {
    async fn register(&self, name: &str, value: f32, sender: oneshot::Sender<()>) {
        self.waiters.lock().await.push(ParamWaiter {
            name: name.to_owned(),
            value,
            sender: Some(sender),
        });
    }

    async fn notify(&self, name: &str, value: f32) {
        let mut waiters = self.waiters.lock().await;
        let scale = value.abs().max(1.0);

        waiters.retain_mut(|waiter| {
            let matches = waiter.name == name && (waiter.value - value).abs() <= 1e-6 * scale;

            if matches && let Some(sender) = waiter.sender.take() {
                let _ = sender.send(());
            }

            !matches
        });
    }

    async fn forget(&self, name: &str, value: f32) {
        self.waiters
            .lock()
            .await
            .retain(|waiter| waiter.name != name || waiter.value.to_bits() != value.to_bits());
    }
}

struct ActiveLink {
    connection: MavConnection,
    tasks: Vec<JoinHandle<()>>,
}

/// Clear the active slot when it still belongs to `connection`.
///
/// The reader exits on its own for fatal errors, so without this the manager
/// would keep a dead connection and later send on it.
async fn teardown_active(active: &Mutex<Option<ActiveLink>>, connection: &MavConnection) -> bool {
    let mut current = active.lock().await;
    let ours = current
        .as_ref()
        .is_some_and(|link| Arc::ptr_eq(&link.connection, connection));

    if ours {
        current.take();
    }

    ours
}

pub struct LinkManager {
    active: Arc<Mutex<Option<ActiveLink>>>,
    lifecycle: Arc<Mutex<()>>,
    forwarder: Forwarder,
    inspector: mpsc::Sender<MessageJob>,
    events: mpsc::Sender<Event>,
    handle: Handle,
    system_id: Arc<AtomicU8>,
    component_id: Arc<AtomicU8>,
    sequence: Arc<AtomicU8>,
    param_acks: Arc<ParamAcks>,
    command_acks: Arc<CommandAcks>,
}

impl Clone for LinkManager {
    fn clone(&self) -> Self {
        Self {
            active: Arc::clone(&self.active),
            lifecycle: Arc::clone(&self.lifecycle),
            forwarder: self.forwarder.clone(),
            inspector: self.inspector.clone(),
            events: self.events.clone(),
            handle: self.handle.clone(),
            system_id: Arc::clone(&self.system_id),
            component_id: Arc::clone(&self.component_id),
            sequence: Arc::clone(&self.sequence),
            param_acks: Arc::clone(&self.param_acks),
            command_acks: Arc::clone(&self.command_acks),
        }
    }
}

impl LinkManager {
    #[must_use]
    pub fn new(events: mpsc::Sender<Event>, handle: Handle) -> Self {
        let inspector = start_field_worker(events.clone(), &handle);

        Self {
            active: Arc::new(Mutex::new(None)),
            lifecycle: Arc::new(Mutex::new(())),
            forwarder: Forwarder::new(&handle),
            inspector,
            events,
            handle,
            system_id: Arc::new(AtomicU8::new(1)),
            component_id: Arc::new(AtomicU8::new(1)),
            sequence: Arc::new(AtomicU8::new(0)),
            param_acks: Arc::new(ParamAcks::default()),
            command_acks: Arc::new(CommandAcks::default()),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub async fn connect(&self, url: String) {
        let _lifecycle = self.lifecycle.lock().await;
        self.disconnect_inner().await;
        self.system_id.store(1, Ordering::Relaxed);
        self.component_id.store(1, Ordering::Relaxed);
        self.sequence.store(0, Ordering::Relaxed);
        self.command_acks.clear().await;

        let url = normalize_url(&url);
        let _ = self
            .events
            .send(Event::Link(LinkEvent::Connecting { url: url.clone() }))
            .await;

        let connection = match time::timeout(CONNECT_TIMEOUT, connect(url.clone())).await {
            Ok(Ok(connection)) => Arc::new(connection),
            Ok(Err(error)) => {
                let _ = self
                    .events
                    .send(Event::Link(LinkEvent::Error(format!(
                        "Failed to connect to {url}: {error}"
                    ))))
                    .await;
                return;
            }
            Err(_) => {
                let _ = self
                    .events
                    .send(Event::Link(LinkEvent::Error(format!(
                        "Timed out connecting to {url}"
                    ))))
                    .await;
                return;
            }
        };

        let counters = Arc::new(Counters::new());
        let alive = Arc::new(AtomicBool::new(true));
        let started = Instant::now();
        let last_heartbeat_ms = Arc::new(AtomicU64::new(0));
        let connected = Arc::new(AtomicBool::new(false));
        let system_id = Arc::clone(&self.system_id);
        let component_id = Arc::clone(&self.component_id);
        let events = self.events.clone();
        let forwarder = self.forwarder.clone();
        let inspector = self.inspector.clone();
        let reader_connection = Arc::clone(&connection);
        let reader_counters = Arc::clone(&counters);
        let reader_alive = Arc::clone(&alive);
        let reader_last_heartbeat = Arc::clone(&last_heartbeat_ms);
        let reader_connected = Arc::clone(&connected);
        let reader_sequence = Arc::clone(&self.sequence);
        let reader_active = Arc::clone(&self.active);
        let reader_param_acks = Arc::clone(&self.param_acks);
        let reader_command_acks = Arc::clone(&self.command_acks);
        let reader_url = url;

        let reader = self.handle.spawn(async move {
            read_loop(
                reader_connection,
                reader_counters,
                events,
                forwarder,
                inspector,
                system_id,
                component_id,
                reader_sequence,
                reader_active,
                reader_param_acks,
                reader_command_acks,
                reader_alive,
                reader_url,
                started,
                reader_last_heartbeat,
                reader_connected,
            )
            .await;
        });
        let reader_abort = reader.abort_handle();

        let heartbeat_connection = Arc::clone(&connection);
        let heartbeat_alive = Arc::clone(&alive);
        let heartbeat_sequence = Arc::clone(&self.sequence);
        let heartbeat = self.handle.spawn(async move {
            heartbeat_loop(heartbeat_connection, heartbeat_alive, heartbeat_sequence).await;
        });

        let stats_events = self.events.clone();
        let stats_alive = Arc::clone(&alive);
        let stats_task = self.handle.spawn(async move {
            stats_loop(counters, stats_events, stats_alive).await;
        });

        let watchdog = spawn_heartbeat_watchdog(
            &self.handle,
            self.events.clone(),
            Arc::clone(&self.active),
            Arc::clone(&connection),
            Arc::clone(&alive),
            Arc::clone(&last_heartbeat_ms),
            started,
            reader_abort,
        );

        let previous = self.active.lock().await.replace(ActiveLink {
            connection,
            tasks: vec![reader, heartbeat, stats_task, watchdog],
        });

        if let Some(previous) = previous {
            for task in previous.tasks {
                task.abort();
            }
        }
    }

    pub async fn disconnect(&self) {
        let _lifecycle = self.lifecycle.lock().await;
        self.disconnect_inner().await;
    }

    async fn disconnect_inner(&self) {
        self.command_acks.clear().await;
        let active = self.active.lock().await.take();

        if let Some(active) = active {
            for task in active.tasks {
                task.abort();
            }

            let _ = self.events.send(Event::Link(LinkEvent::Disconnected)).await;
        }
    }

    pub async fn set_forwarding(&self, targets: Vec<String>) {
        self.forwarder.set_targets(targets).await;
    }

    pub async fn request_params(&self) {
        let connection = {
            let active = self.active.lock().await;
            active.as_ref().map(|active| Arc::clone(&active.connection))
        };
        let Some(connection) = connection else {
            return;
        };

        let target_system = self.system_id.load(Ordering::Relaxed);
        let target_component = self.component_id.load(Ordering::Relaxed);
        let message = crate::params::param_request_list_message(target_system, target_component);
        let header = gcs_header(&self.sequence);

        tracing::debug!(
            target_system,
            target_component,
            "requesting MAVLink parameter list"
        );

        if let Err(error) = connection.send(&header, &message).await {
            tracing::warn!(error = ?error, "failed to request MAVLink parameters");
        }
    }

    pub async fn set_param(&self, name: &str, value: f32, value_type: &str) -> bool {
        let connection = {
            let active = self.active.lock().await;
            active.as_ref().map(|active| Arc::clone(&active.connection))
        };
        let Some(connection) = connection else {
            return false;
        };

        let name = name.trim();
        if name.is_empty() || !name.is_ascii() || name.len() > 16 {
            tracing::warn!(
                name,
                "refusing to set MAVLink parameter with an invalid name"
            );
            return false;
        }

        let message = MavMessage::PARAM_SET(PARAM_SET_DATA {
            target_system: self.system_id.load(Ordering::Relaxed),
            target_component: self.component_id.load(Ordering::Relaxed),
            param_id: name.into(),
            param_value: value,
            param_type: param_type(value_type),
        });
        let header = gcs_header(&self.sequence);
        let (sender, receiver) = oneshot::channel();
        self.param_acks.register(name, value, sender).await;

        tracing::debug!(name, value, "setting MAVLink parameter");

        if let Err(error) = connection.send(&header, &message).await {
            tracing::warn!(error = ?error, name, "failed to set MAVLink parameter");
            self.param_acks.forget(name, value).await;
            return false;
        }

        let confirmed = matches!(
            time::timeout(PARAM_CONFIRM_TIMEOUT, receiver).await,
            Ok(Ok(()))
        );

        if !confirmed {
            self.param_acks.forget(name, value).await;
        }

        confirmed
    }

    pub async fn set_armed(&self, arm: bool, request_id: u64) {
        let connection = {
            let active = self.active.lock().await;
            active.as_ref().map(|active| Arc::clone(&active.connection))
        };
        let Some(connection) = connection else {
            return;
        };

        let message = MavMessage::COMMAND_LONG(COMMAND_LONG_DATA {
            target_system: self.system_id.load(Ordering::Relaxed),
            target_component: self.component_id.load(Ordering::Relaxed),
            command: MavCmd::MAV_CMD_COMPONENT_ARM_DISARM,
            confirmation: 0,
            param1: if arm { 1.0 } else { 0.0 },
            param2: 0.0,
            param3: 0.0,
            param4: 0.0,
            param5: 0.0,
            param6: 0.0,
            param7: 0.0,
        });
        let header = gcs_header(&self.sequence);
        self.command_acks
            .register(CommandAckKind::ArmDisarm, request_id)
            .await;

        if let Err(error) = connection.send(&header, &message).await {
            self.command_acks
                .forget(CommandAckKind::ArmDisarm, request_id)
                .await;
            tracing::warn!(error = ?error, arm, "failed to send arm/disarm command");
        }
    }

    pub async fn set_mode(&self, mode: u32, request_id: u64) {
        let connection = {
            let active = self.active.lock().await;
            active.as_ref().map(|active| Arc::clone(&active.connection))
        };
        let Some(connection) = connection else {
            return;
        };

        let Ok(mode_param) = u16::try_from(mode) else {
            tracing::warn!(mode, "refusing to send out-of-range flight mode");
            return;
        };

        let message = MavMessage::COMMAND_LONG(COMMAND_LONG_DATA {
            target_system: self.system_id.load(Ordering::Relaxed),
            target_component: self.component_id.load(Ordering::Relaxed),
            command: MavCmd::MAV_CMD_DO_SET_MODE,
            confirmation: 0,
            // MAV_MODE_FLAG_CUSTOM_MODE_ENABLED
            param1: 1.0,
            param2: f32::from(mode_param),
            param3: 0.0,
            param4: 0.0,
            param5: 0.0,
            param6: 0.0,
            param7: 0.0,
        });
        let header = gcs_header(&self.sequence);
        self.command_acks
            .register(CommandAckKind::SetMode, request_id)
            .await;

        if let Err(error) = connection.send(&header, &message).await {
            self.command_acks
                .forget(CommandAckKind::SetMode, request_id)
                .await;
            tracing::warn!(error = ?error, mode, "failed to send set-mode command");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_heartbeat_watchdog(
    handle: &Handle,
    events: mpsc::Sender<Event>,
    active: Arc<Mutex<Option<ActiveLink>>>,
    connection: MavConnection,
    alive: Arc<AtomicBool>,
    last_heartbeat_ms: Arc<AtomicU64>,
    started: Instant,
    reader_abort: tokio::task::AbortHandle,
) -> JoinHandle<()> {
    handle.spawn(async move {
        let mut interval = time::interval(HEARTBEAT_CHECK_INTERVAL);

        loop {
            interval.tick().await;

            if !alive.load(Ordering::Relaxed) {
                return;
            }

            let now = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let last = last_heartbeat_ms.load(Ordering::Relaxed);

            if now.saturating_sub(last) >= HEARTBEAT_TIMEOUT_MS {
                tracing::warn!("autopilot heartbeat timeout; disconnecting");
                alive.store(false, Ordering::Relaxed);
                reader_abort.abort();

                // Only clear the link if it is still ours: a reconnect may
                // already have replaced it while this task was waking up.
                let mut current = active.lock().await;
                let ours = current
                    .as_ref()
                    .is_some_and(|link| Arc::ptr_eq(&link.connection, &connection));

                if ours {
                    current.take();
                }
                drop(current);

                if ours {
                    let _ = events.send(Event::Link(LinkEvent::Disconnected)).await;
                }
                return;
            }
        }
    })
}

async fn connect(url: String) -> anyhow::Result<AsyncConnection<MavMessage>> {
    mavlink::connect_async::<MavMessage>(&url)
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
async fn read_loop(
    connection: MavConnection,
    counters: Arc<Counters>,
    events: mpsc::Sender<Event>,
    forwarder: Forwarder,
    inspector: mpsc::Sender<MessageJob>,
    system_id: Arc<AtomicU8>,
    component_id: Arc<AtomicU8>,
    sequence: Arc<AtomicU8>,
    active: Arc<Mutex<Option<ActiveLink>>>,
    param_acks: Arc<ParamAcks>,
    command_acks: Arc<CommandAcks>,
    alive: Arc<AtomicBool>,
    url: String,
    started: Instant,
    last_heartbeat_ms: Arc<AtomicU64>,
    connected: Arc<AtomicBool>,
) {
    let mut consecutive_errors = 0_u32;
    let mut mission = MissionState::default();
    let mut mission_target = None::<(u8, u8)>;
    let mut vehicle_target = None::<(u8, u8)>;
    let mut encode_buffer = Vec::with_capacity(300);

    loop {
        let received = if let Some(deadline) = mission.deadline {
            if let Ok(result) = time::timeout_at(deadline, connection.recv()).await {
                result
            } else {
                retry_mission(&connection, &sequence, mission_target, &mut mission).await;
                continue;
            }
        } else {
            connection.recv().await
        };

        match received {
            Ok((header, message)) => {
                let message = Arc::new(message);
                let vehicle_system = u8::try_from(header.system_id).unwrap_or(0);
                consecutive_errors = 0;
                counters.record(encoded_size(&mut encode_buffer, header, message.as_ref()));

                if let MavMessage::PARAM_VALUE(data) = message.as_ref()
                    && let Some(param) = crate::params::parse_param_value(data)
                {
                    param_acks.notify(&param.name, param.value).await;
                }

                let mut accept_heartbeat = true;

                if let MavMessage::HEARTBEAT(data) = message.as_ref()
                    && is_autopilot_heartbeat(data)
                {
                    let candidate = (vehicle_system, header.component_id);
                    let now = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    let target_silent = now
                        .saturating_sub(last_heartbeat_ms.load(Ordering::Relaxed))
                        >= TARGET_FAILOVER_MS;

                    accept_heartbeat = match vehicle_target {
                        None => {
                            vehicle_target = Some(candidate);
                            true
                        }
                        Some(current) if current == candidate => true,
                        // Prefer the autopilot component if a peripheral
                        // advertised an autopilot heartbeat first.
                        Some((current_system, current_component))
                            if current_system == candidate.0
                                && current_component != AUTOPILOT_COMPONENT_ID
                                && candidate.1 == AUTOPILOT_COMPONENT_ID =>
                        {
                            vehicle_target = Some(candidate);
                            true
                        }
                        Some(_) if target_silent => {
                            vehicle_target = Some(candidate);
                            true
                        }
                        Some(_) => false,
                    };

                    if accept_heartbeat {
                        let previous_system = system_id.load(Ordering::Relaxed);
                        let previous_component = component_id.load(Ordering::Relaxed);
                        let target_changed = previous_system != vehicle_system
                            || previous_component != header.component_id;

                        system_id.store(vehicle_system, Ordering::Relaxed);
                        component_id.store(header.component_id, Ordering::Relaxed);
                        mission_target = Some((vehicle_system, header.component_id));

                        last_heartbeat_ms.store(now, Ordering::Relaxed);

                        let first_connection = !connected.swap(true, Ordering::Relaxed);

                        if first_connection {
                            let _ = events
                                .send(Event::Link(LinkEvent::Connected {
                                    url: url.clone(),
                                    system_id: vehicle_system,
                                    component_id: header.component_id,
                                }))
                                .await;
                        }

                        if first_connection || target_changed {
                            mission.expect_list();
                            send_gcs_message(
                                &connection,
                                &sequence,
                                crate::mission::request_list_message(
                                    vehicle_system,
                                    header.component_id,
                                ),
                            )
                            .await;
                        }
                    }
                }

                let mut decoded = decode_message(header, message.as_ref());

                if let MavMessage::COMMAND_ACK(data) = message.as_ref()
                    && vehicle_target == Some((vehicle_system, header.component_id))
                {
                    let (kind, label) = command_ack_info(data.command);

                    if let Some(request_id) = command_acks.acknowledge(kind).await {
                        decoded.push(Event::CommandAck {
                            kind,
                            command: label,
                            result: command_ack_result(data.result),
                            request_id,
                        });
                    }
                }

                for event in decoded {
                    if !accept_heartbeat && matches!(&event, Event::Heartbeat(_)) {
                        continue;
                    }

                    match events.try_send(event) {
                        Ok(()) => {}
                        Err(TrySendError::Full(_)) => {
                            tracing::debug!("shell event queue full; dropping telemetry event");
                        }
                        Err(TrySendError::Closed(_)) => {
                            alive.store(false, Ordering::Relaxed);
                            let _ = teardown_active(&active, &connection).await;
                            return;
                        }
                    }
                }

                if matches!(
                    message.as_ref(),
                    MavMessage::MISSION_COUNT(_) | MavMessage::MISSION_ITEM_INT(_)
                ) {
                    handle_mission_message(
                        &connection,
                        &sequence,
                        &events,
                        header,
                        vehicle_system,
                        system_id.load(Ordering::Relaxed),
                        message.as_ref(),
                        &mut mission,
                    )
                    .await;
                }

                // Field extraction uses serde and is comparatively expensive;
                // keep it off the receive/forward path and drop inspector
                // updates rather than slowing telemetry when it falls behind.
                if let Err(error) = inspector.try_send(MessageJob {
                    system_id: vehicle_system,
                    component_id: header.component_id,
                    message: Arc::clone(&message),
                }) {
                    tracing::debug!(error = ?error, "inspector queue full; dropping message fields");
                }

                forwarder.forward(header, message);
            }
            Err(error) => {
                consecutive_errors = consecutive_errors.saturating_add(1);
                tracing::error!(error = ?error, consecutive_errors, "MAVLink receive failed");

                if consecutive_errors >= MAX_RECV_ERRORS {
                    alive.store(false, Ordering::Relaxed);
                    let _ = teardown_active(&active, &connection).await;
                    let _ = events
                        .send(Event::Link(LinkEvent::Error(format!(
                            "MAVLink link lost: {error}"
                        ))))
                        .await;
                    return;
                }

                time::sleep(RECOVERY_DELAY).await;
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum MissionRetry {
    List,
    Item(u16),
}

#[derive(Debug, Default)]
struct MissionState {
    count: Option<u16>,
    next: u16,
    attempts: u8,
    deadline: Option<time::Instant>,
}

impl MissionState {
    fn expect_list(&mut self) {
        self.count = None;
        self.next = 0;
        self.attempts = 0;
        self.start_deadline();
    }

    fn on_count(&mut self, count: u16) {
        self.count = (count > 0).then_some(count);
        self.next = 0;
        self.attempts = 0;

        if self.count.is_some() {
            self.start_deadline();
        } else {
            self.deadline = None;
        }
    }

    fn on_item(&mut self, seq: u16) -> bool {
        if self.count.is_none() || seq != self.next {
            return false;
        }

        self.next = self.next.saturating_add(1);
        self.attempts = 0;

        if self.finished() {
            self.deadline = None;
        } else {
            self.start_deadline();
        }

        true
    }

    fn finished(&self) -> bool {
        self.count.is_some_and(|count| self.next >= count)
    }

    fn on_timeout(&mut self) -> Option<MissionRetry> {
        if self.attempts >= MISSION_REQUEST_ATTEMPTS {
            tracing::warn!("mission download timed out; giving up");
            self.count = None;
            self.deadline = None;
            return None;
        }

        self.attempts = self.attempts.saturating_add(1);
        self.start_deadline();

        if self.count.is_some() {
            Some(MissionRetry::Item(self.next))
        } else {
            Some(MissionRetry::List)
        }
    }

    fn start_deadline(&mut self) {
        self.deadline = Some(time::Instant::now() + MISSION_REQUEST_TIMEOUT);
    }
}

async fn retry_mission(
    connection: &MavConnection,
    sequence: &AtomicU8,
    target: Option<(u8, u8)>,
    mission: &mut MissionState,
) {
    let Some((target_system, target_component)) = target else {
        mission.deadline = None;
        return;
    };

    match mission.on_timeout() {
        Some(MissionRetry::List) => {
            send_gcs_message(
                connection,
                sequence,
                crate::mission::request_list_message(target_system, target_component),
            )
            .await;
        }
        Some(MissionRetry::Item(seq)) => {
            send_gcs_message(
                connection,
                sequence,
                crate::mission::request_item_message(target_system, target_component, seq),
            )
            .await;
        }
        None => {}
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_mission_message(
    connection: &MavConnection,
    sequence: &AtomicU8,
    events: &mpsc::Sender<Event>,
    header: MavHeader,
    vehicle_system: u8,
    expected_system: u8,
    message: &MavMessage,
    mission: &mut MissionState,
) {
    if vehicle_system != expected_system {
        return;
    }

    match message {
        MavMessage::MISSION_COUNT(data)
            if mission_targets_us(data.target_system, data.target_component) =>
        {
            let _ = events.try_send(Event::MissionCleared);
            mission.on_count(data.count);

            if data.count == 0 {
                send_gcs_message(
                    connection,
                    sequence,
                    crate::mission::ack_message(vehicle_system, header.component_id),
                )
                .await;
            } else {
                send_gcs_message(
                    connection,
                    sequence,
                    crate::mission::request_item_message(
                        vehicle_system,
                        header.component_id,
                        mission.next,
                    ),
                )
                .await;
            }
        }
        MavMessage::MISSION_ITEM_INT(data)
            if mission.count.is_some()
                && mission_targets_us(data.target_system, data.target_component) =>
        {
            if let Some(item) = crate::mission::item_from_int(data) {
                let _ = events.try_send(Event::MissionItem(item));
            }

            if mission.on_item(data.seq) {
                if mission.finished() {
                    send_gcs_message(
                        connection,
                        sequence,
                        crate::mission::ack_message(vehicle_system, header.component_id),
                    )
                    .await;
                } else {
                    send_gcs_message(
                        connection,
                        sequence,
                        crate::mission::request_item_message(
                            vehicle_system,
                            header.component_id,
                            mission.next,
                        ),
                    )
                    .await;
                }
            }
        }
        _ => {}
    }
}

async fn send_gcs_message(connection: &MavConnection, sequence: &AtomicU8, message: MavMessage) {
    let header = gcs_header(sequence);

    if let Err(error) = connection.send(&header, &message).await {
        tracing::debug!(error = ?error, "failed to send MAVLink mission message");
    }
}

fn gcs_header(sequence: &AtomicU8) -> MavHeader {
    MavHeader {
        system_id: GCS_SYSTEM_ID,
        component_id: GCS_COMPONENT_ID,
        sequence: sequence.fetch_add(1, Ordering::Relaxed),
    }
}

fn mission_targets_us(target_system: u8, target_component: u8) -> bool {
    (target_system == u8::try_from(GCS_SYSTEM_ID).unwrap_or(0) || target_system == 0)
        && (target_component == GCS_COMPONENT_ID || target_component == 0)
}

async fn heartbeat_loop(
    connection: MavConnection,
    alive: Arc<AtomicBool>,
    sequence: Arc<AtomicU8>,
) {
    let mut interval = time::interval(HEARTBEAT_INTERVAL);

    while alive.load(Ordering::Relaxed) {
        interval.tick().await;

        let message = MavMessage::HEARTBEAT(HEARTBEAT_DATA {
            custom_mode: 0,
            mavtype: MavType::MAV_TYPE_GCS,
            autopilot: mavlink::dialects::ardupilotmega::MavAutopilot::MAV_AUTOPILOT_INVALID,
            base_mode: MavModeFlag::empty(),
            system_status: MavState::MAV_STATE_ACTIVE,
            mavlink_version: 3,
        });

        if let Err(error) = connection.send(&gcs_header(&sequence), &message).await {
            tracing::debug!(error = ?error, "failed to send GCS heartbeat");
        }
    }
}

#[allow(clippy::cast_precision_loss)]
async fn stats_loop(counters: Arc<Counters>, events: mpsc::Sender<Event>, alive: Arc<AtomicBool>) {
    let mut interval = time::interval(STATS_INTERVAL);
    let mut last = Instant::now();

    while alive.load(Ordering::Relaxed) {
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

        match events.try_send(Event::Stats(stats)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                tracing::debug!("shell event queue full; dropping stats update");
            }
            Err(TrySendError::Closed(_)) => return,
        }
    }
}

fn encoded_size(buffer: &mut Vec<u8>, header: MavHeader, message: &MavMessage) -> u64 {
    buffer.clear();
    mavlink::write_v2_msg(buffer, header, message).map_or(0, |length| length as u64)
}

fn decode_message(header: MavHeader, message: &MavMessage) -> Vec<Event> {
    let mut events = Vec::new();

    match message {
        MavMessage::GPS_RAW_INT(data) => {
            events.push(Event::Gps(gps_sample(GpsSource::Gps1, data)));
        }
        MavMessage::GPS2_RAW(data) => {
            events.push(Event::Gps(gps2_sample(data)));
        }
        MavMessage::GLOBAL_POSITION_INT(data) => {
            if let Some(sample) = position_sample(data) {
                events.push(Event::Position(sample));
            }
        }
        MavMessage::HOME_POSITION(data) => {
            events.push(Event::Home(home_point(data)));
        }
        MavMessage::STATUSTEXT(data) => {
            events.push(Event::StatusText(StatusText {
                id: 0,
                severity: enum_label(&format!("{:?}", data.severity), "MAV_SEVERITY_"),
                text: char_array(&data.text),
                timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
                received_at: std::time::Instant::now(),
            }));
        }
        MavMessage::PARAM_VALUE(data) => {
            if let Some(param) = crate::params::parse_param_value(data) {
                events.push(Event::Param(param));
            }
        }
        MavMessage::BATTERY_STATUS(data) => {
            events.push(Event::Battery {
                id: data.id,
                battery: battery_info(data),
            });
        }
        MavMessage::HEARTBEAT(data) if is_autopilot_heartbeat(data) => {
            let vehicle_type = enum_label(&format!("{:?}", data.mavtype), "MAV_TYPE_");
            let autopilot = enum_label(&format!("{:?}", data.autopilot), "MAV_AUTOPILOT_");
            let vehicle = VehicleInfo {
                system_id: u8::try_from(header.system_id).unwrap_or(0),
                component_id: header.component_id,
                mode_name: carteuv_core::flight_mode_label(
                    &autopilot,
                    &vehicle_type,
                    data.custom_mode,
                ),
                vehicle_type,
                autopilot,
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

fn command_ack_info(command: MavCmd) -> (CommandAckKind, String) {
    match command {
        MavCmd::MAV_CMD_COMPONENT_ARM_DISARM => {
            (CommandAckKind::ArmDisarm, "Arm/disarm".to_owned())
        }
        MavCmd::MAV_CMD_DO_SET_MODE => (CommandAckKind::SetMode, "Set mode".to_owned()),
        _ => (
            CommandAckKind::Other,
            enum_label(&format!("{command:?}"), "MAV_CMD_"),
        ),
    }
}

fn command_ack_result(result: MavResult) -> CommandAckResult {
    match result {
        MavResult::MAV_RESULT_ACCEPTED => CommandAckResult::Accepted,
        MavResult::MAV_RESULT_TEMPORARILY_REJECTED => CommandAckResult::TemporarilyRejected,
        MavResult::MAV_RESULT_DENIED => CommandAckResult::Denied,
        MavResult::MAV_RESULT_UNSUPPORTED
        | MavResult::MAV_RESULT_COMMAND_LONG_ONLY
        | MavResult::MAV_RESULT_COMMAND_INT_ONLY
        | MavResult::MAV_RESULT_COMMAND_UNSUPPORTED_MAV_FRAME => CommandAckResult::Unsupported,
        MavResult::MAV_RESULT_FAILED => CommandAckResult::Failed,
        MavResult::MAV_RESULT_IN_PROGRESS => CommandAckResult::InProgress,
        MavResult::MAV_RESULT_CANCELLED => CommandAckResult::Cancelled,
        MavResult::MAV_RESULT_NOT_IN_CONTROL => CommandAckResult::NotInControl,
    }
}

fn is_autopilot_heartbeat(data: &HEARTBEAT_DATA) -> bool {
    data.autopilot != MavAutopilot::MAV_AUTOPILOT_INVALID
}

fn gps_sample(source: GpsSource, data: &GPS_RAW_INT_DATA) -> GpsSample {
    let point = GeoPoint::new(
        f64::from(data.lat) / 10_000_000.0,
        f64::from(data.lon) / 10_000_000.0,
        f64::from(data.alt) / 1000.0,
    );

    GpsSample {
        source,
        point,
        fix_type: data.fix_type as u8,
        satellites: (data.satellites_visible != u8::MAX).then_some(data.satellites_visible),
        hdop: (data.eph != u16::MAX).then_some(f32::from(data.eph) / 100.0),
    }
}

fn gps2_sample(data: &GPS2_RAW_DATA) -> GpsSample {
    let point = GeoPoint::new(
        f64::from(data.lat) / 10_000_000.0,
        f64::from(data.lon) / 10_000_000.0,
        f64::from(data.alt) / 1000.0,
    );

    GpsSample {
        source: GpsSource::Gps2,
        point,
        fix_type: data.fix_type as u8,
        satellites: (data.satellites_visible != u8::MAX).then_some(data.satellites_visible),
        hdop: (data.eph != u16::MAX).then_some(f32::from(data.eph) / 100.0),
    }
}

fn position_sample(data: &GLOBAL_POSITION_INT_DATA) -> Option<PositionSample> {
    if data.lat == i32::MIN || data.lon == i32::MIN || (data.lat == 0 && data.lon == 0) {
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

fn home_point(data: &HOME_POSITION_DATA) -> GeoPoint {
    GeoPoint::new(
        f64::from(data.latitude) / 10_000_000.0,
        f64::from(data.longitude) / 10_000_000.0,
        f64::from(data.altitude) / 1000.0,
    )
}

fn battery_info(data: &BATTERY_STATUS_DATA) -> Option<BatteryInfo> {
    let cells = data
        .voltages
        .iter()
        .copied()
        .filter(|voltage| *voltage != 0 && *voltage != u16::MAX)
        .collect::<Vec<_>>();

    if cells.is_empty() {
        return None;
    }

    Some(BatteryInfo {
        id: data.id,
        voltage_v: cells.iter().map(|voltage| f32::from(*voltage)).sum::<f32>() / 1000.0,
        current_a: (data.current_battery >= 0).then_some(f32::from(data.current_battery) / 100.0),
        remaining_pct: u8::try_from(data.battery_remaining)
            .ok()
            .filter(|percent| *percent <= 100),
        cell_count: cells.len(),
    })
}

fn param_type(value_type: &str) -> MavParamType {
    let value_type = value_type
        .strip_prefix("MAV_PARAM_TYPE_")
        .unwrap_or(value_type);

    match value_type {
        "UINT8" => MavParamType::MAV_PARAM_TYPE_UINT8,
        "INT8" => MavParamType::MAV_PARAM_TYPE_INT8,
        "UINT16" => MavParamType::MAV_PARAM_TYPE_UINT16,
        "INT16" => MavParamType::MAV_PARAM_TYPE_INT16,
        "UINT32" => MavParamType::MAV_PARAM_TYPE_UINT32,
        "INT32" => MavParamType::MAV_PARAM_TYPE_INT32,
        "UINT64" => MavParamType::MAV_PARAM_TYPE_UINT64,
        "INT64" => MavParamType::MAV_PARAM_TYPE_INT64,
        "REAL64" => MavParamType::MAV_PARAM_TYPE_REAL64,
        "REAL32" => MavParamType::MAV_PARAM_TYPE_REAL32,
        other => {
            tracing::warn!(
                value_type = other,
                "unknown MAVLink parameter type; falling back to REAL32"
            );
            MavParamType::MAV_PARAM_TYPE_REAL32
        }
    }
}

#[must_use]
pub fn normalize_url(url: &str) -> String {
    let url = url.trim();

    if url.starts_with("udp")
        || url.starts_with("tcp")
        || url.starts_with("serial")
        || url.starts_with("file")
    {
        return url.to_owned();
    }

    if !url.is_empty() && url.chars().all(|character| character.is_ascii_digit()) {
        return format!("udpin:0.0.0.0:{url}");
    }

    format!("udpin:{url}")
}

//! Application state and view models for `CarteUV`.
//!
//! The core keeps all durable UI state. The shell only translates `MAVLink`
//! traffic and tile bitmaps into [`events`](crate::events) and performs the
//! effects requested by [`CarteuvApp`](crate::CarteuvApp).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    sync::Arc,
    time::Instant,
};

/// Initial logical map viewport used before the shell reports a real size.
pub const MAP_VIEW_WIDTH: f64 = 1280.0;
pub const MAP_VIEW_HEIGHT: f64 = 720.0;

/// Size of one raster map tile in logical map pixels.
pub const TILE_SIZE: f64 = 256.0;

/// Maximum number of rendered trail vertices.
const MAX_TRAIL_POINTS: usize = 6000;

/// Number of raster tiles kept in the in-core cache.
const TILE_CACHE_CAPACITY: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
    pub alt: f64,
}

impl GeoPoint {
    #[must_use]
    pub fn new(lat: f64, lon: f64, alt: f64) -> Self {
        Self { lat, lon, alt }
    }

    #[must_use]
    pub fn is_valid(self) -> bool {
        self.lat.is_finite()
            && self.lon.is_finite()
            && self.alt.is_finite()
            && self.lat.abs() <= 90.0
            && self.lon.abs() <= 180.0
    }

    fn is_close_to(self, other: Self) -> bool {
        (self.lat - other.lat).abs() < 0.000_000_1 && (self.lon - other.lon).abs() < 0.000_000_1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpsSource {
    Gps1,
    Gps2,
}

impl GpsSource {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Gps1 => "GPS1",
            Self::Gps2 => "GPS2",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct GpsSample {
    pub source: GpsSource,
    pub point: GeoPoint,
    pub fix_type: u8,
    pub satellites: Option<u8>,
    pub hdop: Option<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct PositionSample {
    pub point: GeoPoint,
    pub heading_deg: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct VehicleInfo {
    pub system_id: u8,
    pub component_id: u8,
    pub vehicle_type: String,
    pub autopilot: String,
    pub armed: bool,
    pub custom_mode: u32,
    pub mode_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlightMode {
    pub id: u32,
    pub name: &'static str,
}

const COPTER_MODES: &[FlightMode] = &[
    FlightMode {
        id: 0,
        name: "STABILIZE",
    },
    FlightMode {
        id: 1,
        name: "ACRO",
    },
    FlightMode {
        id: 2,
        name: "ALT_HOLD",
    },
    FlightMode {
        id: 3,
        name: "AUTO",
    },
    FlightMode {
        id: 4,
        name: "GUIDED",
    },
    FlightMode {
        id: 5,
        name: "LOITER",
    },
    FlightMode { id: 6, name: "RTL" },
    FlightMode {
        id: 7,
        name: "CIRCLE",
    },
    FlightMode {
        id: 9,
        name: "LAND",
    },
    FlightMode {
        id: 11,
        name: "DRIFT",
    },
    FlightMode {
        id: 13,
        name: "SPORT",
    },
    FlightMode {
        id: 14,
        name: "FLIP",
    },
    FlightMode {
        id: 15,
        name: "AUTOTUNE",
    },
    FlightMode {
        id: 16,
        name: "POSHOLD",
    },
    FlightMode {
        id: 17,
        name: "BRAKE",
    },
    FlightMode {
        id: 18,
        name: "THROW",
    },
    FlightMode {
        id: 19,
        name: "AVOID_ADSB",
    },
    FlightMode {
        id: 20,
        name: "GUIDED_NOGPS",
    },
    FlightMode {
        id: 21,
        name: "SMART_RTL",
    },
    FlightMode {
        id: 22,
        name: "FLOWHOLD",
    },
    FlightMode {
        id: 23,
        name: "FOLLOW",
    },
    FlightMode {
        id: 24,
        name: "ZIGZAG",
    },
    FlightMode {
        id: 25,
        name: "SYSTEMID",
    },
    FlightMode {
        id: 26,
        name: "AUTOROTATE",
    },
    FlightMode {
        id: 27,
        name: "AUTO_RTL",
    },
];

const PLANE_MODES: &[FlightMode] = &[
    FlightMode {
        id: 0,
        name: "MANUAL",
    },
    FlightMode {
        id: 1,
        name: "CIRCLE",
    },
    FlightMode {
        id: 2,
        name: "STABILIZE",
    },
    FlightMode {
        id: 3,
        name: "TRAINING",
    },
    FlightMode {
        id: 4,
        name: "ACRO",
    },
    FlightMode {
        id: 5,
        name: "FBWA",
    },
    FlightMode {
        id: 6,
        name: "FBWB",
    },
    FlightMode {
        id: 7,
        name: "CRUISE",
    },
    FlightMode {
        id: 8,
        name: "AUTOTUNE",
    },
    FlightMode {
        id: 10,
        name: "AUTO",
    },
    FlightMode {
        id: 11,
        name: "RTL",
    },
    FlightMode {
        id: 12,
        name: "LOITER",
    },
    FlightMode {
        id: 13,
        name: "TAKEOFF",
    },
    FlightMode {
        id: 14,
        name: "AVOID_ADSB",
    },
    FlightMode {
        id: 15,
        name: "GUIDED",
    },
    FlightMode {
        id: 16,
        name: "INITIALISING",
    },
    FlightMode {
        id: 17,
        name: "QSTABILIZE",
    },
    FlightMode {
        id: 18,
        name: "QHOVER",
    },
    FlightMode {
        id: 19,
        name: "QLOITER",
    },
    FlightMode {
        id: 20,
        name: "QLAND",
    },
    FlightMode {
        id: 21,
        name: "QRTL",
    },
    FlightMode {
        id: 22,
        name: "QAUTOTUNE",
    },
    FlightMode {
        id: 23,
        name: "QACRO",
    },
    FlightMode {
        id: 24,
        name: "THERMAL",
    },
    FlightMode {
        id: 25,
        name: "LOITER_ALT_QLAND",
    },
];

const ROVER_MODES: &[FlightMode] = &[
    FlightMode {
        id: 0,
        name: "MANUAL",
    },
    FlightMode {
        id: 1,
        name: "ACRO",
    },
    FlightMode {
        id: 3,
        name: "STEERING",
    },
    FlightMode {
        id: 4,
        name: "HOLD",
    },
    FlightMode {
        id: 5,
        name: "LOITER",
    },
    FlightMode {
        id: 6,
        name: "FOLLOW",
    },
    FlightMode {
        id: 7,
        name: "SIMPLE",
    },
    FlightMode {
        id: 8,
        name: "DOCK",
    },
    FlightMode {
        id: 9,
        name: "CIRCLE",
    },
    FlightMode {
        id: 10,
        name: "AUTO",
    },
    FlightMode {
        id: 11,
        name: "RTL",
    },
    FlightMode {
        id: 12,
        name: "SMART_RTL",
    },
    FlightMode {
        id: 15,
        name: "GUIDED",
    },
    FlightMode {
        id: 16,
        name: "INITIALISING",
    },
];

const SUB_MODES: &[FlightMode] = &[
    FlightMode {
        id: 0,
        name: "STABILIZE",
    },
    FlightMode {
        id: 1,
        name: "ACRO",
    },
    FlightMode {
        id: 2,
        name: "ALT_HOLD",
    },
    FlightMode {
        id: 3,
        name: "AUTO",
    },
    FlightMode {
        id: 4,
        name: "GUIDED",
    },
    FlightMode {
        id: 7,
        name: "CIRCLE",
    },
    FlightMode {
        id: 9,
        name: "SURFACE",
    },
    FlightMode {
        id: 16,
        name: "POSHOLD",
    },
    FlightMode {
        id: 19,
        name: "MANUAL",
    },
    FlightMode {
        id: 20,
        name: "MOTOR_DETECT",
    },
    FlightMode {
        id: 21,
        name: "SURFTRAK",
    },
];

/// `ArduPilot` flight-mode table for the vehicle frame.
///
/// `ArduPilot` mode ids are autopilot-specific: a PX4 quadrotor uses different
/// `custom_mode` values for the same frame. Return an empty table for other
/// autopilots so the UI does not offer unsafe mode ids.
#[must_use]
pub fn flight_modes_for(autopilot: &str, vehicle_type: &str) -> &'static [FlightMode] {
    if !autopilot.to_ascii_uppercase().contains("ARDUPILOT") {
        return &[];
    }

    if vehicle_type.contains("FIXED_WING") || vehicle_type.contains("VTOL") {
        PLANE_MODES
    } else if vehicle_type.contains("ROVER") || vehicle_type.contains("BOAT") {
        ROVER_MODES
    } else if vehicle_type.contains("SUBMARINE") {
        SUB_MODES
    } else if vehicle_type.contains("COPTER")
        || vehicle_type.contains("ROTOR")
        || vehicle_type.contains("HELICOPTER")
        || vehicle_type.contains("COAXIAL")
    {
        COPTER_MODES
    } else {
        &[]
    }
}

#[must_use]
pub fn flight_mode_label(autopilot: &str, vehicle_type: &str, custom_mode: u32) -> String {
    flight_modes_for(autopilot, vehicle_type)
        .iter()
        .find(|mode| mode.id == custom_mode)
        .map_or_else(
            || format!("MODE {custom_mode}"),
            |mode| mode.name.to_owned(),
        )
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Stats {
    pub messages_per_sec: f64,
    pub bytes_per_sec: f64,
    pub total_messages: u64,
    pub total_bytes: u64,
}

impl Stats {
    #[must_use]
    pub fn bits_per_sec(self) -> f64 {
        self.bytes_per_sec * 8.0
    }
}

#[derive(Debug, Clone)]
pub struct StatusText {
    pub id: u64,
    pub severity: String,
    pub text: String,
    pub timestamp: String,
    pub received_at: Instant,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParamValue {
    pub name: String,
    /// Display group derived from the first name segment (`BATT4_MONITOR` -> `BATT`).
    pub group: String,
    pub value: f32,
    pub value_type: String,
    pub index: u16,
    pub count: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamWriteState {
    Pending,
    Confirmed,
    Failed,
}

#[derive(Debug, Clone, Copy)]
pub struct ParamWrite {
    pub request_id: u64,
    pub requested_value: f32,
    pub state: ParamWriteState,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamWriteView {
    pub state: ParamWriteState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandAckKind {
    ArmDisarm,
    SetMode,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandAckResult {
    Accepted,
    TemporarilyRejected,
    Denied,
    Unsupported,
    Failed,
    InProgress,
    Cancelled,
    NotInControl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandAckState {
    Pending,
    Result(CommandAckResult),
    TimedOut,
}

#[derive(Debug, Clone)]
pub struct CommandAckView {
    pub kind: CommandAckKind,
    pub command: String,
    pub state: CommandAckState,
    pub request_id: u64,
}

#[derive(Debug, Clone)]
pub struct ParamGroupView {
    pub name: String,
    pub params: Vec<ParamValue>,
    pub collapsed: bool,
}

/// Default number of parameters at or above which a group starts collapsed.
pub const PARAM_GROUP_FOLD_THRESHOLD: usize = 10;

#[derive(Debug, Clone, Copy)]
pub struct MissionItem {
    pub seq: u16,
    pub point: GeoPoint,
}

#[derive(Debug, Clone)]
pub struct MessageField {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct MessageSample {
    pub id: u32,
    pub name: String,
    pub system_id: u8,
    pub component_id: u8,
    pub fields: Arc<[MessageField]>,
}

#[derive(Debug, Clone)]
pub struct MessageInfo {
    pub id: u32,
    pub name: String,
    pub system_id: u8,
    pub component_id: u8,
    pub count: u64,
    pub fields: Arc<[MessageField]>,
}

#[derive(Debug, Clone)]
pub struct BatteryInfo {
    pub id: u8,
    pub voltage_v: f32,
    pub current_a: Option<f32>,
    pub remaining_pct: Option<u8>,
    pub cell_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MapSource {
    OpenStreetMap,
    Satellite,
}

impl MapSource {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenStreetMap => "OSM",
            Self::Satellite => "Satellite",
        }
    }

    #[must_use]
    pub fn attribution(self) -> &'static str {
        match self {
            Self::OpenStreetMap => "© OpenStreetMap contributors",
            Self::Satellite => "Esri World Imagery",
        }
    }

    #[must_use]
    pub fn tile_url(self, zoom: u8, x: u32, y: u32) -> String {
        match self {
            Self::OpenStreetMap => {
                format!("https://tile.openstreetmap.org/{zoom}/{x}/{y}.png")
            }
            Self::Satellite => format!(
                "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{zoom}/{y}/{x}"
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    pub source: MapSource,
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone)]
pub struct TileRequest {
    pub key: TileKey,
    pub url: String,
}

#[derive(Debug, Clone)]
pub struct TileData {
    pub key: TileKey,
    pub data_url: Arc<str>,
}

#[derive(Debug, Clone)]
pub struct ScanPort {
    pub port: u16,
    pub url: String,
    pub system_id: Option<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    pub ports: Vec<ScanPort>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkPhase {
    #[default]
    Disconnected,
    Scanning,
    Connecting,
    Connected,
    Disconnecting,
    Error,
}

impl LinkPhase {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Scanning => "scanning",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Disconnecting => "disconnecting",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionModel {
    pub input: String,
    pub phase: LinkPhase,
    pub url: Option<String>,
    pub detail: String,
    pub system_id: Option<u8>,
    pub component_id: Option<u8>,
    pub vehicle: Option<VehicleInfo>,
    pub params_requested: bool,
    pub mode_menu_open: bool,
}

impl Default for ConnectionModel {
    fn default() -> Self {
        Self {
            input: "udpin:0.0.0.0:14550".to_owned(),
            phase: LinkPhase::Disconnected,
            url: None,
            detail: "Not connected".to_owned(),
            system_id: None,
            component_id: None,
            vehicle: None,
            params_requested: false,
            mode_menu_open: false,
        }
    }
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct MapModel {
    pub center_lat: f64,
    pub center_lon: f64,
    pub zoom: u8,
    pub source: MapSource,
    pub follow: bool,
    pub show_vehicle: bool,
    pub show_gps1: bool,
    pub show_gps2: bool,
    pub show_mission: bool,
    pub show_mission_line: bool,
    pub view_adjusted_by_user: bool,
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub vehicle_trail: Vec<GeoPoint>,
    pub gps1_trail: Vec<GeoPoint>,
    pub gps2_trail: Vec<GeoPoint>,
    pub mission: BTreeMap<u16, GeoPoint>,
    pub home: Option<GeoPoint>,
    pub current: Option<GeoPoint>,
    pub heading_deg: Option<f64>,
    pub has_position: bool,
}

impl Default for MapModel {
    fn default() -> Self {
        Self {
            center_lat: 20.0,
            center_lon: 0.0,
            zoom: 2,
            source: MapSource::OpenStreetMap,
            follow: true,
            show_vehicle: true,
            show_gps1: true,
            show_gps2: true,
            show_mission: true,
            show_mission_line: true,
            view_adjusted_by_user: false,
            viewport_width: MAP_VIEW_WIDTH,
            viewport_height: MAP_VIEW_HEIGHT,
            vehicle_trail: Vec::new(),
            gps1_trail: Vec::new(),
            gps2_trail: Vec::new(),
            mission: BTreeMap::new(),
            home: None,
            current: None,
            heading_deg: None,
            has_position: false,
        }
    }
}

impl MapModel {
    pub fn push_vehicle(&mut self, point: GeoPoint) {
        push_trail_point(&mut self.vehicle_trail, point);
    }

    pub fn push_gps(&mut self, source: GpsSource, point: GeoPoint) {
        match source {
            GpsSource::Gps1 => push_trail_point(&mut self.gps1_trail, point),
            GpsSource::Gps2 => push_trail_point(&mut self.gps2_trail, point),
        }
    }

    pub fn upsert_mission_item(&mut self, item: MissionItem) {
        self.mission.insert(item.seq, item.point);
    }
}

fn push_trail_point(trail: &mut Vec<GeoPoint>, point: GeoPoint) {
    if !point.is_valid() {
        return;
    }

    if let Some(last) = trail.last()
        && last.is_close_to(point)
    {
        return;
    }

    trail.push(point);

    if trail.len() > MAX_TRAIL_POINTS {
        // Drop a chunk at once instead of moving the whole buffer for every
        // incoming position sample.
        let overflow = trail.len() - MAX_TRAIL_POINTS;
        let to_drop = overflow.max(MAX_TRAIL_POINTS / 10).min(trail.len());
        trail.drain(0..to_drop);
    }
}

#[derive(Debug, Clone, Default)]
pub struct InspectorModel {
    pub messages: BTreeMap<String, MessageInfo>,
    pub filter: String,
    pub paused: bool,
    pub selected: Option<String>,
    pub cleared_messages: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightView {
    Inspector,
    Messages,
    Params,
    Closed,
}

impl RightView {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Inspector => "Inspector",
            Self::Messages => "Messages",
            Self::Params => "Parameters",
            Self::Closed => "Closed",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RightPanelModel {
    pub split: bool,
    pub top: RightView,
    pub bottom: RightView,
}

impl Default for RightPanelModel {
    fn default() -> Self {
        Self {
            split: true,
            top: RightView::Inspector,
            bottom: RightView::Messages,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AppOptions {
    pub font_size: f32,
}

pub const DEFAULT_FONT_SIZE: f32 = 13.0;
pub const MIN_FONT_SIZE: f32 = 10.0;
pub const MAX_FONT_SIZE: f32 = 22.0;
pub const MAX_FORWARD_HISTORY: usize = 10;

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Model {
    pub connection: ConnectionModel,
    pub proxy_input: String,
    pub proxy_targets: Vec<String>,
    pub proxy_history: Vec<String>,
    pub proxy_history_open: bool,
    pub options: AppOptions,
    pub command_ack: Option<CommandAckView>,
    pub next_command_request_id: u64,
    pub map: MapModel,
    pub inspector: InspectorModel,
    pub statustexts: Vec<StatusText>,
    pub batteries: BTreeMap<u8, BatteryInfo>,
    pub video: VideoModel,
    pub video_editing: VideoChannel,
    pub main_view: MainViewModel,
    pub params: BTreeMap<String, ParamValue>,
    pub param_groups: Arc<Vec<ParamGroupView>>,
    pub param_count: usize,
    pub param_filter: String,
    pub param_group_folds: BTreeMap<String, bool>,
    pub param_writes: BTreeMap<String, ParamWrite>,
    pub next_param_request_id: u64,
    pub right: RightPanelModel,
    pub stats: Stats,
    pub scan_results: Vec<ScanPort>,
    pub next_statustext_id: u64,
    pub(crate) tiles: HashMap<TileKey, Arc<str>>,
    pub(crate) tile_order: VecDeque<TileKey>,
    pub(crate) last_tile_request: BTreeSet<TileKey>,
}

impl Model {
    /// Rebuild the filtered parameter groups after a parameter or the filter
    /// changes, so the view does not regroup the whole set on every update.
    pub(crate) fn refresh_param_groups(&mut self) {
        let filter = self.param_filter.trim().to_lowercase();
        let prefixes = filter.contains('&').then(|| {
            filter
                .split('&')
                .map(str::trim)
                .filter(|term| !term.is_empty())
                .collect::<Vec<_>>()
        });
        let mut groups = BTreeMap::<String, Vec<ParamValue>>::new();
        let mut count = 0_usize;

        for param in self.params.values() {
            let matches = match &prefixes {
                Some(prefixes) => {
                    let name = param.name.to_lowercase();
                    prefixes.is_empty() || prefixes.iter().any(|prefix| name.starts_with(prefix))
                }
                None if filter.is_empty() => true,
                None => param.name.to_lowercase().contains(filter.as_str()),
            };

            if !matches {
                continue;
            }

            count += 1;
            groups
                .entry(param.group.clone())
                .or_default()
                .push(param.clone());
        }

        self.param_count = count;
        self.param_groups = Arc::new(
            groups
                .into_iter()
                .map(|(name, params)| {
                    let collapsed = self
                        .param_group_folds
                        .get(&name)
                        .copied()
                        .unwrap_or(params.len() >= PARAM_GROUP_FOLD_THRESHOLD);
                    ParamGroupView {
                        name,
                        params,
                        collapsed,
                    }
                })
                .collect(),
        );
    }

    pub(crate) fn insert_tile(&mut self, tile: TileData) {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.tiles.entry(tile.key) {
            slot.insert(tile.data_url);
            self.tile_order.push_back(tile.key);
        }

        while self.tiles.len() > TILE_CACHE_CAPACITY {
            let Some(oldest) = self.tile_order.pop_front() else {
                break;
            };
            self.tiles.remove(&oldest);
        }
    }
}

#[derive(Debug, Clone)]
pub struct MapTileView {
    pub key: TileKey,
    pub x: f64,
    pub y: f64,
    pub data_url: Option<Arc<str>>,
}

#[derive(Debug, Clone)]
pub struct TrailView {
    pub points: Vec<(f64, f64)>,
}

#[derive(Debug, Clone)]
pub struct MissionItemView {
    pub seq: u16,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoChannel {
    #[default]
    One,
    Two,
}

impl VideoChannel {
    pub const ALL: [Self; 2] = [Self::One, Self::Two];

    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Self::One => 0,
            Self::Two => 1,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::One => "CAM1",
            Self::Two => "CAM2",
        }
    }

    #[must_use]
    pub fn short_label(self) -> &'static str {
        match self {
            Self::One => "C1",
            Self::Two => "C2",
        }
    }

    #[must_use]
    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoCodec {
    #[default]
    H264,
    H265,
}

impl VideoCodec {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H264",
            Self::H265 => "H265",
        }
    }

    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::H264 => Self::H265,
            Self::H265 => Self::H264,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VideoSourceConfig {
    pub url: String,
    pub codec: VideoCodec,
}

/// Default local RTSP feeds used until the user changes them in the UI.
#[must_use]
pub fn default_video_source(channel: VideoChannel) -> VideoSourceConfig {
    let stream = match channel {
        VideoChannel::One => "cam1",
        VideoChannel::Two => "cam2",
    };

    VideoSourceConfig {
        url: format!("rtsp://127.0.0.1:8554/{stream}"),
        codec: VideoCodec::H264,
    }
}

#[derive(Debug, Clone)]
pub struct VideoModel {
    pub frames: [Option<VideoFrame>; VideoChannel::ALL.len()],
    pub errors: [Option<String>; VideoChannel::ALL.len()],
    pub sources: [VideoSourceConfig; VideoChannel::ALL.len()],
    pub running: [bool; VideoChannel::ALL.len()],
    pub history: [Vec<String>; VideoChannel::ALL.len()],
}

impl Default for VideoModel {
    fn default() -> Self {
        Self {
            frames: std::array::from_fn(|_| None),
            errors: std::array::from_fn(|_| None),
            sources: std::array::from_fn(|index| {
                default_video_source(VideoChannel::from_index(index))
            }),
            running: std::array::from_fn(|_| false),
            history: std::array::from_fn(|_| Vec::new()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub channel: VideoChannel,
    pub data_url: Arc<str>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainPane {
    #[default]
    Map,
    Video,
    Closed,
}

impl MainPane {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Map => "MAP",
            Self::Video => "VID",
            Self::Closed => "CLOSED",
        }
    }
}

#[derive(Debug, Clone)]
pub struct MainViewModel {
    /// Show the video and map side by side instead of one full-width pane.
    pub split: bool,
    /// Pane shown when split mode is collapsed.
    pub selected: MainPane,
}

impl Default for MainViewModel {
    fn default() -> Self {
        Self {
            split: false,
            selected: MainPane::Map,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct VideoPaneView {
    pub channel: VideoChannel,
    pub frame: Option<Arc<str>>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub error: Option<String>,
    pub source_url: String,
    pub codec: VideoCodec,
    pub running: bool,
    pub history: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct VideoPanelView {
    pub cameras: [VideoPaneView; VideoChannel::ALL.len()],
    pub editing: VideoChannel,
}

impl Default for VideoPanelView {
    fn default() -> Self {
        Self {
            cameras: std::array::from_fn(|index| VideoPaneView {
                channel: VideoChannel::from_index(index),
                ..VideoPaneView::default()
            }),
            editing: VideoChannel::One,
        }
    }
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct MapView {
    pub center_lat: f64,
    pub center_lon: f64,
    pub zoom: u8,
    pub source: MapSource,
    pub attribution: &'static str,
    pub follow: bool,
    pub show_vehicle: bool,
    pub show_gps1: bool,
    pub show_gps2: bool,
    pub show_mission: bool,
    pub show_mission_line: bool,
    pub width: f64,
    pub height: f64,
    pub tiles: Vec<MapTileView>,
    pub vehicle_trail: TrailView,
    pub gps1_trail: TrailView,
    pub gps2_trail: TrailView,
    pub mission: Vec<MissionItemView>,
    pub home: Option<(f64, f64)>,
    pub current: Option<(f64, f64)>,
    pub heading_deg: Option<f64>,
    pub has_position: bool,
}

#[derive(Debug, Clone, Default)]
pub struct InspectorView {
    pub messages: Vec<MessageInfo>,
    pub filter: String,
    pub paused: bool,
    pub selected: Option<MessageInfo>,
}

#[derive(Debug, Clone, Default)]
pub struct ViewModel {
    pub connection: ConnectionModel,
    pub proxy_input: String,
    pub proxy_targets: Vec<String>,
    pub proxy_history: Vec<String>,
    pub proxy_history_open: bool,
    pub options: AppOptions,
    pub command_ack: Option<CommandAckView>,
    pub map: MapView,
    pub inspector: InspectorView,
    pub statustexts: Vec<StatusText>,
    pub batteries: Vec<BatteryInfo>,
    pub video: VideoPanelView,
    pub main_view: MainViewModel,
    pub param_groups: Arc<Vec<ParamGroupView>>,
    pub param_count: usize,
    pub param_filter: String,
    pub param_writes: BTreeMap<String, ParamWriteView>,
    pub right: RightPanelModel,
    pub stats: Stats,
    pub scan_results: Vec<ScanPort>,
    /// Monotonic snapshot id, assigned by the shell. Keeps `PartialEq`
    /// reflexive while still making every published snapshot compare unequal.
    pub generation: u64,
}

impl PartialEq for ViewModel {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

impl Default for MapView {
    fn default() -> Self {
        let map = MapModel::default();

        Self {
            center_lat: map.center_lat,
            center_lon: map.center_lon,
            zoom: map.zoom,
            source: map.source,
            attribution: map.source.attribution(),
            follow: map.follow,
            show_vehicle: map.show_vehicle,
            show_gps1: map.show_gps1,
            show_gps2: map.show_gps2,
            show_mission: map.show_mission,
            show_mission_line: map.show_mission_line,
            width: map.viewport_width,
            height: map.viewport_height,
            tiles: Vec::new(),
            vehicle_trail: TrailView { points: Vec::new() },
            gps1_trail: TrailView { points: Vec::new() },
            gps2_trail: TrailView { points: Vec::new() },
            mission: Vec::new(),
            home: None,
            current: None,
            heading_deg: None,
            has_position: false,
        }
    }
}

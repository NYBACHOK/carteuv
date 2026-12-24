//! Events accepted by the Crux core.
//!
//! The shell translates everything that happens outside the core into these
//! values. Keeping the `MAVLink` crate out of the core keeps the application
//! logic testable and independent from the transport.

use crate::model::{
    AppOptions, BatteryInfo, CommandAckKind, CommandAckResult, GeoPoint, GpsSample, MainPane,
    MapSource, MessageSample, MissionItem, ParamValue, PositionSample, RightView, ScanResult,
    Stats, StatusText, TileData, TileKey, VehicleInfo, VideoChannel, VideoFrame,
};

#[derive(Debug, Clone)]
pub enum Event {
    /// Sent once when the shell has started.
    Init { auto_scan: bool },
    /// Local UI interaction.
    Ui(UiEvent),
    /// Transport lifecycle update.
    Link(LinkEvent),
    /// The vehicle acknowledged a command with a `MAVLink` `COMMAND_ACK`.
    CommandAck {
        kind: CommandAckKind,
        command: String,
        result: CommandAckResult,
        request_id: u64,
    },
    /// The shell did not observe a matching `COMMAND_ACK` in time.
    CommandAckTimeout {
        kind: CommandAckKind,
        request_id: u64,
    },
    /// A decoded GPS receiver sample.
    Gps(GpsSample),
    /// A decoded global position sample.
    Position(PositionSample),
    /// Home position reported by the vehicle.
    Home(GeoPoint),
    /// A `MAVLink` message for the inspector.
    Message(MessageSample),
    /// A text message from the vehicle.
    StatusText(StatusText),
    /// A parameter value.
    Param(ParamValue),
    /// The vehicle did not confirm a parameter write in time.
    ParamWriteTimeout { name: String, request_id: u64 },
    /// A resolved parameter write indicator can be cleared.
    ParamWriteSettled { name: String, request_id: u64 },
    /// One mission item received from the vehicle.
    MissionItem(MissionItem),
    /// The mission download restarted; discard any previously shown items.
    MissionCleared,
    /// One decoded video frame from a `GStreamer` feed.
    VideoFrame(VideoFrame),
    /// A `GStreamer` feed failed or is unavailable.
    VideoError {
        channel: VideoChannel,
        error: String,
    },
    /// Recent stream URLs for one camera.
    VideoHistory {
        channel: VideoChannel,
        entries: Vec<String>,
    },
    /// Recent forwarding targets for quick reuse.
    ForwardHistory(Vec<String>),
    /// Application options loaded from persistent storage.
    OptionsLoaded(AppOptions),
    /// Vehicle heartbeat information.
    Heartbeat(VehicleInfo),
    /// Latest state for one battery, or `None` when the battery is missing.
    Battery {
        id: u8,
        battery: Option<BatteryInfo>,
    },
    /// Updated transport statistics.
    Stats(Stats),
    /// One or more raster map tiles finished downloading.
    TilesLoaded(Vec<TileData>),
    /// Tile downloads failed and may be retried on the next map change.
    TilesFailed(Vec<TileKey>),
    /// UDP `MAVLink` autodetection finished.
    ScanFinished(ScanResult),
}

#[derive(Debug, Clone)]
pub enum LinkEvent {
    Connecting {
        url: String,
    },
    Connected {
        url: String,
        system_id: u8,
        component_id: u8,
    },
    Disconnected,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    ConnectionInputChanged(String),
    ConnectToggle,
    ScanClicked,

    MapZoomIn,
    MapZoomOut,
    MapFollowToggle,
    MapFit,
    MapPan { dx: f64, dy: f64 },
    MapSourceToggle,
    MapSource(MapSource),
    MapResize { width: f64, height: f64 },
    ToggleVehicleTrail,
    ToggleGps1Trail,
    ToggleGps2Trail,
    ToggleMissionWaypoints,
    ToggleMissionLine,

    ProxyInputChanged(String),
    ProxyAdd,
    ProxyRemove(String),
    ProxyHistoryToggle,
    ProxyHistorySelect(String),

    SetArmed { arm: bool },
    ToggleModeMenu,
    SetMode { mode: u32 },
    ClearTrails,

    InspectorFilterChanged(String),
    InspectorPauseToggle,
    InspectorClear,
    InspectorSelect(String),

    RequestParams,
    ParamFilterChanged(String),
    SetParam { name: String, value: f32 },
    ToggleParamGroup(String),

    RightSelectTop(RightView),
    RightSelectBottom(RightView),
    FontSizeChanged(f32),

    MainSelect(MainPane),
    VideoSelectChannel(VideoChannel),
    VideoSourceChanged { channel: VideoChannel, url: String },
    VideoStart(VideoChannel),
    VideoStop(VideoChannel),
    VideoCodecToggle(VideoChannel),
}

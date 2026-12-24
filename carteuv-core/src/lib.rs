//! Shared application core for `CarteUV`.
//!
//! The whole application state machine is implemented as a Crux app. Shells
//! (currently the Rust shell in `carteuv-common`) feed events in and execute
//! the requested effects. The UI crate renders the resulting view model.

pub mod app;
pub mod effects;
pub mod events;
pub mod geo;
pub mod model;

pub use app::CarteuvApp;
pub use effects::Effect;
pub use events::{Event, LinkEvent, UiEvent};
pub use model::{
    AppOptions, BatteryInfo, CommandAckKind, CommandAckResult, CommandAckState, CommandAckView,
    ConnectionModel, DEFAULT_FONT_SIZE, FlightMode, GeoPoint, GpsSample, GpsSource, InspectorModel,
    InspectorView, LinkPhase, MAP_VIEW_HEIGHT, MAP_VIEW_WIDTH, MAX_FONT_SIZE, MAX_FORWARD_HISTORY,
    MIN_FONT_SIZE, MainPane, MainViewModel, MapModel, MapSource, MapTileView, MapView,
    MessageField, MessageInfo, MessageSample, MissionItem, MissionItemView, Model, ParamValue,
    ParamWrite, ParamWriteState, ParamWriteView, PositionSample, RightPanelModel, RightView,
    ScanPort, ScanResult, Stats, StatusText, TILE_SIZE, TileData, TileKey, TileRequest, TrailView,
    VehicleInfo, VideoChannel, VideoCodec, VideoFrame, VideoModel, VideoPaneView, VideoPanelView,
    VideoSourceConfig, ViewModel, default_video_source, flight_mode_label, flight_modes_for,
};

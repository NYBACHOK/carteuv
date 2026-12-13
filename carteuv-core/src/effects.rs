//! Effects requested by the core and handled by the Rust shell.

use crux_core::{capability::Operation, render::RenderOperation};

use crate::model::{TileRequest, VideoChannel, VideoSourceConfig};

#[derive(Debug, Clone)]
pub struct ScanPortsOperation;

impl Operation for ScanPortsOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct ConnectOperation {
    pub url: String,
}

impl Operation for ConnectOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct DisconnectOperation;

impl Operation for DisconnectOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct RequestParamsOperation;

impl Operation for RequestParamsOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct SetParamOperation {
    pub name: String,
    pub value: f32,
    pub value_type: String,
    pub request_id: u64,
}

impl Operation for SetParamOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct ArmDisarmOperation {
    pub arm: bool,
}

impl Operation for ArmDisarmOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct SetModeOperation {
    pub mode: u32,
}

impl Operation for SetModeOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct SetForwardingOperation {
    pub targets: Vec<String>,
}

impl Operation for SetForwardingOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct FetchTilesOperation {
    pub tiles: Vec<TileRequest>,
}

impl Operation for FetchTilesOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct VideoOperation {
    pub channel: VideoChannel,
    pub source: VideoSourceConfig,
}

impl Operation for VideoOperation {
    type Output = ();
}

#[derive(Debug, Clone)]
pub struct VideoStopOperation {
    pub channel: VideoChannel,
}

impl Operation for VideoStopOperation {
    type Output = ();
}

/// Effects requested by the core.
///
/// All variants are fire-and-forget notifications sent with
/// `Command::notify_shell`; the shell must never resolve them. Progress and
/// failures are reported back through [`Event`](crate::Event) values instead:
///
/// * `Scan` reports through [`Event::ScanFinished`](crate::Event::ScanFinished).
/// * `Connect` / `Disconnect` report through [`LinkEvent`](crate::LinkEvent).
/// * `FetchTiles` reports through [`Event::TilesLoaded`](crate::Event::TilesLoaded).
/// * `SetParam` reports through [`Event::Param`](crate::Event::Param) on
///   confirmation, or [`Event::ParamWriteTimeout`](crate::Event::ParamWriteTimeout)
///   when no matching value arrives. The shell later sends
///   [`Event::ParamWriteSettled`](crate::Event::ParamWriteSettled) to clear the
///   resolved indicator.
/// * `Render`, `RequestParams`, `SetForwarding`, `ArmDisarm` and `SetMode` are
///   best-effort actions.
#[crux_core::macros::effect]
pub enum Effect {
    Render(RenderOperation),
    Scan(ScanPortsOperation),
    Connect(ConnectOperation),
    Disconnect(DisconnectOperation),
    RequestParams(RequestParamsOperation),
    SetParam(SetParamOperation),
    SetForwarding(SetForwardingOperation),
    FetchTiles(FetchTilesOperation),
    Video(VideoOperation),
    VideoStop(VideoStopOperation),
    ArmDisarm(ArmDisarmOperation),
    SetMode(SetModeOperation),
}

//! Effects requested by the core and handled by the Rust shell.

use crux_core::{capability::Operation, render::RenderOperation};

use crate::model::{ScanResult, TileRequest};

#[derive(Debug, Clone)]
pub struct ScanPortsOperation;

impl Operation for ScanPortsOperation {
    type Output = ScanResult;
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

#[crux_core::macros::effect]
pub enum Effect {
    Render(RenderOperation),
    Scan(ScanPortsOperation),
    Connect(ConnectOperation),
    Disconnect(DisconnectOperation),
    RequestParams(RequestParamsOperation),
    SetForwarding(SetForwardingOperation),
    FetchTiles(FetchTilesOperation),
}

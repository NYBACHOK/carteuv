//! Crux application implementation.

use std::{collections::BTreeSet, sync::Arc, time::Duration};

use crux_core::{Command, render::render};

use crate::{
    effects::{
        ArmDisarmOperation, ConnectOperation, DisconnectOperation, Effect, FetchTilesOperation,
        RecordForwardHistoryOperation, RequestParamsOperation, SaveOptionsOperation,
        ScanPortsOperation, SetForwardingOperation, SetModeOperation, SetParamOperation,
        VideoOperation, VideoStopOperation,
    },
    events::{Event, LinkEvent, UiEvent},
    geo::{
        all_view_points, build_map_view, clamp_zoom, fit_view, missing_tile_requests, pan_center,
    },
    model::{
        AppOptions, CommandAckKind, CommandAckResult, CommandAckView, GeoPoint, GpsSample,
        InspectorView, LinkPhase, MAX_FONT_SIZE, MAX_FORWARD_HISTORY, MIN_FONT_SIZE, MainPane,
        MapSource, MessageInfo, Model, ParamWrite, ParamWriteState, ParamWriteView,
        RightPanelModel, RightView, Stats, VideoChannel, VideoPaneView, VideoPanelView, ViewModel,
        flight_modes_for,
    },
};

const MAX_STATUSTEXTS: usize = 500;
const FIRST_FIX_ZOOM: u8 = 16;
const MAX_VIEWPORT_SIZE: f64 = 8192.0;

#[derive(Debug, Default)]
pub struct CarteuvApp;

impl crux_core::App for CarteuvApp {
    type Event = Event;
    type Model = Model;
    type ViewModel = ViewModel;
    type Effect = Effect;

    #[allow(clippy::too_many_lines)]
    fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
        let mut commands: Vec<Command<Effect, Event>> = Vec::new();
        let mut tiles_changed = false;

        match event {
            Event::Init { auto_scan } => {
                if auto_scan {
                    model.connection.phase = LinkPhase::Scanning;
                    "Looking for a MAVLink stream…".clone_into(&mut model.connection.detail);
                    commands.push(scan_command());
                } else {
                    "Ready — enter a MAVLink address or press Connect"
                        .clone_into(&mut model.connection.detail);
                }
                tiles_changed = true;
            }
            Event::Ui(ui) => match ui {
                UiEvent::ConnectionInputChanged(value) => {
                    model.connection.input = value;
                }
                UiEvent::ConnectToggle => match model.connection.phase {
                    LinkPhase::Connected | LinkPhase::Connecting => {
                        model.connection.phase = LinkPhase::Disconnecting;
                        "Disconnecting…".clone_into(&mut model.connection.detail);
                        let command: Command<Effect, Event> =
                            Command::notify_shell(DisconnectOperation).into();
                        commands.push(command);
                    }
                    LinkPhase::Disconnected | LinkPhase::Error | LinkPhase::Scanning => {
                        let url = model.connection.input.trim().to_owned();
                        if url.is_empty() {
                            model.connection.phase = LinkPhase::Error;
                            "Enter a MAVLink address first"
                                .clone_into(&mut model.connection.detail);
                        } else {
                            model.connection.phase = LinkPhase::Connecting;
                            model.connection.detail = format!("Connecting to {url}…");
                            let command: Command<Effect, Event> =
                                Command::notify_shell(ConnectOperation { url }).into();
                            commands.push(command);
                        }
                    }
                    LinkPhase::Disconnecting => {}
                },
                UiEvent::ScanClicked => {
                    if model.connection.phase == LinkPhase::Scanning {
                        "Scan already in progress".clone_into(&mut model.connection.detail);
                    } else if matches!(
                        model.connection.phase,
                        LinkPhase::Connected | LinkPhase::Connecting | LinkPhase::Disconnecting
                    ) {
                        "Disconnect before scanning for another stream"
                            .clone_into(&mut model.connection.detail);
                    } else {
                        model.connection.phase = LinkPhase::Scanning;
                        "Scanning UDP ports…".clone_into(&mut model.connection.detail);
                        commands.push(scan_command());
                    }
                }

                UiEvent::MapZoomIn => {
                    model.map.zoom = clamp_zoom(model.map.zoom.saturating_add(1));
                    model.map.view_adjusted_by_user = true;
                    tiles_changed = true;
                }
                UiEvent::MapZoomOut => {
                    model.map.zoom = clamp_zoom(model.map.zoom.saturating_sub(1));
                    model.map.view_adjusted_by_user = true;
                    tiles_changed = true;
                }
                UiEvent::MapFollowToggle => {
                    model.map.follow = !model.map.follow;
                    model.map.view_adjusted_by_user = true;
                    if model.map.follow
                        && let Some(current) = model.map.current
                    {
                        model.map.center_lat = current.lat;
                        model.map.center_lon = current.lon;
                        tiles_changed = true;
                    }
                }
                UiEvent::MapFit => {
                    let points = all_view_points(&model.map);
                    if let Some((lat, lon, zoom)) =
                        fit_view(points, model.map.viewport_width, model.map.viewport_height)
                    {
                        model.map.center_lat = lat;
                        model.map.center_lon = lon;
                        model.map.zoom = zoom;
                        model.map.follow = false;
                        model.map.view_adjusted_by_user = true;
                        tiles_changed = true;
                    }
                }
                UiEvent::MapPan { dx, dy } => {
                    let (lat, lon) = pan_center(
                        model.map.center_lat,
                        model.map.center_lon,
                        model.map.zoom,
                        dx,
                        dy,
                    );
                    model.map.center_lat = lat;
                    model.map.center_lon = lon;
                    model.map.follow = false;
                    model.map.view_adjusted_by_user = true;
                    tiles_changed = true;
                }
                UiEvent::MapSourceToggle => {
                    model.map.source = match model.map.source {
                        MapSource::OpenStreetMap => MapSource::Satellite,
                        MapSource::Satellite => MapSource::OpenStreetMap,
                    };
                    tiles_changed = true;
                }
                UiEvent::MapSource(source) => {
                    model.map.source = source;
                    tiles_changed = true;
                }
                UiEvent::MapResize { width, height } => {
                    if width.is_finite() && height.is_finite() {
                        let width = width.clamp(1.0, MAX_VIEWPORT_SIZE);
                        let height = height.clamp(1.0, MAX_VIEWPORT_SIZE);

                        if (model.map.viewport_width - width).abs() > 0.5
                            || (model.map.viewport_height - height).abs() > 0.5
                        {
                            model.map.viewport_width = width;
                            model.map.viewport_height = height;
                            tiles_changed = true;
                        }
                    }
                }
                UiEvent::ToggleVehicleTrail => {
                    model.map.show_vehicle = !model.map.show_vehicle;
                }
                UiEvent::ToggleGps1Trail => {
                    model.map.show_gps1 = !model.map.show_gps1;
                }
                UiEvent::ToggleGps2Trail => {
                    model.map.show_gps2 = !model.map.show_gps2;
                }
                UiEvent::ToggleMissionWaypoints => {
                    model.map.show_mission = !model.map.show_mission;
                }
                UiEvent::ToggleMissionLine => {
                    model.map.show_mission_line = !model.map.show_mission_line;
                }
                UiEvent::ClearTrails => {
                    model.map.vehicle_trail.clear();
                    model.map.gps1_trail.clear();
                    model.map.gps2_trail.clear();
                }

                UiEvent::ProxyInputChanged(value) => {
                    model.proxy_input = value;
                }
                UiEvent::ProxyAdd => {
                    let target = model.proxy_input.trim().to_owned();
                    add_proxy_target(model, &mut commands, &target);
                }
                UiEvent::ProxyRemove(target) => {
                    model.proxy_targets.retain(|item| item != &target);
                    commands.push(forwarding_command(model));
                }
                UiEvent::ProxyHistoryToggle => {
                    if !model.proxy_history.is_empty() {
                        model.proxy_history_open = !model.proxy_history_open;
                    }
                }
                UiEvent::ProxyHistorySelect(target) => {
                    add_proxy_target(model, &mut commands, &target);
                }

                UiEvent::SetArmed { arm } => {
                    if model.connection.phase == LinkPhase::Connected
                        && model.connection.vehicle.is_some()
                    {
                        let request_id = model.next_command_request_id;
                        model.next_command_request_id =
                            model.next_command_request_id.wrapping_add(1);
                        model.command_ack = Some(CommandAckView {
                            kind: CommandAckKind::ArmDisarm,
                            command: if arm { "Arm" } else { "Disarm" }.to_owned(),
                            result: CommandAckResult::Pending,
                            request_id,
                        });

                        let command: Command<Effect, Event> =
                            Command::notify_shell(ArmDisarmOperation { arm, request_id }).into();
                        commands.push(command);
                    }
                }
                UiEvent::ToggleModeMenu => {
                    model.connection.mode_menu_open = model.connection.phase
                        == LinkPhase::Connected
                        && model.connection.vehicle.is_some()
                        && !model.connection.mode_menu_open;
                }
                UiEvent::SetMode { mode } => {
                    model.connection.mode_menu_open = false;
                    if model.connection.phase == LinkPhase::Connected
                        && let Some(vehicle) = &model.connection.vehicle
                        && let Some(mode_info) =
                            flight_modes_for(&vehicle.autopilot, &vehicle.vehicle_type)
                                .iter()
                                .find(|candidate| candidate.id == mode)
                    {
                        let request_id = model.next_command_request_id;
                        model.next_command_request_id =
                            model.next_command_request_id.wrapping_add(1);
                        model.command_ack = Some(CommandAckView {
                            kind: CommandAckKind::SetMode,
                            command: format!("Mode {}", mode_info.name),
                            result: CommandAckResult::Pending,
                            request_id,
                        });

                        let command: Command<Effect, Event> =
                            Command::notify_shell(SetModeOperation { mode, request_id }).into();
                        commands.push(command);
                    }
                }

                UiEvent::InspectorFilterChanged(value) => {
                    model.inspector.filter = value;
                }
                UiEvent::InspectorPauseToggle => {
                    model.inspector.paused = !model.inspector.paused;
                }
                UiEvent::InspectorClear => {
                    model.inspector.messages.clear();
                    model.inspector.selected = None;
                }
                UiEvent::InspectorSelect(name) => {
                    model.inspector.selected = Some(name);
                }

                UiEvent::RequestParams => {
                    if model.connection.phase == LinkPhase::Connected {
                        model.params.clear();
                        model.param_writes.clear();
                        model.refresh_param_groups();
                    }

                    let command: Command<Effect, Event> =
                        Command::notify_shell(RequestParamsOperation).into();
                    commands.push(command);
                }
                UiEvent::ParamFilterChanged(value) => {
                    model.param_filter = value;
                    model.refresh_param_groups();
                }
                UiEvent::SetParam { name, value } => {
                    if model.connection.phase == LinkPhase::Connected
                        && value.is_finite()
                        && let Some(param) = model.params.get(&name)
                    {
                        let request_id = model.next_param_request_id;
                        model.next_param_request_id = model.next_param_request_id.wrapping_add(1);
                        model.param_writes.insert(
                            name.clone(),
                            ParamWrite {
                                request_id,
                                requested_value: value,
                                state: ParamWriteState::Pending,
                            },
                        );

                        let command: Command<Effect, Event> =
                            Command::notify_shell(SetParamOperation {
                                name,
                                value,
                                value_type: param.value_type.clone(),
                                request_id,
                            })
                            .into();
                        commands.push(command);
                    }
                }
                UiEvent::ToggleParamGroup(name) => {
                    if let Some(group) = model.param_groups.iter().find(|group| group.name == name)
                    {
                        model.param_group_folds.insert(name, !group.collapsed);
                        model.refresh_param_groups();
                    }
                }

                UiEvent::RightSelectTop(view) => {
                    let right = &mut model.right;

                    if right.top == view {
                        right.top = RightView::Closed;
                    } else {
                        right.top = view;
                    }

                    normalize_right_panel(right);
                }
                UiEvent::RightSelectBottom(view) => {
                    let right = &mut model.right;

                    if right.split {
                        if right.bottom == view || right.top == view {
                            right.bottom = RightView::Closed;
                        } else {
                            right.bottom = view;
                        }
                    } else if right.top == view {
                        // The tab is already the only open pane.
                    } else {
                        right.bottom = view;
                        right.split = true;
                    }

                    normalize_right_panel(right);
                }
                UiEvent::FontSizeChanged(size) => {
                    if size.is_finite() {
                        let size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);

                        if size.to_bits() != model.options.font_size.to_bits() {
                            model.options.font_size = size;
                            let command: Command<Effect, Event> =
                                Command::notify_shell(SaveOptionsOperation {
                                    options: model.options,
                                })
                                .into();
                            commands.push(command);
                        }
                    }
                }

                UiEvent::MainSelect(pane) => {
                    let main = &mut model.main_view;

                    if pane == MainPane::Closed {
                        main.selected = MainPane::Closed;
                        main.split = false;
                    } else if main.split {
                        // In split mode each tab is visible; tapping one closes
                        // that pane and leaves the other as a single view.
                        main.selected = match pane {
                            MainPane::Video => MainPane::Map,
                            _ => MainPane::Video,
                        };
                        main.split = false;
                    } else if main.selected == pane {
                        main.selected = MainPane::Closed;
                    } else if main.selected == MainPane::Closed {
                        main.selected = pane;
                    } else {
                        main.selected = pane;
                        main.split = true;
                    }
                }
                UiEvent::VideoSelectChannel(channel) => {
                    model.video_editing = channel;
                }
                UiEvent::VideoSourceChanged { channel, url } => {
                    let source = &mut model.video.sources[channel.index()];
                    source.url.clear();
                    source.url.push_str(url.trim());
                }
                UiEvent::VideoCodecToggle(channel) => {
                    let index = channel.index();
                    let source = &mut model.video.sources[index];
                    source.codec = source.codec.toggled();
                    let udp = source
                        .url
                        .split_once("://")
                        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("udp"));

                    if model.video.running[index] && udp {
                        model.video.frames[index] = None;
                        model.video.errors[index] = None;
                        let source = model.video.sources[index].clone();
                        let command: Command<Effect, Event> =
                            Command::notify_shell(VideoOperation { channel, source }).into();
                        commands.push(command);
                    }
                }
                UiEvent::VideoStart(channel) => {
                    let index = channel.index();
                    model.video.running[index] = true;
                    model.video.frames[index] = None;
                    model.video.errors[index] = None;
                    let source = model.video.sources[index].clone();
                    let command: Command<Effect, Event> =
                        Command::notify_shell(VideoOperation { channel, source }).into();
                    commands.push(command);
                }
                UiEvent::VideoStop(channel) => {
                    let index = channel.index();
                    model.video.running[index] = false;
                    model.video.frames[index] = None;
                    model.video.errors[index] = None;
                    let command: Command<Effect, Event> =
                        Command::notify_shell(VideoStopOperation { channel }).into();
                    commands.push(command);
                }
            },
            Event::Link(link) => match link {
                LinkEvent::Connecting { url } => {
                    model.connection.phase = LinkPhase::Connecting;
                    model.connection.url = Some(url.clone());
                    model.connection.system_id = None;
                    model.connection.component_id = None;
                    model.connection.vehicle = None;
                    model.connection.params_requested = false;
                    model.connection.mode_menu_open = false;
                    model.batteries.clear();
                    model.map.mission.clear();
                    model.param_writes.clear();
                    model.command_ack = None;
                    model.connection.detail = format!("Connecting to {url}…");
                }
                LinkEvent::Connected {
                    url,
                    system_id,
                    component_id,
                } => {
                    model.connection.phase = LinkPhase::Connected;
                    model.connection.url = Some(url.clone());
                    model.connection.system_id = Some(system_id);
                    model.connection.component_id = Some(component_id);
                    model.connection.detail = format!("Connected to {url}");
                    model.connection.mode_menu_open = false;
                    model.stats = Stats::default();
                }
                LinkEvent::Disconnected => {
                    model.connection.phase = LinkPhase::Disconnected;
                    "Disconnected".clone_into(&mut model.connection.detail);
                    model.connection.system_id = None;
                    model.connection.component_id = None;
                    model.connection.vehicle = None;
                    model.connection.params_requested = false;
                    model.connection.mode_menu_open = false;
                    model.batteries.clear();
                    model.map.mission.clear();
                    model.param_writes.clear();
                    model.command_ack = None;
                    model.stats = Stats::default();
                }
                LinkEvent::Error(error) => {
                    model.connection.phase = LinkPhase::Error;
                    model.connection.detail = error;
                    model.connection.vehicle = None;
                    model.connection.params_requested = false;
                    model.connection.mode_menu_open = false;
                    model.batteries.clear();
                    model.map.mission.clear();
                    model.param_writes.clear();
                    model.command_ack = None;
                    model.stats = Stats::default();
                }
            },
            Event::CommandAck {
                kind,
                command,
                result,
            } => {
                if let Some(pending) = model.command_ack.as_mut()
                    && pending.kind == kind
                {
                    pending.result = result;
                } else {
                    model.command_ack = Some(CommandAckView {
                        kind,
                        command,
                        result,
                        request_id: 0,
                    });
                }
            }
            Event::CommandAckTimeout { kind, request_id } => {
                if let Some(pending) = model.command_ack.as_mut()
                    && pending.kind == kind
                    && pending.request_id == request_id
                    && pending.result == CommandAckResult::Pending
                {
                    pending.result = CommandAckResult::TimedOut;
                }
            }
            Event::Gps(sample) => {
                if gps_has_fix(&sample) {
                    if model.map.current.is_none() {
                        set_current(model, sample.point, None, &mut tiles_changed);
                    }
                    model.map.push_gps(sample.source, sample.point);
                }
            }
            Event::Position(sample) => {
                if sample.point.is_valid() {
                    model.map.push_vehicle(sample.point);
                    set_current(model, sample.point, sample.heading_deg, &mut tiles_changed);
                }
            }
            Event::Home(point) => {
                if point.is_valid() && (point.lat != 0.0 || point.lon != 0.0) {
                    model.map.home = Some(point);
                }
            }
            Event::Message(sample) => {
                if !model.inspector.paused {
                    let entry = model
                        .inspector
                        .messages
                        .entry(sample.name.clone())
                        .or_insert_with(|| MessageInfo {
                            id: sample.id,
                            name: sample.name.clone(),
                            system_id: sample.system_id,
                            component_id: sample.component_id,
                            count: 0,
                            fields: Arc::from(Vec::new()),
                        });

                    entry.id = sample.id;
                    entry.system_id = sample.system_id;
                    entry.component_id = sample.component_id;
                    entry.fields = sample.fields;
                    entry.count = entry.count.saturating_add(1);
                }
            }
            Event::StatusText(mut status) => {
                // Suppress MAVLink retransmissions for a short window. Compare
                // against several recent entries so an interleaved message
                // does not defeat the check, and use a monotonic instant rather
                // than the second-resolution display timestamp.
                let duplicate = model.statustexts.iter().take(8).any(|last| {
                    last.text == status.text
                        && last.severity == status.severity
                        && status
                            .received_at
                            .saturating_duration_since(last.received_at)
                            < Duration::from_secs(1)
                });

                if !duplicate {
                    status.id = model.next_statustext_id;
                    model.next_statustext_id = model.next_statustext_id.wrapping_add(1);
                    model.statustexts.insert(0, status);
                    model.statustexts.truncate(MAX_STATUSTEXTS);
                }
            }
            Event::Param(param) => {
                if let Some(write) = model.param_writes.get_mut(&param.name)
                    && write.state != ParamWriteState::Confirmed
                    && param_values_match(param.value, write.requested_value)
                {
                    write.state = ParamWriteState::Confirmed;
                }

                if model.param_writes.get(&param.name).is_some_and(|write| {
                    write.state == ParamWriteState::Confirmed
                        && !param_values_match(param.value, write.requested_value)
                }) {
                    // The value changed again after confirmation; the old badge
                    // no longer describes what the vehicle reports.
                    model.param_writes.remove(&param.name);
                }

                let changed = model.params.get(&param.name).is_none_or(|existing| {
                    existing.value.to_bits() != param.value.to_bits()
                        || existing.index != param.index
                });
                model.params.insert(param.name.clone(), param);

                if changed {
                    model.refresh_param_groups();
                }
            }
            Event::ParamWriteTimeout { name, request_id } => {
                if let Some(write) = model.param_writes.get_mut(&name)
                    && write.request_id == request_id
                    && write.state == ParamWriteState::Pending
                {
                    write.state = ParamWriteState::Failed;
                }
            }
            Event::ParamWriteSettled { name, request_id } => {
                if model.param_writes.get(&name).is_some_and(|write| {
                    write.request_id == request_id && write.state != ParamWriteState::Pending
                }) {
                    model.param_writes.remove(&name);
                }
            }
            Event::MissionItem(item) => {
                model.map.upsert_mission_item(item);
            }
            Event::MissionCleared => {
                model.map.mission.clear();
            }
            Event::VideoFrame(frame) => {
                let index = frame.channel.index();
                let visible = model.main_view.split || model.main_view.selected == MainPane::Video;

                if !model.video.running[index] || !visible {
                    return Command::done();
                }

                model.video.errors[index] = None;
                model.video.frames[index] = Some(frame);
            }
            Event::VideoError { channel, error } => {
                let index = channel.index();

                if model.video.running[index] {
                    // Do not leave a frozen last frame next to an error message.
                    model.video.frames[index] = None;
                    model.video.errors[index] = Some(error);
                }
            }
            Event::VideoHistory { channel, entries } => {
                model.video.history[channel.index()] = entries;
            }
            Event::ForwardHistory(entries) => {
                model.proxy_history = entries;
                model.proxy_history.truncate(MAX_FORWARD_HISTORY);
                if model.proxy_history.is_empty() {
                    model.proxy_history_open = false;
                }
            }
            Event::OptionsLoaded(options) => {
                model.options = AppOptions {
                    font_size: if options.font_size.is_finite() {
                        options.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
                    } else {
                        AppOptions::default().font_size
                    },
                };
            }
            Event::Heartbeat(info) => {
                let target_changed = model.connection.system_id != Some(info.system_id)
                    || model.connection.component_id != Some(info.component_id);
                model.connection.system_id = Some(info.system_id);
                model.connection.component_id = Some(info.component_id);
                model.connection.vehicle = Some(info);

                if target_changed {
                    model.connection.params_requested = false;
                    model.map.mission.clear();
                    model.params.clear();
                    model.param_writes.clear();
                    model.refresh_param_groups();
                }

                if !model.connection.params_requested {
                    model.connection.params_requested = true;
                    let command: Command<Effect, Event> =
                        Command::notify_shell(RequestParamsOperation).into();
                    commands.push(command);
                }
            }
            Event::Battery { id, battery } => match battery {
                Some(battery) => {
                    model.batteries.insert(id, battery);
                }
                None => {
                    model.batteries.remove(&id);
                }
            },
            Event::Stats(stats) => {
                model.stats = stats;
            }
            Event::TilesLoaded(tiles) => {
                for tile in tiles {
                    model.insert_tile(tile);
                }
            }
            Event::TilesFailed(keys) => {
                for key in keys {
                    model.last_tile_request.remove(&key);
                }
            }
            Event::ScanFinished(result) => {
                model.scan_results.clone_from(&result.ports);
                let busy = matches!(
                    model.connection.phase,
                    LinkPhase::Connected | LinkPhase::Connecting | LinkPhase::Disconnecting
                );

                if busy {
                    model.connection.detail =
                        format!("Scan found {} MAVLink port(s)", result.ports.len());
                } else if let Some(port) = result.ports.first() {
                    model.connection.input.clone_from(&port.url);
                    model.connection.phase = LinkPhase::Connecting;
                    model.connection.detail = format!(
                        "Found MAVLink on UDP {}{}",
                        port.port,
                        port.system_id
                            .map_or_else(String::new, |id| format!(" (system {id})"))
                    );
                    let command: Command<Effect, Event> = Command::notify_shell(ConnectOperation {
                        url: port.url.clone(),
                    })
                    .into();
                    commands.push(command);
                } else {
                    model.connection.phase = LinkPhase::Disconnected;
                    "No MAVLink stream found — enter an address manually"
                        .clone_into(&mut model.connection.detail);
                }
            }
        }

        commands.push(render());

        if tiles_changed {
            commands.push(tile_command(model));
        }

        Command::all(commands)
    }

    fn view(&self, model: &Model) -> Self::ViewModel {
        let mut map = build_map_view(&model.map);
        for tile in &mut map.tiles {
            tile.data_url = model.tiles.get(&tile.key).cloned();
        }

        let filter = model.inspector.filter.to_lowercase();
        let messages = model
            .inspector
            .messages
            .values()
            .filter(|message| {
                filter.is_empty()
                    || message.name.to_lowercase().contains(&filter)
                    || message.id.to_string().contains(&filter)
            })
            .cloned()
            .collect::<Vec<_>>();

        let selected = model
            .inspector
            .selected
            .as_ref()
            .and_then(|name| model.inspector.messages.get(name))
            .cloned();

        ViewModel {
            connection: model.connection.clone(),
            proxy_input: model.proxy_input.clone(),
            proxy_targets: model.proxy_targets.clone(),
            proxy_history: model.proxy_history.clone(),
            proxy_history_open: model.proxy_history_open,
            options: model.options,
            command_ack: model.command_ack.clone(),
            map,
            inspector: InspectorView {
                messages,
                filter: model.inspector.filter.clone(),
                paused: model.inspector.paused,
                selected,
            },
            statustexts: model.statustexts.clone(),
            batteries: model.batteries.values().cloned().collect(),
            video: VideoPanelView {
                cameras: std::array::from_fn(|index| {
                    video_pane_view(model, VideoChannel::from_index(index))
                }),
                editing: model.video_editing,
            },
            main_view: model.main_view.clone(),
            param_groups: Arc::clone(&model.param_groups),
            param_count: model.param_count,
            param_filter: model.param_filter.clone(),
            param_writes: model
                .param_writes
                .iter()
                .map(|(name, write)| (name.clone(), ParamWriteView { state: write.state }))
                .collect(),
            right: model.right.clone(),
            stats: model.stats,
            scan_results: model.scan_results.clone(),
            generation: 0,
        }
    }
}

fn normalize_right_panel(right: &mut RightPanelModel) {
    if right.top == RightView::Closed && right.bottom != RightView::Closed {
        right.top = right.bottom;
        right.bottom = RightView::Closed;
    }

    if right.bottom == RightView::Closed
        || right.top == RightView::Closed
        || right.top == right.bottom
    {
        right.bottom = RightView::Closed;
        right.split = false;
    }
}

fn video_pane_view(model: &Model, channel: VideoChannel) -> VideoPaneView {
    let index = channel.index();
    let frame = model.video.frames[index].as_ref();
    let source = &model.video.sources[index];

    VideoPaneView {
        channel,
        frame: frame.map(|frame| Arc::clone(&frame.data_url)),
        width: frame.map(|frame| frame.width),
        height: frame.map(|frame| frame.height),
        error: model.video.errors[index].clone(),
        source_url: source.url.clone(),
        codec: source.codec,
        running: model.video.running[index],
        history: model.video.history[index].clone(),
    }
}

fn scan_command() -> Command<Effect, Event> {
    let command: Command<Effect, Event> = Command::notify_shell(ScanPortsOperation).into();
    command
}

fn forwarding_command(model: &Model) -> Command<Effect, Event> {
    let command: Command<Effect, Event> = Command::notify_shell(SetForwardingOperation {
        targets: model.proxy_targets.clone(),
    })
    .into();
    command
}

fn record_forward_history_command(target: &str) -> Command<Effect, Event> {
    let command: Command<Effect, Event> = Command::notify_shell(RecordForwardHistoryOperation {
        target: target.to_owned(),
    })
    .into();
    command
}

fn push_proxy_history(model: &mut Model, target: &str) {
    model.proxy_history.retain(|entry| entry != target);
    model.proxy_history.insert(0, target.to_owned());
    model.proxy_history.truncate(MAX_FORWARD_HISTORY);
}

fn add_proxy_target(model: &mut Model, commands: &mut Vec<Command<Effect, Event>>, target: &str) {
    let target = target.trim();
    if target.is_empty()
        || target
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return;
    }

    if !model.proxy_targets.iter().any(|item| item == target) {
        model.proxy_targets.push(target.to_owned());
        commands.push(forwarding_command(model));
    }

    model.proxy_input.clear();
    model.proxy_history_open = false;
    push_proxy_history(model, target);
    commands.push(record_forward_history_command(target));
}

fn tile_command(model: &mut Model) -> Command<Effect, Event> {
    let requests = missing_tile_requests(&model.map);
    let visible_keys = requests
        .iter()
        .map(|request| request.key)
        .collect::<BTreeSet<_>>();

    // A cached tile can be evicted while the viewport is unchanged; forget
    // those keys so they are requested again.
    let tiles = &model.tiles;
    model
        .last_tile_request
        .retain(|key| tiles.contains_key(key));

    if visible_keys == model.last_tile_request {
        return Command::done();
    }

    model.last_tile_request = visible_keys;

    let missing = requests
        .into_iter()
        .filter(|request| !model.tiles.contains_key(&request.key))
        .collect::<Vec<_>>();

    if missing.is_empty() {
        return Command::done();
    }

    Command::notify_shell(FetchTilesOperation { tiles: missing }).into()
}

fn gps_has_fix(sample: &GpsSample) -> bool {
    sample.fix_type >= 2
        && sample.point.is_valid()
        && (sample.point.lat != 0.0 || sample.point.lon != 0.0)
}

fn param_values_match(actual: f32, requested: f32) -> bool {
    let scale = actual.abs().max(requested.abs()).max(1.0);
    (actual - requested).abs() <= 1e-6 * scale
}

fn set_current(
    model: &mut Model,
    point: GeoPoint,
    heading_deg: Option<f64>,
    tiles_changed: &mut bool,
) {
    if heading_deg.is_some() {
        model.map.heading_deg = heading_deg;
    }

    let first_fix = !model.map.has_position;
    model.map.has_position = true;
    model.map.current = Some(point);

    if first_fix && !model.map.view_adjusted_by_user {
        model.map.zoom = FIRST_FIX_ZOOM;
        model.map.center_lat = point.lat;
        model.map.center_lon = point.lon;
        model.map.follow = true;
        *tiles_changed = true;
    } else if model.map.follow {
        model.map.center_lat = point.lat;
        model.map.center_lon = point.lon;
        *tiles_changed = true;
    }
}

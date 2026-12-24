use std::sync::Arc;

use carteuv_common_shell::Shell;
use carteuv_core::{
    CommandAckResult, CommandAckState, DEFAULT_FONT_SIZE, Event, LinkPhase, MAX_FONT_SIZE,
    MIN_FONT_SIZE, MainPane, UiEvent, ViewModel, flight_modes_for,
};
use dioxus::{html::input_data::MouseButton, prelude::*};

use crate::style::APP_CSS;
use carteuv_ui_common::{bitrate, bytes, message_rate, phase_class};
use carteuv_ui_icons as icons;
use carteuv_ui_map::MapPanel;
use carteuv_ui_panels::RightPanel;
use carteuv_ui_video::VideoPanel;

const APP_ICON: &str = include_str!("../assets/icon.svg");

#[component]
pub fn Carteuv() -> Element {
    let shell = use_context_provider(Shell::new);
    let view = use_signal(|| shell.current_view());

    use_hook(|| {
        let mut receiver = shell.subscribe();
        let mut view = view;
        // A publish may have landed between `current_view()` and `subscribe()`,
        // and `subscribe()` marks that value as already seen.
        view.set(receiver.borrow_and_update().clone());

        spawn(async move {
            while receiver.changed().await.is_ok() {
                view.set(receiver.borrow_and_update().clone());
            }

            warn!("carteuv shell view channel closed; UI updates have stopped");
        });
    });

    let vm = view();
    let right_panel_width = use_signal(|| 470.0_f64);
    let right_split_ratio = use_signal(|| 0.5_f64);
    let window_size = carteuv_ui_map::use_window_size();
    let (window_width, window_height) = window_size();
    let workspace_height = (window_height - carteuv_ui_map::TOP_BAR_HEIGHT).max(1.0);
    let max_right_width = (window_width - carteuv_ui_map::LEFT_BAR_WIDTH - 240.0).max(280.0);
    let right_width = right_panel_width().clamp(280.0, max_right_width.max(280.0));
    let font_scale = vm.options.font_size / DEFAULT_FONT_SIZE;
    let app_style = format!(
        "--font-7: {:.2}px; --font-8: {:.2}px; --font-9: {:.2}px; --font-10: {:.2}px; --font-11: {:.2}px; --font-12: {:.2}px; --font-13: {:.2}px; --font-28: {:.2}px;",
        7.0 * font_scale,
        8.0 * font_scale,
        9.0 * font_scale,
        10.0 * font_scale,
        11.0 * font_scale,
        12.0 * font_scale,
        13.0 * font_scale,
        28.0 * font_scale,
    );

    rsx! {
        style { {APP_CSS} }
        div { class: "app", style: "{app_style}",
            TopBar { vm: vm.clone() }
            div { class: "workspace",
                LeftBar { vm: vm.clone() }
                div { class: if vm.main_view.split { "main-area split" } else { "main-area" },
                    if !vm.main_view.split && vm.main_view.selected == MainPane::Closed {
                        Branding {}
                    } else if vm.main_view.split {
                        MapPanel { vm: vm.clone(), right_panel_width: right_width }
                        VideoPanel { vm: vm.clone() }
                    } else if vm.main_view.selected == MainPane::Video {
                        VideoPanel { vm: vm.clone() }
                    } else {
                        MapPanel { vm: vm.clone(), right_panel_width: right_width }
                    }
                }
                RightPanel {
                    vm: vm.clone(),
                    right_width: right_panel_width,
                    right_split: right_split_ratio,
                    workspace_height,
                    max_width: max_right_width,
                }
            }
        }
    }
}

#[component]
fn TopBar(vm: Arc<ViewModel>) -> Element {
    let shell = use_context::<Shell>();
    let phase = vm.connection.phase;
    let link_active = matches!(
        phase,
        LinkPhase::Connected | LinkPhase::Connecting | LinkPhase::Disconnecting
    );
    let connect_label = if link_active { "Disconnect" } else { "Connect" };
    let connect_disabled = matches!(phase, LinkPhase::Disconnecting);
    let scan_disabled = matches!(
        phase,
        LinkPhase::Connected
            | LinkPhase::Connecting
            | LinkPhase::Disconnecting
            | LinkPhase::Scanning
    );
    let dot_class = format!("dot {}", phase_class(phase));
    let rate = message_rate(vm.stats);
    let bitrate = bitrate(vm.stats);
    let tiles_ready = vm
        .map
        .tiles
        .iter()
        .filter(|tile| tile.data_url.is_some())
        .count();
    let tiles_total = vm.map.tiles.len();
    let armed = vm.connection.vehicle.as_ref().map(|vehicle| vehicle.armed);
    let vehicle = vm
        .connection
        .vehicle
        .as_ref()
        .map_or_else(String::new, |vehicle| {
            format!(
                "{} / {}{}",
                vehicle.vehicle_type,
                vehicle.autopilot,
                if vehicle.armed { " / ARMED" } else { "" }
            )
        });
    let detail = vm.connection.detail.clone();
    let connection = vm.connection.input.clone();
    let proxy_input = vm.proxy_input.clone();
    let proxy_history = vm.proxy_history.clone();
    let proxy_history_open = vm.proxy_history_open;
    let font_size = vm.options.font_size;
    let command_ack = vm.command_ack.clone();
    let command_ack_view = command_ack.map(|ack| {
        let (class, suffix) = match ack.state {
            CommandAckState::Pending => ("command-ack pending", "…"),
            CommandAckState::TimedOut => ("command-ack error", " timed out"),
            CommandAckState::Result(CommandAckResult::Accepted) => ("command-ack ok", " accepted"),
            CommandAckState::Result(CommandAckResult::TemporarilyRejected) => {
                ("command-ack error", " temporarily rejected")
            }
            CommandAckState::Result(CommandAckResult::Denied) => ("command-ack error", " denied"),
            CommandAckState::Result(CommandAckResult::Unsupported) => {
                ("command-ack error", " unsupported")
            }
            CommandAckState::Result(CommandAckResult::Failed) => ("command-ack error", " failed"),
            CommandAckState::Result(CommandAckResult::InProgress) => {
                ("command-ack pending", " in progress")
            }
            CommandAckState::Result(CommandAckResult::Cancelled) => {
                ("command-ack error", " cancelled")
            }
            CommandAckState::Result(CommandAckResult::NotInControl) => {
                ("command-ack error", " not in control")
            }
        };
        (class, format!("{}{}", ack.command, suffix))
    });
    let mut options_open = use_signal(|| false);

    rsx! {
        header { class: "topbar",
            div { class: "topbar-row",
                div { class: "brand",
                    // Static, compile-time SVG from the repository; keep it
                    // script-free because it is injected as raw HTML.
                    div { class: "brand-icon", dangerous_inner_html: APP_ICON }
                    div { class: "brand-text",
                        span { class: "brand-title", "CARTEUV" }
                        span { class: "brand-sub", "MAVLINK GCS" }
                    }
                }

                input {
                    class: "input connection",
                    r#type: "text",
                    value: "{connection}",
                    spellcheck: "false",
                    oninput: {
                        let shell = shell.clone();
                        move |event| {
                            shell.dispatch(Event::Ui(UiEvent::ConnectionInputChanged(event.value())));
                        }
                    }
                }

                button {
                    class: if link_active { "button danger" } else { "button primary" },
                    disabled: connect_disabled,
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ConnectToggle))
                    },
                    "{connect_label}"
                }

                button {
                    class: "button",
                    disabled: scan_disabled,
                    title: "Scan UDP ports for a MAVLink stream and connect automatically",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ScanClicked))
                    },
                    "Scan"
                }

                div { class: "status", title: "{detail}",
                    span { class: "{dot_class}" }
                    span { "{phase.label()}" }
                    if let Some(url) = &vm.connection.url {
                        span { class: "count", " {url}" }
                    }
                }

                if let Some((ack_class, ack_text)) = &command_ack_view {
                    span { class: "{ack_class}", title: "{ack_text}", "{ack_text}" }
                }

                if phase == LinkPhase::Connected
                    && let Some(armed) = armed
                {
                    button {
                        class: if armed { "button danger" } else { "button primary" },
                        title: "Send MAV_CMD_COMPONENT_ARM_DISARM",
                        onclick: {
                            let shell = shell.clone();
                            move |_| shell.dispatch(Event::Ui(UiEvent::SetArmed { arm: !armed }))
                        },
                        if armed { "DISARM" } else { "ARM" }
                    }
                }

                for battery in vm.batteries.iter() {
                    div {
                        class: if battery.remaining_pct.is_some_and(|percent| percent <= 20) { "battery low" } else { "battery" },
                        key: "{battery.id}",
                        title: "Battery {battery.id} · {battery.cell_count} cells",
                        span { class: "battery-id", "B{battery.id}" }
                        span { class: "battery-voltage", {format!("{:.1}V", battery.voltage_v)} }
                        if let Some(percent) = battery.remaining_pct {
                            span { class: "battery-pct", "{percent}%" }
                        }
                    }
                }

                if phase == LinkPhase::Connected
                    && let Some(vehicle) = &vm.connection.vehicle
                    && !flight_modes_for(&vehicle.autopilot, &vehicle.vehicle_type).is_empty()
                {
                    div { class: "mode-wrap",
                        button {
                            class: if vm.connection.mode_menu_open { "button primary mode-button" } else { "button mode-button" },
                            title: "Change flight mode",
                            onclick: {
                                let shell = shell.clone();
                                move |_| shell.dispatch(Event::Ui(UiEvent::ToggleModeMenu))
                            },
                            span { "{vehicle.mode_name}" }
                            span { class: "mode-caret", "▾" }
                        }
                        if vm.connection.mode_menu_open {
                            div {
                                class: "mode-backdrop",
                                onclick: {
                                    let shell = shell.clone();
                                    move |_| shell.dispatch(Event::Ui(UiEvent::ToggleModeMenu))
                                },
                            }
                            div { class: "mode-menu",
                                for mode in flight_modes_for(&vehicle.autopilot, &vehicle.vehicle_type) {
                                    button {
                                        key: "{mode.id}",
                                        class: if mode.id == vehicle.custom_mode { "mode-item active" } else { "mode-item" },
                                        onclick: {
                                            let shell = shell.clone();
                                            let mode_id = mode.id;
                                            move |_| shell.dispatch(Event::Ui(UiEvent::SetMode { mode: mode_id }))
                                        },
                                        "{mode.name}"
                                    }
                                }
                            }
                        }
                    }
                }

                if !vehicle.is_empty() {
                    span { class: "count", "{vehicle}" }
                }

                div { class: "spacer" }

                div { class: "metrics",
                    span { "rate " span { class: "metric-value", "{rate}" } }
                    span { "link " span { class: "metric-value", "{bitrate}" } }
                    span { "tiles " span { class: "metric-value", "{tiles_ready}/{tiles_total}" } }
                }
            }

            div { class: "topbar-row secondary",
                span { class: "count", "FORWARD" }
                input {
                    class: "input proxy",
                    r#type: "text",
                    value: "{proxy_input}",
                    placeholder: "udpout:127.0.0.1:14551",
                    spellcheck: "false",
                    oninput: {
                        let shell = shell.clone();
                        move |event| {
                            shell.dispatch(Event::Ui(UiEvent::ProxyInputChanged(event.value())));
                        }
                    }
                }
                button {
                    class: "button compact",
                    disabled: proxy_input.trim().is_empty(),
                    title: "Fan out every received MAVLink message to this endpoint",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ProxyAdd))
                    },
                    "Add"
                }
                div { class: "mode-wrap history-wrap",
                    button {
                        class: "button compact",
                        disabled: proxy_history.is_empty(),
                        title: "Recent forwarding targets",
                        onclick: {
                            let shell = shell.clone();
                            move |_| shell.dispatch(Event::Ui(UiEvent::ProxyHistoryToggle))
                        },
                        "Recent"
                    }
                    if proxy_history_open {
                        div {
                            class: "mode-backdrop",
                            onclick: {
                                let shell = shell.clone();
                                move |_| shell.dispatch(Event::Ui(UiEvent::ProxyHistoryToggle))
                            },
                        }
                        div { class: "mode-menu history-menu",
                            for entry in proxy_history.iter() {
                                button {
                                    key: "{entry}",
                                    class: "mode-item",
                                    title: "{entry}",
                                    onclick: {
                                        let shell = shell.clone();
                                        let entry = entry.clone();
                                        move |_| shell.dispatch(Event::Ui(UiEvent::ProxyHistorySelect(entry.clone())))
                                    },
                                    "{entry}"
                                }
                            }
                        }
                    }
                }
                for target in vm.proxy_targets.iter() {
                    div { class: "chip", key: "{target}",
                        span { "{target}" }
                        button {
                            title: "Remove forward target",
                            onclick: {
                                let shell = shell.clone();
                                let target = target.clone();
                                move |_| shell.dispatch(Event::Ui(UiEvent::ProxyRemove(target.clone())))
                            },
                            "x"
                        }
                    }
                }
                div { class: "spacer" }
                span { class: "count",
                    "rx {vm.stats.total_messages} msgs / {bytes(vm.stats.total_bytes)}"
                }
                div { class: "mode-wrap options-wrap",
                    button {
                        class: "button compact",
                        title: "Application options",
                        onclick: move |_| options_open.set(!options_open()),
                        "Options"
                    }
                    if options_open() {
                        div {
                            class: "mode-backdrop",
                            onclick: move |_| options_open.set(false),
                        }
                        div { class: "mode-menu options-panel",
                            div { class: "options-row",
                                span { "Font size" }
                                span { class: "count", "{font_size:.0}px" }
                            }
                            FontSizeSlider { font_size }
                        }
                    }
                }
            }
        }
    }
}

#[component]
#[allow(clippy::cast_possible_truncation)]
fn FontSizeSlider(font_size: f32) -> Element {
    const SLIDER_WIDTH: f64 = 200.0;

    let shell = use_context::<Shell>();
    let dragging = use_signal(|| false);
    let drag_left = use_signal(|| 0.0_f64);
    let last_sent = use_signal(|| font_size);
    let fraction = f64::from((font_size - MIN_FONT_SIZE) / (MAX_FONT_SIZE - MIN_FONT_SIZE));
    let fraction = fraction.clamp(0.0, 1.0);
    let fill_style = format!("width:{:.1}%;", fraction * 100.0);
    let thumb_style = format!("left:{:.1}%;", fraction * 100.0);

    use_effect(use_reactive((&font_size,), move |(size,)| {
        let mut last_sent = last_sent;

        if last_sent.peek().to_bits() != size.to_bits() {
            last_sent.set(size);
        }
    }));

    let dispatch_size = {
        let shell = shell.clone();
        let mut last_sent = last_sent;
        move |next: f32| {
            let next = next.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);

            if next.to_bits() != last_sent().to_bits() {
                last_sent.set(next);
                shell.dispatch(Event::Ui(UiEvent::FontSizeChanged(next)));
            }
        }
    };
    let set_from_x = {
        let mut dispatch_size = dispatch_size.clone();
        move |x: f64| {
            let fraction = (x / SLIDER_WIDTH).clamp(0.0, 1.0);
            let next = (f64::from(MIN_FONT_SIZE)
                + fraction * f64::from(MAX_FONT_SIZE - MIN_FONT_SIZE))
            .round() as f32;
            dispatch_size(next);
        }
    };
    let mut dispatch_minus = dispatch_size.clone();
    let mut dispatch_plus = dispatch_size.clone();
    let mut dispatch_keys = dispatch_size;
    let mut set_from_x_click = set_from_x.clone();
    let mut set_from_x_drag = set_from_x;

    rsx! {
        div { class: "font-slider-controls",
            button {
                class: "button compact",
                title: "Decrease font size",
                aria_label: "Decrease font size",
                disabled: font_size <= MIN_FONT_SIZE,
                onclick: move |_| dispatch_minus(font_size - 1.0),
                "−"
            }
            div {
                class: "font-slider",
                role: "slider",
                tabindex: "0",
                aria_label: "Application font size",
                aria_valuemin: "{MIN_FONT_SIZE}",
                aria_valuemax: "{MAX_FONT_SIZE}",
                aria_valuenow: "{font_size}",
                onkeydown: move |event| match event.key() {
                    Key::Named(NamedKey::ArrowLeft) => dispatch_keys(font_size - 1.0),
                    Key::Named(NamedKey::ArrowRight) => dispatch_keys(font_size + 1.0),
                    Key::Named(NamedKey::Home) => dispatch_keys(MIN_FONT_SIZE),
                    Key::Named(NamedKey::End) => dispatch_keys(MAX_FONT_SIZE),
                    _ => {}
                },
                onmousedown: {
                    let mut dragging = dragging;
                    let mut drag_left = drag_left;
                    move |event| {
                        if event.data().trigger_button() != Some(MouseButton::Primary) {
                            return;
                        }
                        let point = event.data().client_coordinates();
                        let local = event.data().element_coordinates().x;
                        drag_left.set(point.x - local);
                        dragging.set(true);
                        set_from_x_click(local);
                    }
                },
                div { class: "font-slider-track" }
                div { class: "font-slider-fill", style: "{fill_style}" }
                div { class: "font-slider-thumb", style: "{thumb_style}" }
            }
            button {
                class: "button compact",
                title: "Increase font size",
                aria_label: "Increase font size",
                disabled: font_size >= MAX_FONT_SIZE,
                onclick: move |_| dispatch_plus(font_size + 1.0),
                "+"
            }
            if dragging() {
                div {
                    class: "drag-overlay resize-col",
                    onmousemove: move |event| {
                        if event.data().held_buttons().contains(MouseButton::Primary) {
                            set_from_x_drag(event.data().client_coordinates().x - drag_left());
                        }
                    },
                    onmouseup: {
                        let mut dragging = dragging;
                        move |_| dragging.set(false)
                    },
                    onmouseleave: {
                        let mut dragging = dragging;
                        move |_| dragging.set(false)
                    },
                }
            }
        }
    }
}

#[component]
fn Branding() -> Element {
    let version = env!("CARGO_PKG_VERSION");

    rsx! {
        div { class: "branding",
            div { class: "branding-icon", dangerous_inner_html: APP_ICON }
            div { class: "branding-title", "CARTEUV" }
            div { class: "branding-sub", "MAVLINK GCS" }
            div { class: "branding-version", "v{version}" }
        }
    }
}

#[component]
fn LeftBar(vm: Arc<ViewModel>) -> Element {
    let shell = use_context::<Shell>();
    let video_active = vm.main_view.split || vm.main_view.selected == MainPane::Video;
    let map_active = vm.main_view.split || vm.main_view.selected == MainPane::Map;

    rsx! {
        aside { class: "bar left",
            div { class: "bar-group",
                button {
                    class: if map_active { "bar-btn active" } else { "bar-btn" },
                    title: "Tap to open, split or close the map view",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MainSelect(MainPane::Map)))
                    },
                    span { class: "bar-icon", dangerous_inner_html: icons::MAP }
                    span { "MAP" }
                }
                button {
                    class: if video_active { "bar-btn active" } else { "bar-btn" },
                    title: "Tap to open, split or close the video view",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MainSelect(MainPane::Video)))
                    },
                    span { class: "bar-icon", dangerous_inner_html: icons::VIDEO }
                    span { "VID" }
                }
            }
        }
    }
}

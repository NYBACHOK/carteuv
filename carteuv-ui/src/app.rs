use std::sync::Arc;

use carteuv_common_shell::Shell;
use carteuv_core::{Event, LinkPhase, MainPane, UiEvent, ViewModel, flight_modes_for};
use dioxus::prelude::*;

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

    rsx! {
        style { {APP_CSS} }
        div { class: "app",
            TopBar { vm: vm.clone() }
            div { class: "workspace",
                LeftBar { vm: vm.clone() }
                div { class: if vm.main_view.split { "main-area split" } else { "main-area" },
                    if !vm.main_view.split && vm.main_view.selected == MainPane::Closed {
                        Branding {}
                    } else if vm.main_view.split {
                        MapPanel { vm: vm.clone() }
                        VideoPanel { vm: vm.clone() }
                    } else if vm.main_view.selected == MainPane::Video {
                        VideoPanel { vm: vm.clone() }
                    } else {
                        MapPanel { vm: vm.clone() }
                    }
                }
                RightPanel { vm: vm.clone() }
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

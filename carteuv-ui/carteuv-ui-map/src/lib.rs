use std::{cell::RefCell, fmt::Write as _, rc::Rc, sync::Arc};

#[cfg(all(feature = "native", feature = "webview"))]
compile_error!("enable only one of `carteuv-ui-map/native` or `carteuv-ui-map/webview`");

mod viewport;

use carteuv_common_shell::Shell;
use carteuv_core::{Event, MapSource, RightView, UiEvent, ViewModel};
use dioxus::{html::input_data::MouseButton, prelude::*};

use carteuv_ui_common::trail_points;

pub use viewport::{LEFT_BAR_WIDTH, TOP_BAR_HEIGHT, use_window_size};

const MAX_MISSION_MARKERS: usize = 250;
const MAX_MISSION_LABELS: usize = 60;

#[component]
pub fn MapPanel(vm: Arc<ViewModel>, right_panel_width: f64) -> Element {
    let shell = use_context::<Shell>();
    let map = &vm.map;
    let drag_last = use_hook(|| Rc::new(RefCell::new(None::<(f64, f64)>)));
    let window_size = viewport::use_window_size();
    let (window_width, window_height) = window_size();
    let split = vm.main_view.split;
    let right_open = vm.right.top != RightView::Closed || vm.right.bottom != RightView::Closed;
    let effective_right_width = if right_open {
        right_panel_width
    } else {
        viewport::RIGHT_PANEL_CLOSED_WIDTH
    };

    // Window or map/video split changes resize the logical map viewport.
    use_effect(use_reactive((&window_width, &window_height, &split), {
        let shell = shell.clone();
        move |(window_width, window_height, split)| {
            let (width, height) =
                viewport::map_dimensions(window_width, window_height, split, effective_right_width);
            shell.dispatch(Event::Ui(UiEvent::MapResize { width, height }));
        }
    }));

    // Growing the right panel clips the fixed map instead of re-laying tiles.
    // When the map area grows again, expand the logical viewport to fill it.
    use_effect(use_reactive(
        (
            &effective_right_width,
            &window_width,
            &window_height,
            &split,
            &map.width,
        ),
        {
            let shell = shell.clone();
            move |(right_width, window_width, window_height, split, map_width)| {
                let (width, height) =
                    viewport::map_dimensions(window_width, window_height, split, right_width);

                if width > map_width + 0.5 {
                    shell.dispatch(Event::Ui(UiEvent::MapResize { width, height }));
                }
            }
        },
    ));

    let view_box = format!("0 0 {:.1} {:.1}", map.width, map.height);
    let map_svg_style = format!("width:{:.1}px;height:{:.1}px;", map.width, map.height);

    let vehicle_points = if map.show_vehicle {
        trail_points(&map.vehicle_trail.points)
    } else {
        String::new()
    };
    let gps1_points = if map.show_gps1 {
        trail_points(&map.gps1_trail.points)
    } else {
        String::new()
    };
    let gps2_points = if map.show_gps2 {
        trail_points(&map.gps2_trail.points)
    } else {
        String::new()
    };
    let mission_points = if map.show_mission_line && map.mission.len() > 1 {
        let mut text = String::with_capacity(map.mission.len() * 16);
        for item in &map.mission {
            let _ = write!(text, "{:.1},{:.1} ", item.x, item.y);
        }
        text
    } else {
        String::new()
    };
    let mission_marker_step = map.mission.len().div_ceil(MAX_MISSION_MARKERS).max(1);
    let show_mission_labels = map.mission.len() <= MAX_MISSION_LABELS;
    let source_label = if map.source == MapSource::OpenStreetMap {
        "OSM"
    } else {
        "SAT"
    };
    let follow_class = if map.follow {
        "map-btn active"
    } else {
        "map-btn"
    };
    let vehicle_layer_class = if map.show_vehicle {
        "layer"
    } else {
        "layer off"
    };
    let gps1_layer_class = if map.show_gps1 { "layer" } else { "layer off" };
    let gps2_layer_class = if map.show_gps2 { "layer" } else { "layer off" };
    let mission_layer_class = if map.show_mission {
        "layer"
    } else {
        "layer off"
    };
    let mission_line_layer_class = if map.show_mission_line {
        "layer"
    } else {
        "layer off"
    };
    let current = map.current.map(|(x, y)| (x, y, map.heading_deg));
    let coords = format!(
        "{:.5}, {:.5}  z{}",
        map.center_lat, map.center_lon, map.zoom
    );

    rsx! {
        div { class: "map",
            div {
                class: "map-surface",
                style: "position:absolute;left:0;top:0;width:100%;height:100%;",
                onmousedown: {
                    let drag_last = Rc::clone(&drag_last);
                    move |event| {
                        if event.data().trigger_button() != Some(MouseButton::Primary) {
                            return;
                        }
                        let point = event.data().client_coordinates();
                        *drag_last.borrow_mut() = Some((point.x, point.y));
                    }
                },
                onmousemove: {
                    let shell = shell.clone();
                    let drag_last = Rc::clone(&drag_last);
                    move |event| {
                        let Some((last_x, last_y)) = *drag_last.borrow() else {
                            return;
                        };
                        if !event.data().held_buttons().contains(MouseButton::Primary) {
                            *drag_last.borrow_mut() = None;
                            return;
                        }
                        let point = event.data().client_coordinates();
                        *drag_last.borrow_mut() = Some((point.x, point.y));
                        shell.dispatch(Event::Ui(UiEvent::MapPan {
                            dx: point.x - last_x,
                            dy: point.y - last_y,
                        }));
                    }
                },
                onmouseup: {
                    let drag_last = Rc::clone(&drag_last);
                    move |event| {
                        if !event
                            .data()
                            .held_buttons()
                            .contains(MouseButton::Primary)
                        {
                            *drag_last.borrow_mut() = None;
                        }
                    }
                },
                onmouseleave: {
                    let drag_last = Rc::clone(&drag_last);
                    move |_| *drag_last.borrow_mut() = None
                },
                onwheel: {
                    let shell = shell.clone();
                    move |event| {
                        event.prevent_default();
                        let delta = event.data().delta().strip_units().y;
                        if delta > 0.0 {
                            shell.dispatch(Event::Ui(UiEvent::MapZoomIn));
                        } else if delta < 0.0 {
                            shell.dispatch(Event::Ui(UiEvent::MapZoomOut));
                        }
                    }
                },

                svg {
                    class: "map-svg",
                    style: "{map_svg_style}",
                    view_box: "{view_box}",
                    preserve_aspect_ratio: "none",
                    rect { x: "0", y: "0", width: "{map.width}", height: "{map.height}", fill: "#0f172a" }

                    for tile in map.tiles.iter() {
                        if let Some(data) = &tile.data_url {
                            image {
                                key: "{tile.key.source:?}-{tile.key.zoom}-{tile.key.x}-{tile.key.y}",
                                x: "{tile.x}",
                                y: "{tile.y}",
                                width: "256",
                                height: "256",
                                href: "{data}",
                                preserve_aspect_ratio: "none",
                            }
                        }
                    }

                    if map.show_vehicle && map.vehicle_trail.points.len() > 1 {
                        polyline {
                            points: "{vehicle_points}",
                            fill: "none",
                            stroke: "#38bdf8",
                            stroke_width: "2.2",
                            stroke_linejoin: "round",
                            stroke_linecap: "round",
                            opacity: "0.92",
                        }
                    }

                    if map.show_gps1 && map.gps1_trail.points.len() > 1 {
                        polyline {
                            points: "{gps1_points}",
                            fill: "none",
                            stroke: "#22c55e",
                            stroke_width: "1.8",
                            stroke_linejoin: "round",
                            stroke_linecap: "round",
                            opacity: "0.82",
                        }
                    }

                    if map.show_gps2 && map.gps2_trail.points.len() > 1 {
                        polyline {
                            points: "{gps2_points}",
                            fill: "none",
                            stroke: "#f59e0b",
                            stroke_width: "1.8",
                            stroke_linejoin: "round",
                            stroke_linecap: "round",
                            opacity: "0.82",
                        }
                    }

                    if map.show_mission_line && map.mission.len() > 1 {
                        polyline {
                            points: "{mission_points}",
                            fill: "none",
                            stroke: "#a78bfa",
                            stroke_width: "2",
                            stroke_dasharray: "6 4",
                            stroke_linejoin: "round",
                            stroke_linecap: "round",
                            opacity: "0.9",
                        }
                    }

                    if map.show_mission {
                        for item in map.mission.iter().step_by(mission_marker_step) {
                            g { key: "{item.seq}", transform: "translate({item.x} {item.y})",
                                circle {
                                    r: "6.5",
                                    fill: "#1e1b4b",
                                    stroke: "#a78bfa",
                                    stroke_width: "2",
                                }
                                if show_mission_labels {
                                    text {
                                        class: "mission-seq",
                                        x: "0",
                                        y: "3",
                                        text_anchor: "middle",
                                        "{item.seq}"
                                    }
                                }
                            }
                        }
                    }

                    if let Some((x, y)) = map.home {
                        circle {
                            cx: "{x}",
                            cy: "{y}",
                            r: "6",
                            fill: "none",
                            stroke: "#e2e8f0",
                            stroke_width: "2",
                        }
                        circle {
                            cx: "{x}",
                            cy: "{y}",
                            r: "2",
                            fill: "#e2e8f0",
                        }
                    }

                    if let Some((x, y, heading)) = current {
                        if let Some(heading) = heading {
                            g { transform: "rotate({heading} {x} {y})",
                                polygon {
                                    points: "{x},{y - 15.0} {x - 5.0},{y - 4.0} {x + 5.0},{y - 4.0}",
                                    fill: "#38bdf8",
                                }
                            }
                        }
                        circle {
                            cx: "{x}",
                            cy: "{y}",
                            r: "4.5",
                            fill: "#38bdf8",
                            stroke: "#0b1220",
                            stroke_width: "2",
                        }
                    }
                }
            }

            div { class: "map-status", "{coords}" }

            div { class: "map-controls",
                button {
                    class: "map-btn",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MapZoomIn))
                    },
                    "+"
                }
                button {
                    class: "map-btn",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MapZoomOut))
                    },
                    "−"
                }
                button {
                    class: "{follow_class}",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MapFollowToggle))
                    },
                    "Follow"
                }
                button {
                    class: "map-btn",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MapFit))
                    },
                    "Fit"
                }
                button {
                    class: "map-btn",
                    title: "Toggle OpenStreetMap / satellite imagery",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::MapSourceToggle))
                    },
                    "{source_label}"
                }
            }

            div { class: "map-layers",
                button {
                    class: "{vehicle_layer_class}",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ToggleVehicleTrail))
                    },
                    span { class: "layer-dot", style: "background:#38bdf8;" }
                    "Vehicle"
                }
                button {
                    class: "{gps1_layer_class}",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ToggleGps1Trail))
                    },
                    span { class: "layer-dot", style: "background:#22c55e;" }
                    "GPS1"
                }
                button {
                    class: "{gps2_layer_class}",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ToggleGps2Trail))
                    },
                    span { class: "layer-dot", style: "background:#f59e0b;" }
                    "GPS2"
                }
                button {
                    class: "{mission_layer_class}",
                    title: "Show mission waypoints",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ToggleMissionWaypoints))
                    },
                    span { class: "layer-dot", style: "background:#a78bfa; height:6px; border-radius:50%;" }
                    "Waypoints"
                }
                button {
                    class: "{mission_line_layer_class}",
                    title: "Show the line between mission waypoints",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ToggleMissionLine))
                    },
                    span { class: "layer-dot", style: "background:#a78bfa; height:2px;" }
                    "Mission path"
                }
                button {
                    class: "layer clear-trails",
                    title: "Clear the vehicle, GPS1 and GPS2 trails",
                    onclick: {
                        let shell = shell.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ClearTrails))
                    },
                    "Clear trails"
                }
            }

            if !map.has_position {
                div { class: "map-empty",
                    div { class: "map-empty-title", "No vehicle data" }
                    div { class: "map-empty-text",
                        "Connect a MAVLink stream to see position, home and trails."
                    }
                }
            }

            div { class: "attribution", "{map.attribution}" }
        }
    }
}

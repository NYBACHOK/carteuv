use std::sync::Arc;

use carteuv_common::Shell;
use carteuv_core::{Event, MapSource, UiEvent, ViewModel};
use dioxus::prelude::*;

use crate::{util::trail_points, viewport};

#[component]
pub fn MapPanel(vm: Arc<ViewModel>) -> Element {
    let shell = use_context::<Shell>();
    let map = &vm.map;
    let mut drag_last = use_signal(|| None::<(f64, f64)>);
    let map_size = viewport::use_map_size();

    use_effect({
        let shell = shell.clone();
        move || {
            let (width, height) = map_size();
            shell.dispatch(Event::Ui(UiEvent::MapResize { width, height }));
        }
    });

    let view_box = format!("0 0 {:.1} {:.1}", map.width, map.height);

    let vehicle_points = trail_points(&map.vehicle_trail.points);
    let gps1_points = trail_points(&map.gps1_trail.points);
    let gps2_points = trail_points(&map.gps2_trail.points);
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
    let current = map
        .current
        .map(|(x, y)| (x, y, map.heading_deg.unwrap_or(0.0)));
    let coords = format!(
        "{:.5}, {:.5}  z{}",
        map.center_lat, map.center_lon, map.zoom
    );

    rsx! {
        div { class: "map",
            div {
                class: "map-surface",
                style: "position:absolute;left:0;top:0;width:100%;height:100%;",
                onmousedown: move |event| {
                    let point = event.data().client_coordinates();
                    drag_last.set(Some((point.x, point.y)));
                },
                onmousemove: {
                    let shell = shell.clone();
                    move |event| {
                        let Some((last_x, last_y)) = drag_last() else {
                            return;
                        };
                        let point = event.data().client_coordinates();
                        drag_last.set(Some((point.x, point.y)));
                        shell.dispatch(Event::Ui(UiEvent::MapPan {
                            dx: point.x - last_x,
                            dy: point.y - last_y,
                        }));
                    }
                },
                onmouseup: move |_| drag_last.set(None),
                onmouseleave: move |_| drag_last.set(None),
                onwheel: {
                    let shell = shell.clone();
                    move |event| {
                        let delta = event.data().delta().strip_units().y;
                        if delta < 0.0 {
                            shell.dispatch(Event::Ui(UiEvent::MapZoomIn));
                        } else if delta > 0.0 {
                            shell.dispatch(Event::Ui(UiEvent::MapZoomOut));
                        }
                    }
                },

                svg {
                    class: "map-svg",
                    view_box: "{view_box}",
                    preserve_aspect_ratio: "none",
                    rect { x: "0", y: "0", width: "{map.width}", height: "{map.height}", fill: "#0f172a" }

                    for tile in map.tiles.iter() {
                        if let Some(data) = &tile.data_url {
                            image {
                                key: "{tile.key:?}-{tile.x:.0}-{tile.y:.0}",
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
                        g { transform: "rotate({heading} {x} {y})",
                            polygon {
                                points: "{x},{y - 15.0} {x - 5.0},{y - 4.0} {x + 5.0},{y - 4.0}",
                                fill: "#38bdf8",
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

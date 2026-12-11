use dioxus::prelude::*;

#[cfg(feature = "native")]
const LEFT_BAR_WIDTH: f64 = 46.0;
#[cfg(feature = "native")]
const RIGHT_PANEL_WIDTH: f64 = 470.0;
#[cfg(feature = "native")]
const TOP_BAR_HEIGHT: f64 = 88.0;

#[cfg(feature = "native")]
pub fn use_map_size() -> Signal<(f64, f64)> {
    use dioxus_native::winit::event::WindowEvent;

    let window = dioxus_native::use_window();
    let mut size = use_signal(|| map_size(&window));
    let event_window = window.clone();

    dioxus_native::use_window_event(move |event, _| {
        if matches!(
            event,
            WindowEvent::SurfaceResized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            size.set(map_size(&event_window));
        }
    });

    size
}

#[cfg(feature = "native")]
fn map_size(window: &std::sync::Arc<dyn dioxus_native::winit::window::Window>) -> (f64, f64) {
    let scale = window.scale_factor();
    let physical = window.surface_size();
    let width = f64::from(physical.width) / scale - LEFT_BAR_WIDTH - RIGHT_PANEL_WIDTH;
    let height = f64::from(physical.height) / scale - TOP_BAR_HEIGHT;

    (width.max(200.0), height.max(150.0))
}

#[cfg(all(feature = "webview", not(feature = "native")))]
pub fn use_map_size() -> Signal<(f64, f64)> {
    use_signal(|| (1280.0, 720.0))
}

use dioxus::prelude::*;

// Keep these in sync with `.bar`, `.right-panel` and `.topbar` in
// `assets/style.css`. The map view box is derived from the window size; a CSS
// layout change that alters these dimensions must update them here too.
const LEFT_BAR_WIDTH: f64 = 46.0;
const RIGHT_PANEL_WIDTH: f64 = 470.0;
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

    (width.max(1.0), height.max(1.0))
}

#[cfg(all(feature = "webview", not(feature = "native")))]
pub fn use_map_size() -> Signal<(f64, f64)> {
    use dioxus::desktop::{
        tao::event::{Event, WindowEvent},
        use_window, use_wry_event_handler,
    };

    let window = use_window();
    let mut size = use_signal(|| webview_map_size(&window));
    let event_window = window.clone();

    use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
            ..
        } = event
        {
            size.set(webview_map_size(&event_window));
        }
    });

    size
}

#[cfg(all(feature = "webview", not(feature = "native")))]
fn webview_map_size(window: &dioxus::desktop::DesktopContext) -> (f64, f64) {
    let scale = window.scale_factor();
    let physical = window.inner_size();
    let width = f64::from(physical.width) / scale - LEFT_BAR_WIDTH - RIGHT_PANEL_WIDTH;
    let height = f64::from(physical.height) / scale - TOP_BAR_HEIGHT;

    (width.max(1.0), height.max(1.0))
}

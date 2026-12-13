use dioxus::prelude::*;

// Keep these in sync with `.bar`, `.right-panel`, `.right-panel.closed` and
// `.topbar` in `assets/style.css`. The map view box is derived from the window
// size; a CSS layout change that alters these dimensions must update them here.
const LEFT_BAR_WIDTH: f64 = 46.0;
const RIGHT_PANEL_WIDTH: f64 = 470.0;
const RIGHT_PANEL_CLOSED_WIDTH: f64 = 46.0;
const TOP_BAR_HEIGHT: f64 = 88.0;
const SPLIT_BORDER_HEIGHT: f64 = 2.0;

#[cfg(feature = "native")]
pub fn use_window_size() -> Signal<(f64, f64)> {
    use dioxus_native::winit::event::WindowEvent;

    let window = dioxus_native::use_window();
    let mut size = use_signal(|| window_size(&window));
    let event_window = window.clone();

    dioxus_native::use_window_event(move |event, _| {
        if matches!(
            event,
            WindowEvent::SurfaceResized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            size.set(window_size(&event_window));
        }
    });

    size
}

#[cfg(feature = "native")]
fn window_size(window: &std::sync::Arc<dyn dioxus_native::winit::window::Window>) -> (f64, f64) {
    let scale = window.scale_factor();
    let physical = window.surface_size();
    let width = f64::from(physical.width) / scale;
    let height = f64::from(physical.height) / scale;

    (width.max(1.0), height.max(1.0))
}

/// Size of the visible map area after bars and optional split mode.
#[must_use]
pub fn map_dimensions(
    window_width: f64,
    window_height: f64,
    split: bool,
    right_open: bool,
) -> (f64, f64) {
    let right_width = if right_open {
        RIGHT_PANEL_WIDTH
    } else {
        RIGHT_PANEL_CLOSED_WIDTH
    };
    let width = window_width - LEFT_BAR_WIDTH - right_width;
    let height = window_height - TOP_BAR_HEIGHT;
    let height = if split {
        height * 0.5 - SPLIT_BORDER_HEIGHT
    } else {
        height
    };

    (width.max(1.0), height.max(1.0))
}

#[cfg(all(feature = "webview", not(feature = "native")))]
pub fn use_window_size() -> Signal<(f64, f64)> {
    use dioxus::desktop::{
        tao::event::{Event, WindowEvent},
        use_window, use_wry_event_handler,
    };

    let window = use_window();
    let mut size = use_signal(|| webview_window_size(&window));
    let event_window = window.clone();

    use_wry_event_handler(move |event, _| {
        if let Event::WindowEvent {
            event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. },
            ..
        } = event
        {
            size.set(webview_window_size(&event_window));
        }
    });

    size
}

#[cfg(all(feature = "webview", not(feature = "native")))]
fn webview_window_size(window: &dioxus::desktop::DesktopContext) -> (f64, f64) {
    let scale = window.scale_factor();
    let physical = window.inner_size();
    let width = f64::from(physical.width) / scale;
    let height = f64::from(physical.height) / scale;

    (width.max(1.0), height.max(1.0))
}

//! `CarteUV` user interface.
//!
//! The UI is renderer-agnostic Dioxus code. The `native` feature (default)
//! launches the Dioxus Native/Blitz renderer; `webview` swaps it for the
//! desktop webview renderer without touching the components.

mod app;
mod map;
mod panels;
mod style;
mod util;
mod viewport;

pub use app::Carteuv;

pub fn run() {
    carteuv_common::init_logging();

    #[cfg(all(feature = "native", feature = "webview"))]
    compile_error!(
        "enable only one of `native` or `webview`; use --no-default-features for webview"
    );

    #[cfg(feature = "native")]
    {
        let attributes = dioxus_native::WindowAttributes::default()
            .with_title("CarteUV — MAVLink GCS")
            .with_surface_size(dioxus_native::LogicalSize::new(1440.0, 900.0))
            .with_min_surface_size(dioxus_native::LogicalSize::new(960.0, 600.0));
        let config = dioxus_native::Config::new().with_window_attributes(attributes);
        dioxus_native::launch_cfg(Carteuv, vec![], vec![Box::new(config)]);
    }

    #[cfg(all(feature = "webview", not(feature = "native")))]
    {
        dioxus::launch(Carteuv);
    }

    #[cfg(not(any(feature = "native", feature = "webview")))]
    {
        compile_error!("enable either the `native` or `webview` feature");
    }
}

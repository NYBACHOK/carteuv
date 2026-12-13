//! `CarteUV` user interface.
//!
//! The UI is renderer-agnostic Dioxus code. The `native` feature (default)
//! launches the Dioxus Native/Blitz renderer; `webview` swaps it for the
//! desktop webview renderer without touching the components.

mod app;
mod style;

pub use app::Carteuv;

pub fn run() {
    carteuv_common_shell::init_logging();

    #[cfg(all(feature = "native", feature = "webview"))]
    compile_error!(
        "enable only one of `native` or `webview`; use --no-default-features for webview"
    );

    #[cfg(feature = "native")]
    {
        let attributes = dioxus_native::WindowAttributes::default()
            .with_title("CarteUV — MAVLink GCS")
            .with_window_icon(app_icon())
            .with_surface_size(dioxus_native::LogicalSize::new(1440.0, 900.0))
            .with_min_surface_size(dioxus_native::LogicalSize::new(960.0, 600.0));
        let config = dioxus_native::Config::new().with_window_attributes(attributes);
        dioxus_native::launch_cfg(Carteuv, vec![], vec![Box::new(config)]);
    }

    #[cfg(all(feature = "webview", not(feature = "native")))]
    {
        // The default Dioxus desktop menu (File/Edit/Window) is a native OS
        // toolbar rather than part of the app; hide it in the webview build.
        let config = dioxus::desktop::Config::new().with_menu(None);
        dioxus::LaunchBuilder::new()
            .with_cfg(config)
            .launch(Carteuv);
    }

    #[cfg(not(any(feature = "native", feature = "webview")))]
    {
        compile_error!("enable either the `native` or `webview` feature");
    }
}

/// Simplified raster version of `assets/icon.svg` for the native window icon.
///
/// Keep the overall silhouette in sync with the SVG, but the raster is
/// intentionally simpler (no spokes) because it only needs to be legible at
/// title-bar/taskbar sizes.
#[cfg(feature = "native")]
#[allow(clippy::cast_possible_truncation)]
fn app_icon() -> Option<dioxus_native::winit::icon::Icon> {
    use dioxus_native::winit::icon::{Icon, RgbaIcon};

    const SIZE: u32 = 64;
    let mut rgba = vec![0_u8; (SIZE * SIZE * 4) as usize];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let xf = f64::from(x) - 31.5;
            let yf = f64::from(y) - 31.5;
            let distance = (xf * xf + yf * yf).sqrt();
            let mut color = [0_u8, 0, 0, 0];

            if distance <= 31.0 {
                color = [13, 17, 23, 255];
            }
            if (28.0..=31.0).contains(&distance) {
                color = [59, 130, 246, 255];
            }

            for (rotor_x, rotor_y) in [(20.0, 20.0), (44.0, 20.0), (20.0, 44.0), (44.0, 44.0)] {
                let rotor_distance =
                    ((f64::from(x) - rotor_x).powi(2) + (f64::from(y) - rotor_y).powi(2)).sqrt();
                if (5.0..=7.0).contains(&rotor_distance) {
                    color = [147, 197, 253, 255];
                }
            }

            if distance <= 7.0 {
                color = [59, 130, 246, 255];
            }
            if distance <= 2.5 {
                color = [226, 232, 240, 255];
            }

            let index = ((y * SIZE + x) * 4) as usize;
            rgba[index..index + 4].copy_from_slice(&color);
        }
    }

    match RgbaIcon::new(rgba, SIZE, SIZE) {
        Ok(icon) => Some(Icon::from(icon)),
        Err(error) => {
            dioxus::logger::tracing::warn!(error = ?error, "failed to build window icon");
            None
        }
    }
}

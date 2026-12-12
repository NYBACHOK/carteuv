//! Rust shell and shared runtime for `CarteUV`.

pub mod link;
pub mod messages;
pub mod mission;
pub mod params;
pub mod scan;
pub mod shell;
mod text;
pub mod tiles;
#[cfg(feature = "video")]
pub mod video;
pub mod video_history;

pub use shell::Shell;

/// Initialise a simple stderr logger controlled by `RUST_LOG`.
pub fn init_logging() {
    use tracing_subscriber::{EnvFilter, layer::SubscriberExt as _, util::SubscriberInitExt as _};

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("carteuv=info,carteuv_common=info,carteuv_ui=info"));

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();
}

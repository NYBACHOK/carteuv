//! Crux shell runtime and effect runner.

pub mod shell;

pub use shell::Shell;

/// Initialise a simple stderr logger controlled by `RUST_LOG`.
pub fn init_logging() {
    use tracing_subscriber::{EnvFilter, layer::SubscriberExt as _, util::SubscriberInitExt as _};

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|error| {
        if std::env::var_os("RUST_LOG").is_some() {
            eprintln!("invalid RUST_LOG ({error}), falling back to carteuv=info");
        }

        EnvFilter::new("carteuv=info")
    });

    if let Err(error) = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init()
    {
        eprintln!("failed to install tracing subscriber: {error}");
    }
}

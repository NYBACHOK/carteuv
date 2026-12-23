//! Persistent application options.

use anyhow::Context;

use crate::kv::{SingleKeyspace, resolve_path};

const OPTIONS_KEYSPACE: &str = "options";
const FONT_SIZE_KEY: &str = "font_size";
const OPTIONS_CACHE_MEMORY_BYTES: u64 = 4 * 1024 * 1024;

pub struct OptionsStore {
    store: SingleKeyspace,
}

impl OptionsStore {
    /// Open the options database.
    ///
    /// The default location is `dirs::config_dir()/carteuv/settings` and can be
    /// overridden with `CARTEUV_SETTINGS`.
    ///
    /// # Errors
    ///
    /// Returns an error when no config directory can be determined or fjall
    /// cannot open the database.
    pub fn open() -> anyhow::Result<Self> {
        let path = resolve_path("CARTEUV_SETTINGS", dirs::config_dir, "carteuv/settings")
            .context("no config directory available for application options")?;
        let store = SingleKeyspace::open(
            &path,
            OPTIONS_KEYSPACE,
            OPTIONS_CACHE_MEMORY_BYTES,
            "application options",
        )?;

        Ok(Self { store })
    }

    /// Load the persisted font size, if any.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task.
    #[must_use]
    pub fn font_size(&self) -> Option<f32> {
        match self.store.get(FONT_SIZE_KEY) {
            Ok(Some(value)) => {
                let text = String::from_utf8_lossy(&value);
                text.trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|size| size.is_finite())
            }
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(error = ?error, "application options read failed");
                None
            }
        }
    }

    /// Persist the application font size.
    ///
    /// # Errors
    ///
    /// Returns an error when the value cannot be stored.
    pub fn set_font_size(&self, size: f32) -> anyhow::Result<()> {
        let _guard = self.store.lock_writes();
        self.store
            .insert(FONT_SIZE_KEY, size.to_string().as_bytes())
            .map_err(anyhow::Error::from)
    }
}

//! Persistent application options.

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use anyhow::Context;
use fjall::{Database, Keyspace, KeyspaceCreateOptions};

const OPTIONS_KEYSPACE: &str = "options";
const FONT_SIZE_KEY: &str = "font_size";
const OPTIONS_CACHE_MEMORY_BYTES: u64 = 4 * 1024 * 1024;

pub struct OptionsStore {
    entries: Keyspace,
    /// Keeps the database (and its background workers) alive.
    _database: Database,
    write_lock: Mutex<()>,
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
        let path = std::env::var_os("CARTEUV_SETTINGS")
            .map(PathBuf::from)
            .or_else(|| dirs::config_dir().map(|path| path.join("carteuv/settings")))
            .context("no config directory available for application options")?;

        let database = Database::builder(&path)
            .cache_size(OPTIONS_CACHE_MEMORY_BYTES)
            .open()
            .with_context(|| format!("failed to open application options at {}", path.display()))?;
        let entries = database
            .keyspace(OPTIONS_KEYSPACE, KeyspaceCreateOptions::default)
            .with_context(|| {
                format!(
                    "failed to open application options keyspace at {}",
                    path.display()
                )
            })?;

        tracing::debug!(path = %path.display(), "application options opened");

        Ok(Self {
            entries,
            _database: database,
            write_lock: Mutex::new(()),
        })
    }

    /// Load the persisted font size, if any.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task.
    #[must_use]
    pub fn font_size(&self) -> Option<f32> {
        match self.entries.get(FONT_SIZE_KEY) {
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
        let _guard = self.lock_writes();
        self.entries
            .insert(FONT_SIZE_KEY, size.to_string().as_bytes())
            .map_err(anyhow::Error::from)
    }

    fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.write_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

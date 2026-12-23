//! Persistent recent `MAVLink` forwarding target URLs, ten entries.

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use anyhow::Context;
use fjall::{Database, Keyspace, KeyspaceCreateOptions};

const MAX_ENTRIES: usize = 10;
const HISTORY_KEYSPACE: &str = "forward-history";
const HISTORY_KEY: &str = "history";
const HISTORY_CACHE_MEMORY_BYTES: u64 = 8 * 1024 * 1024;

pub struct ForwardHistory {
    entries: Keyspace,
    /// Keeps the database (and its background workers) alive.
    _database: Database,
    write_lock: Mutex<()>,
}

impl ForwardHistory {
    /// Open the forwarding history database.
    ///
    /// The default location is `dirs::cache_dir()/carteuv/forward-history` and
    /// can be overridden with `CARTEUV_FORWARD_HISTORY`.
    ///
    /// # Errors
    ///
    /// Returns an error when no cache directory can be determined or fjall
    /// cannot open the database.
    pub fn open() -> anyhow::Result<Self> {
        let path = std::env::var_os("CARTEUV_FORWARD_HISTORY")
            .map(PathBuf::from)
            .or_else(|| dirs::cache_dir().map(|path| path.join("carteuv/forward-history")))
            .context("no cache directory available for forwarding history")?;

        let database = Database::builder(&path)
            .cache_size(HISTORY_CACHE_MEMORY_BYTES)
            .open()
            .with_context(|| format!("failed to open forwarding history at {}", path.display()))?;
        let entries = database
            .keyspace(HISTORY_KEYSPACE, KeyspaceCreateOptions::default)
            .with_context(|| {
                format!(
                    "failed to open forwarding history keyspace at {}",
                    path.display()
                )
            })?;

        tracing::debug!(path = %path.display(), "forwarding history opened");

        Ok(Self {
            entries,
            _database: database,
            write_lock: Mutex::new(()),
        })
    }

    /// Load recent forwarding targets.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task.
    #[must_use]
    pub fn load(&self) -> Vec<String> {
        match self.entries.get(HISTORY_KEY) {
            Ok(value) => value.map(|value| parse_history(&value)).unwrap_or_default(),
            Err(error) => {
                tracing::warn!(error = ?error, "forwarding history read failed");
                Vec::new()
            }
        }
    }

    /// Add a target to the front of the history and return the new list.
    ///
    /// # Errors
    ///
    /// Returns an error when the stored history cannot be read or written.
    pub fn record(&self, target: &str) -> anyhow::Result<Vec<String>> {
        let target = target.trim();

        if target.is_empty()
            || target
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return Ok(self.load());
        }

        let _guard = self.lock_writes();
        let mut entries = match self.entries.get(HISTORY_KEY) {
            Ok(Some(value)) => parse_history(&value),
            Ok(None) => Vec::new(),
            Err(error) => {
                tracing::warn!(error = ?error, "forwarding history read failed");
                return Err(error.into());
            }
        };

        entries.retain(|entry| entry != target);
        entries.insert(0, target.to_owned());
        entries.truncate(MAX_ENTRIES);

        let value = entries.join("\n");
        if let Err(error) = self.entries.insert(HISTORY_KEY, value.as_bytes()) {
            tracing::warn!(error = ?error, "failed to store forwarding history");
            return Err(error.into());
        }

        Ok(entries)
    }

    fn lock_writes(&self) -> MutexGuard<'_, ()> {
        self.write_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn parse_history(value: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(value)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(MAX_ENTRIES)
        .map(ToOwned::to_owned)
        .collect()
}

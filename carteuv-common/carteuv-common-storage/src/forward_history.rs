//! Persistent recent `MAVLink` forwarding target URLs, ten entries.

use anyhow::Context;
use carteuv_core::MAX_FORWARD_HISTORY;

use crate::kv::{SingleKeyspace, resolve_path};

const HISTORY_KEYSPACE: &str = "forward-history";
const HISTORY_KEY: &str = "history";
const HISTORY_CACHE_MEMORY_BYTES: u64 = 8 * 1024 * 1024;

pub struct ForwardHistory {
    store: SingleKeyspace,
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
        let path = resolve_path(
            "CARTEUV_FORWARD_HISTORY",
            dirs::cache_dir,
            "carteuv/forward-history",
        )
        .context("no cache directory available for forwarding history")?;
        let store = SingleKeyspace::open(
            &path,
            HISTORY_KEYSPACE,
            HISTORY_CACHE_MEMORY_BYTES,
            "forwarding history",
        )?;

        Ok(Self { store })
    }

    /// Load recent forwarding targets.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task.
    #[must_use]
    pub fn load(&self) -> Vec<String> {
        match self.store.get(HISTORY_KEY) {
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

        let _guard = self.store.lock_writes();
        let mut entries = match self.store.get(HISTORY_KEY) {
            Ok(Some(value)) => parse_history(&value),
            Ok(None) => Vec::new(),
            Err(error) => {
                tracing::warn!(error = ?error, "forwarding history read failed");
                return Err(error.into());
            }
        };

        entries.retain(|entry| entry != target);
        entries.insert(0, target.to_owned());
        entries.truncate(MAX_FORWARD_HISTORY);

        let value = entries.join("\n");
        if let Err(error) = self.store.insert(HISTORY_KEY, value.as_bytes()) {
            tracing::warn!(error = ?error, "failed to store forwarding history");
            return Err(error.into());
        }

        Ok(entries)
    }
}

fn parse_history(value: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(value)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(MAX_FORWARD_HISTORY)
        .map(ToOwned::to_owned)
        .collect()
}

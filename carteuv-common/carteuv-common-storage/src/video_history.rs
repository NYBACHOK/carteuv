//! Persistent recent video stream URLs, five per camera.

use anyhow::Context;
use carteuv_core::VideoChannel;

use crate::kv::{SingleKeyspace, resolve_path};

const MAX_ENTRIES: usize = 5;
const HISTORY_KEYSPACE: &str = "history";
const HISTORY_CACHE_MEMORY_BYTES: u64 = 8 * 1024 * 1024;

pub struct VideoHistory {
    store: SingleKeyspace,
}

impl VideoHistory {
    /// Open the history database.
    ///
    /// The default location is `dirs::cache_dir()/carteuv/video-history` and can
    /// be overridden with `CARTEUV_VIDEO_HISTORY`.
    ///
    /// # Errors
    ///
    /// Returns an error when no cache directory can be determined or fjall
    /// cannot open the database.
    pub fn open() -> anyhow::Result<Self> {
        let path = resolve_path(
            "CARTEUV_VIDEO_HISTORY",
            dirs::cache_dir,
            "carteuv/video-history",
        )
        .context("no cache directory available for video history")?;
        let store = SingleKeyspace::open(
            &path,
            HISTORY_KEYSPACE,
            HISTORY_CACHE_MEMORY_BYTES,
            "video history",
        )?;

        Ok(Self { store })
    }

    /// Load a camera's recent URLs.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task.
    #[must_use]
    pub fn load(&self, channel: VideoChannel) -> Vec<String> {
        match self.store.get(&key(channel)) {
            Ok(value) => value.map(|value| parse_history(&value)).unwrap_or_default(),
            Err(error) => {
                tracing::warn!(error = ?error, "video history read failed");
                Vec::new()
            }
        }
    }

    /// Add a URL to the front of a camera's history and return the new list.
    ///
    /// The write lock serializes concurrent recordings so two updates cannot
    /// overwrite each other. A read or write failure is returned to the caller
    /// so it can keep the previous UI state instead of publishing unpersisted
    /// entries.
    ///
    /// # Errors
    ///
    /// Returns an error when the stored history cannot be read or written.
    pub fn record(&self, channel: VideoChannel, url: &str) -> anyhow::Result<Vec<String>> {
        let url = url.trim();

        if url.is_empty()
            || url
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return Ok(self.load(channel));
        }

        let _guard = self.store.lock_writes();
        let mut entries = match self.store.get(&key(channel)) {
            Ok(Some(value)) => parse_history(&value),
            Ok(None) => Vec::new(),
            Err(error) => {
                tracing::warn!(error = ?error, "video history read failed");
                return Err(error.into());
            }
        };

        entries.retain(|entry| entry != url);
        entries.insert(0, url.to_owned());
        entries.truncate(MAX_ENTRIES);

        let value = entries.join("\n");
        if let Err(error) = self.store.insert(&key(channel), value.as_bytes()) {
            tracing::warn!(error = ?error, "failed to store video history");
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
        .take(MAX_ENTRIES)
        .map(ToOwned::to_owned)
        .collect()
}

fn key(channel: VideoChannel) -> String {
    format!("history/{}", channel.index())
}

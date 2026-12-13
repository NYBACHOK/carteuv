//! Persistent recent video stream URLs, five per camera.

use std::path::PathBuf;

use anyhow::Context;
use carteuv_core::VideoChannel;

const MAX_ENTRIES: usize = 5;

pub struct VideoHistory {
    db: sled::Db,
}

impl VideoHistory {
    /// Open the history database.
    ///
    /// The default location is `dirs::cache_dir()/carteuv/video-history` and can
    /// be overridden with `CARTEUV_VIDEO_HISTORY`.
    ///
    /// # Errors
    ///
    /// Returns an error when no cache directory can be determined or sled
    /// cannot open the database.
    pub fn open() -> anyhow::Result<Self> {
        let path = std::env::var_os("CARTEUV_VIDEO_HISTORY")
            .map(PathBuf::from)
            .or_else(|| dirs::cache_dir().map(|path| path.join("carteuv/video-history")))
            .context("no cache directory available for video history")?;

        let db = sled::open(&path)
            .with_context(|| format!("failed to open video history at {}", path.display()))?;
        tracing::debug!(path = %path.display(), "video history opened");

        Ok(Self { db })
    }

    /// Load a camera's recent URLs.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task.
    #[must_use]
    pub fn load(&self, channel: VideoChannel) -> Vec<String> {
        match self.db.get(key(channel)) {
            Ok(value) => value.map(|value| parse_history(&value)).unwrap_or_default(),
            Err(error) => {
                tracing::warn!(error = ?error, "video history read failed");
                Vec::new()
            }
        }
    }

    /// Add a URL to the front of a camera's history and return the new list.
    ///
    /// The read-modify-write runs inside one sled update, so concurrent
    /// recordings cannot overwrite each other and a read failure never
    /// truncates the stored history.
    pub fn record(&self, channel: VideoChannel, url: &str) -> Vec<String> {
        let url = url.trim();

        if url.is_empty()
            || url
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return self.load(channel);
        }

        let result = self.db.update_and_fetch(key(channel), |old| {
            let mut entries = old.map(parse_history).unwrap_or_default();
            entries.retain(|entry| entry != url);
            entries.insert(0, url.to_owned());
            entries.truncate(MAX_ENTRIES);
            Some(entries.join("\n").into_bytes())
        });

        match result {
            Ok(Some(value)) => parse_history(&value),
            Ok(None) => self.load(channel),
            Err(error) => {
                tracing::warn!(error = ?error, "failed to store video history");
                self.load(channel)
            }
        }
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

//! Persistent sled cache for raster map tiles.
//!
//! Cache keys are `tile/{source}/{zoom:03}/{x:010}/{y:010}`. Because sled keeps
//! keys ordered, a source/zoom zone can be scanned later with a prefix such as
//! `tile/osm/016/` without adding a database schema.

use std::path::PathBuf;

use carteuv_core::{MapSource, TileKey, TileRequest};

const TILE_CACHE_ENV: &str = "CARTEUV_TILE_CACHE";
const TILE_CACHE_DIR: &str = "carteuv/tiles";
// Sled's in-memory page cache budget. The on-disk cache is intentionally
// unbounded and can be removed manually; see README.
const TILE_CACHE_MEMORY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct TileStore {
    db: sled::Db,
}

impl TileStore {
    /// Open the tile cache, returning `None` when the cache directory cannot be
    /// created or sled cannot open it.
    #[must_use]
    pub fn open() -> Option<Self> {
        let path = cache_path()?;

        if let Err(error) = std::fs::create_dir_all(&path) {
            tracing::warn!(path = %path.display(), error = ?error, "failed to create tile cache directory");
            return None;
        }

        match sled::Config::new()
            .path(&path)
            .cache_capacity(TILE_CACHE_MEMORY_BYTES)
            .open()
        {
            Ok(db) => {
                tracing::info!(path = %path.display(), "tile cache opened");
                Some(Self { db })
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), error = ?error, "failed to open tile cache");
                None
            }
        }
    }

    /// Read cached tiles for `requests`; misses and read errors are omitted.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task; offload it (for example with `spawn_blocking`).
    #[must_use]
    pub fn load_many(&self, requests: &[TileRequest]) -> Vec<(TileKey, Vec<u8>)> {
        requests
            .iter()
            .filter_map(|request| match self.db.get(cache_key(request.key)) {
                Ok(Some(value)) => Some((request.key, value.to_vec())),
                Ok(None) => None,
                Err(error) => {
                    tracing::debug!(error = ?error, "tile cache read failed");
                    None
                }
            })
            .collect()
    }

    /// Store downloaded tiles as one atomic sled batch.
    ///
    /// This performs blocking disk I/O and must not be called directly from an
    /// async task; offload it (for example with `spawn_blocking`).
    pub fn store_many(&self, tiles: Vec<(TileKey, Vec<u8>)>) {
        let mut batch = sled::Batch::default();
        for (key, bytes) in tiles {
            batch.insert(cache_key(key), bytes);
        }

        if let Err(error) = self.db.apply_batch(batch) {
            tracing::debug!(error = ?error, "tile cache write failed");
        }

        // Durability is not required for a disposable cache; sled flushes the
        // log in the background.
    }
}

fn cache_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(TILE_CACHE_ENV) {
        return Some(PathBuf::from(path));
    }

    dirs::cache_dir().map(|path| path.join(TILE_CACHE_DIR))
}

fn cache_key(key: TileKey) -> Vec<u8> {
    let source = match key.source {
        MapSource::OpenStreetMap => "osm",
        MapSource::Satellite => "sat",
    };

    format!("tile/{source}/{:03}/{:010}/{:010}", key.zoom, key.x, key.y).into_bytes()
}

//! Raster tile downloader with a persistent sled cache.
//!
//! The core deliberately never performs I/O. It emits a `FetchTiles` effect
//! containing the tiles it needs; this client looks them up on disk, downloads
//! the rest concurrently, stores the bytes in sled and feeds data URLs back as
//! core events.
//!
//! Cache keys are `tile/{source}/{zoom:02}/{x:07}/{y:07}`. Because sled keeps
//! keys ordered, a source/zoom zone can be scanned later with a prefix such as
//! `tile/osm/16/` without adding a database schema.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use carteuv_core::{Event, MapSource, TileData, TileKey, TileRequest};
use futures::StreamExt as _;
use tokio::{runtime::Handle, sync::mpsc::UnboundedSender};

const MAX_CONCURRENT_TILE_REQUESTS: usize = 8;
const TILE_CACHE_ENV: &str = "CARTEUV_TILE_CACHE";
const TILE_CACHE_DIR: &str = "carteuv/tiles";
const TILE_CACHE_CAPACITY_BYTES: u64 = 64 * 1024 * 1024;
const TILE_USER_AGENT: &str = concat!(
    "carteuv/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/NYBACHOK/carteuv; MAVLink ground control)"
);

#[derive(Clone)]
struct TileCache {
    db: sled::Db,
}

impl TileCache {
    fn open() -> Option<Self> {
        let path = cache_path()?;

        if let Err(error) = std::fs::create_dir_all(&path) {
            tracing::warn!(path = %path.display(), error = ?error, "failed to create tile cache directory");
            return None;
        }

        match sled::Config::new()
            .path(&path)
            .cache_capacity(TILE_CACHE_CAPACITY_BYTES)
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

    fn load_many(&self, requests: &[TileRequest]) -> Vec<(TileKey, Vec<u8>)> {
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

    fn store_many(&self, tiles: Vec<(TileKey, Vec<u8>)>) {
        for (key, bytes) in tiles {
            if let Err(error) = self.db.insert(cache_key(key), bytes) {
                tracing::debug!(error = ?error, "tile cache write failed");
            }
        }

        if let Err(error) = self.db.flush() {
            tracing::debug!(error = ?error, "tile cache flush failed");
        }
    }
}

#[derive(Clone)]
pub struct TileClient {
    client: reqwest::Client,
    in_flight: Arc<Mutex<HashSet<TileKey>>>,
    events: UnboundedSender<Event>,
    handle: Handle,
    cache: Option<TileCache>,
}

impl TileClient {
    #[must_use]
    pub fn new(events: UnboundedSender<Event>, handle: Handle) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(TILE_USER_AGENT)
            .build()
            .unwrap_or_default();

        Self {
            client,
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            events,
            handle,
            cache: TileCache::open(),
        }
    }

    /// Queue downloads for the requested tiles.
    ///
    /// # Panics
    ///
    /// Panics if the in-flight set lock was poisoned by another thread.
    pub fn fetch(&self, requests: Vec<TileRequest>) {
        let requests = {
            let mut in_flight = self.in_flight.lock().expect("tile in-flight lock poisoned");
            requests
                .into_iter()
                .filter(|request| in_flight.insert(request.key))
                .collect::<Vec<_>>()
        };

        if requests.is_empty() {
            return;
        }

        let all_keys = requests
            .iter()
            .map(|request| request.key)
            .collect::<Vec<_>>();
        let client = self.client.clone();
        let in_flight = Arc::clone(&self.in_flight);
        let events = self.events.clone();
        let handle = self.handle.clone();
        let cache = self.cache.clone();

        self.handle.spawn(async move {
            let misses = if let Some(cache) = cache.clone() {
                let requests_for_cache = requests.clone();
                let hits = handle
                    .spawn_blocking(move || cache.load_many(&requests_for_cache))
                    .await
                    .unwrap_or_default();
                let hit_keys = hits.iter().map(|(key, _)| *key).collect::<HashSet<_>>();
                let cached_tiles = hits
                    .into_iter()
                    .map(|(key, bytes)| TileData {
                        key,
                        data_url: bytes_to_data_url(&bytes).into(),
                    })
                    .collect::<Vec<_>>();

                if !cached_tiles.is_empty() {
                    tracing::debug!(
                        cached = cached_tiles.len(),
                        "served map tiles from disk cache"
                    );
                    let _ = events.send(Event::TilesLoaded(cached_tiles));
                }

                requests
                    .into_iter()
                    .filter(|request| !hit_keys.contains(&request.key))
                    .collect::<Vec<_>>()
            } else {
                requests
            };

            let downloaded = futures::stream::iter(misses)
                .map(|request| {
                    let client = client.clone();
                    let events = events.clone();

                    async move {
                        match fetch_one(&client, &request).await {
                            Ok(bytes) => {
                                let _ = events.send(Event::TilesLoaded(vec![TileData {
                                    key: request.key,
                                    data_url: bytes_to_data_url(&bytes).into(),
                                }]));
                                Some((request.key, bytes))
                            }
                            Err(error) => {
                                tracing::debug!(
                                    url = request.url,
                                    error = ?error,
                                    "map tile download failed"
                                );
                                None
                            }
                        }
                    }
                })
                .buffer_unordered(MAX_CONCURRENT_TILE_REQUESTS)
                .collect::<Vec<_>>()
                .await;

            if let Some(cache) = cache {
                let downloaded = downloaded.into_iter().flatten().collect::<Vec<_>>();

                if !downloaded.is_empty() {
                    handle.spawn_blocking(move || cache.store_many(downloaded));
                }
            }

            if let Ok(mut in_flight) = in_flight.lock() {
                for key in all_keys {
                    in_flight.remove(&key);
                }
            }
        });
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

    format!("tile/{source}/{:02}/{:07}/{:07}", key.zoom, key.x, key.y).into_bytes()
}

async fn fetch_one(client: &reqwest::Client, request: &TileRequest) -> anyhow::Result<Vec<u8>> {
    let response = client.get(&request.url).send().await?.error_for_status()?;
    let bytes = response.bytes().await?;

    Ok(bytes.to_vec())
}

fn bytes_to_data_url(bytes: &[u8]) -> String {
    let mime = detect_mime(bytes);
    let encoded = STANDARD.encode(bytes);

    format!("data:{mime};base64,{encoded}")
}

fn detect_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return "image/png";
    }

    if bytes.starts_with(&[0xFF, 0xD8]) {
        return "image/jpeg";
    }

    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(&b"WEBP"[..]) {
        return "image/webp";
    }

    "image/png"
}

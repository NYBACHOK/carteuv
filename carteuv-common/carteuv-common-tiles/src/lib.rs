//! Raster tile downloader.
//!
//! The core deliberately never performs I/O. It emits a `FetchTiles` effect
//! containing the tiles it needs; this client looks them up in the persistent
//! tile store, downloads the rest concurrently, stores the bytes and feeds data
//! URLs back as core events.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use carteuv_common_storage::TileStore;
use carteuv_core::{Event, TileData, TileKey, TileRequest};
use futures::StreamExt as _;
use tokio::{
    runtime::Handle,
    sync::{Semaphore, mpsc},
};

const MAX_CONCURRENT_TILE_REQUESTS: usize = 8;
const MAX_TILE_BYTES: usize = 4 * 1024 * 1024;
const TILE_USER_AGENT: &str = concat!(
    "carteuv/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/NYBACHOK/carteuv; MAVLink ground control)"
);

#[derive(Clone)]
pub struct TileClient {
    client: reqwest::Client,
    in_flight: Arc<Mutex<HashSet<TileKey>>>,
    permits: Arc<Semaphore>,
    events: mpsc::Sender<Event>,
    handle: Handle,
    cache: Option<TileStore>,
}

impl TileClient {
    #[must_use]
    pub fn new(events: mpsc::Sender<Event>, handle: Handle) -> Self {
        let client = match reqwest::Client::builder()
            .user_agent(TILE_USER_AGENT)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .build()
        {
            Ok(client) => client,
            Err(error) => {
                tracing::warn!(error = ?error, "failed to build tile HTTP client");
                reqwest::Client::new()
            }
        };

        Self {
            client,
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            permits: Arc::new(Semaphore::new(MAX_CONCURRENT_TILE_REQUESTS)),
            events,
            handle,
            cache: TileStore::open(),
        }
    }

    /// Queue downloads for the requested tiles.
    #[allow(clippy::too_many_lines)]
    pub fn fetch(&self, requests: Vec<TileRequest>) {
        let requests = {
            let mut in_flight = lock_in_flight(&self.in_flight);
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
        let guard = InFlightGuard {
            keys: all_keys,
            set: Arc::clone(&self.in_flight),
        };
        let client = self.client.clone();
        let permits = Arc::clone(&self.permits);
        let events = self.events.clone();
        let handle = self.handle.clone();
        let cache = self.cache.clone();

        self.handle.spawn(async move {
            let _guard = guard;
            let misses = if let Some(cache) = cache.clone() {
                let requests_for_cache = requests.clone();
                let hits = match handle
                    .spawn_blocking(move || cache.load_many(&requests_for_cache))
                    .await
                {
                    Ok(hits) => hits,
                    Err(error) => {
                        tracing::warn!(
                            error = ?error,
                            is_panic = error.is_panic(),
                            "tile cache read task failed; treating batch as cache miss"
                        );
                        Vec::new()
                    }
                };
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
                    if let Err(error) = events.send(Event::TilesLoaded(cached_tiles)).await {
                        tracing::debug!(error = ?error, "failed to deliver cached tiles to shell");
                    }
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
                    let permits = Arc::clone(&permits);
                    let events = events.clone();

                    async move {
                        let key = request.key;
                        let Ok(_permit) = permits.acquire().await else {
                            return (key, None);
                        };

                        match fetch_one(&client, &request).await {
                            Ok(bytes) => {
                                if let Err(error) = events
                                    .send(Event::TilesLoaded(vec![TileData {
                                        key,
                                        data_url: bytes_to_data_url(&bytes).into(),
                                    }]))
                                    .await
                                {
                                    tracing::debug!(error = ?error, "failed to deliver tile to shell");
                                }
                                (key, Some(bytes))
                            }
                            Err(error) => {
                                tracing::debug!(
                                    url = request.url,
                                    error = ?error,
                                    "map tile download failed"
                                );
                                (key, None)
                            }
                        }
                    }
                })
                .buffer_unordered(MAX_CONCURRENT_TILE_REQUESTS)
                .collect::<Vec<_>>()
                .await;

            let mut failed = Vec::new();
            let mut successful = Vec::new();

            for (key, bytes) in downloaded {
                match bytes {
                    Some(bytes) => successful.push((key, bytes)),
                    None => failed.push(key),
                }
            }

            if !failed.is_empty()
                && let Err(error) = events.send(Event::TilesFailed(failed)).await
            {
                tracing::debug!(error = ?error, "failed to deliver tile failures to shell");
            }

            if let Some(cache) = cache
                && !successful.is_empty()
                && let Err(error) = handle
                    .spawn_blocking(move || cache.store_many(successful))
                    .await
            {
                tracing::warn!(
                    error = ?error,
                    is_panic = error.is_panic(),
                    "tile cache write task failed"
                );
            }
        });
    }
}

fn lock_in_flight(set: &Mutex<HashSet<TileKey>>) -> std::sync::MutexGuard<'_, HashSet<TileKey>> {
    set.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Removes keys from the in-flight set on every exit path, including panic or
/// task cancellation.
struct InFlightGuard {
    keys: Vec<TileKey>,
    set: Arc<Mutex<HashSet<TileKey>>>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let mut set = lock_in_flight(&self.set);
        for key in &self.keys {
            set.remove(key);
        }
    }
}

async fn fetch_one(client: &reqwest::Client, request: &TileRequest) -> anyhow::Result<Vec<u8>> {
    let response = client.get(&request.url).send().await?.error_for_status()?;

    if response
        .content_length()
        .is_some_and(|length| length > MAX_TILE_BYTES as u64)
    {
        anyhow::bail!("tile body exceeds {MAX_TILE_BYTES} bytes");
    }

    let bytes = response.bytes().await?;
    anyhow::ensure!(
        bytes.len() <= MAX_TILE_BYTES,
        "tile body exceeds {MAX_TILE_BYTES} bytes"
    );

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

//! Raster tile downloader.
//!
//! The core deliberately never performs I/O. It emits a `FetchTiles` effect
//! containing the tiles it needs; this client downloads them concurrently,
//! converts them to data URLs and feeds them back as core events.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use carteuv_core::{Event, TileData, TileKey, TileRequest};
use futures::StreamExt as _;
use tokio::{runtime::Handle, sync::mpsc::UnboundedSender};

const MAX_CONCURRENT_TILE_REQUESTS: usize = 8;
const TILE_USER_AGENT: &str = concat!(
    "carteuv/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/carteuv; MAVLink ground control)"
);

#[derive(Debug, Clone)]
pub struct TileClient {
    client: reqwest::Client,
    in_flight: Arc<Mutex<HashSet<TileKey>>>,
    events: UnboundedSender<Event>,
    handle: Handle,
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

        let client = self.client.clone();
        let in_flight = Arc::clone(&self.in_flight);
        let events = self.events.clone();

        self.handle.spawn(async move {
            futures::stream::iter(requests)
                .for_each_concurrent(MAX_CONCURRENT_TILE_REQUESTS, |request| {
                    let client = client.clone();
                    let in_flight = Arc::clone(&in_flight);
                    let events = events.clone();

                    async move {
                        match fetch_one(&client, &request).await {
                            Ok(data_url) => {
                                let _ = events.send(Event::TilesLoaded(vec![TileData {
                                    key: request.key,
                                    data_url: data_url.into(),
                                }]));
                            }
                            Err(error) => {
                                tracing::debug!(
                                    url = request.url,
                                    error = ?error,
                                    "map tile download failed"
                                );
                            }
                        }

                        if let Ok(mut in_flight) = in_flight.lock() {
                            in_flight.remove(&request.key);
                        }
                    }
                })
                .await;
        });
    }
}

async fn fetch_one(client: &reqwest::Client, request: &TileRequest) -> anyhow::Result<String> {
    let response = client.get(&request.url).send().await?.error_for_status()?;
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = response.bytes().await?;

    let mime = detect_mime(&bytes, content_type.as_deref());
    let encoded = STANDARD.encode(bytes);

    Ok(format!("data:{mime};base64,{encoded}"))
}

fn detect_mime(bytes: &[u8], content_type: Option<&str>) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return "image/png";
    }

    if bytes.starts_with(&[0xFF, 0xD8]) {
        return "image/jpeg";
    }

    match content_type {
        Some(value) if value.contains("jpeg") || value.contains("jpg") => "image/jpeg",
        Some(value) if value.contains("webp") => "image/webp",
        _ => "image/png",
    }
}

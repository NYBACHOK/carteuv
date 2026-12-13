//! `GStreamer` video capture for the left-hand video panel.
//!
//! Each source is turned into a small JPEG appsink feed. Frames are converted
//! to data URLs and sent through the shell event channel, so the UI stays
//! renderer-agnostic (the same images work in the native and webview builds).
//!
//! Sources are RTSP or UDP/RTP streams carrying H.264 or H.265. The URL and
//! codec are edited in the video pane and applied with a [`VideoOperation`]
//! effect. Each feed gets one automatic retry after a pipeline error.

use std::{
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use carteuv_core::{Event, VideoChannel, VideoCodec, VideoFrame, VideoSourceConfig};
use futures::StreamExt;
use gstreamer::{glib::object::Cast, prelude::*};
use gstreamer_app::{AppSink, AppSinkCallbacks};
use tokio::{runtime::Handle, sync::mpsc, task::JoinHandle, time};
use tracing::{debug, info, warn};

const VIDEO_WIDTH: i32 = 480;
const VIDEO_HEIGHT: i32 = 270;
const VIDEO_FPS: i32 = 8;
const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const JPEG_QUALITY: i32 = 70;
const RETRY_DELAY: Duration = Duration::from_secs(2);

struct ChannelState {
    pipeline: Option<gstreamer::Pipeline>,
    watcher: Option<JoinHandle<()>>,
    source: VideoSourceConfig,
    generation: u64,
}

/// Owns the running `GStreamer` pipelines for the lifetime of the shell.
pub struct VideoClient {
    events: mpsc::Sender<Event>,
    handle: Handle,
    channels: Mutex<[ChannelState; VideoChannel::ALL.len()]>,
}

impl VideoClient {
    /// Create the client. No pipeline is opened until the user starts a camera.
    #[must_use]
    pub fn start(events: &mpsc::Sender<Event>, handle: &Handle) -> Arc<Self> {
        let client = Arc::new(Self {
            events: events.clone(),
            handle: handle.clone(),
            channels: Mutex::new(std::array::from_fn(|index| ChannelState {
                pipeline: None,
                watcher: None,
                source: carteuv_core::default_video_source(VideoChannel::from_index(index)),
                generation: 0,
            })),
        });

        if let Err(error) = gstreamer::init() {
            let message = format!("failed to initialise GStreamer: {error}");
            warn!("{message}");
            for channel in VideoChannel::ALL {
                send_error(events, channel, message.clone());
            }
        }

        client
    }

    /// Open or restart the pipeline for one channel.
    pub fn set_source(self: &Arc<Self>, channel: VideoChannel, source: &VideoSourceConfig) {
        self.apply_source(channel, source, true);
    }

    /// Stop the pipeline for one channel.
    pub fn stop(&self, channel: VideoChannel) {
        let index = channel.index();
        let (previous, watcher) = {
            let mut channels = self.lock_channels();
            let state = &mut channels[index];
            state.generation = state.generation.wrapping_add(1);
            (state.pipeline.take(), state.watcher.take())
        };

        if let Some(watcher) = watcher {
            watcher.abort();
        }
        if let Some(previous) = previous {
            let _ = previous.set_state(gstreamer::State::Null);
        }
    }

    fn apply_source(
        self: &Arc<Self>,
        channel: VideoChannel,
        source: &VideoSourceConfig,
        retry: bool,
    ) {
        let index = channel.index();
        let (previous, watcher, generation) = {
            let mut channels = self.lock_channels();
            let state = &mut channels[index];
            state.generation = state.generation.wrapping_add(1);
            state.source = source.clone();
            (
                state.pipeline.take(),
                state.watcher.take(),
                state.generation,
            )
        };

        if let Some(watcher) = watcher {
            watcher.abort();
        }
        if let Some(previous) = previous {
            let _ = previous.set_state(gstreamer::State::Null);
        }

        self.start_and_store(channel, source, generation, retry);
    }

    fn restart_after_error(self: &Arc<Self>, channel: VideoChannel, generation: u64) {
        let index = channel.index();
        let (source, previous, watcher, next_generation) = {
            let mut channels = self.lock_channels();
            let state = &mut channels[index];

            if state.generation != generation {
                return;
            }

            state.generation = state.generation.wrapping_add(1);
            (
                state.source.clone(),
                state.pipeline.take(),
                state.watcher.take(),
                state.generation,
            )
        };

        if let Some(watcher) = watcher {
            watcher.abort();
        }
        if let Some(previous) = previous {
            let _ = previous.set_state(gstreamer::State::Null);
        }

        self.start_and_store(channel, &source, next_generation, false);
    }

    fn start_and_store(
        self: &Arc<Self>,
        channel: VideoChannel,
        source: &VideoSourceConfig,
        generation: u64,
        retry: bool,
    ) {
        let index = channel.index();

        match start_pipeline(
            self.events.clone(),
            &self.handle,
            channel,
            source,
            generation,
            retry,
            &Arc::downgrade(self),
        ) {
            Ok((pipeline, watcher)) => {
                let mut channels = self.lock_channels();
                let state = &mut channels[index];

                if state.generation == generation {
                    state.pipeline = Some(pipeline);
                    state.watcher = watcher;
                } else {
                    drop(channels);
                    if let Some(watcher) = watcher {
                        watcher.abort();
                    }
                    let _ = pipeline.set_state(gstreamer::State::Null);
                }
            }
            Err(error) => {
                let error = redact_credentials(&format!("{error:#}"));
                warn!(
                    channel = channel.label(),
                    error, "failed to start GStreamer video"
                );
                send_error(&self.events, channel, error);
            }
        }
    }

    fn teardown_if_current(&self, channel: VideoChannel, generation: u64) {
        let index = channel.index();
        let (pipeline, watcher) = {
            let mut channels = self.lock_channels();
            let state = &mut channels[index];

            if state.generation != generation {
                return;
            }

            state.generation = state.generation.wrapping_add(1);
            (state.pipeline.take(), state.watcher.take())
        };

        if let Some(watcher) = watcher {
            watcher.abort();
        }
        if let Some(pipeline) = pipeline {
            let _ = pipeline.set_state(gstreamer::State::Null);
        }
    }

    fn lock_channels(&self) -> MutexGuard<'_, [ChannelState; VideoChannel::ALL.len()]> {
        match self.channels.lock() {
            Ok(channels) => channels,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl Drop for VideoClient {
    fn drop(&mut self) {
        let (pipelines, watchers) = {
            let mut channels = self.lock_channels();
            (
                channels
                    .iter_mut()
                    .filter_map(|state| state.pipeline.take())
                    .collect::<Vec<_>>(),
                channels
                    .iter_mut()
                    .filter_map(|state| state.watcher.take())
                    .collect::<Vec<_>>(),
            )
        };

        for watcher in watchers {
            watcher.abort();
        }
        for pipeline in pipelines {
            let _ = pipeline.set_state(gstreamer::State::Null);
        }
    }
}

fn start_pipeline(
    events: mpsc::Sender<Event>,
    handle: &Handle,
    channel: VideoChannel,
    source: &VideoSourceConfig,
    generation: u64,
    retry: bool,
    client: &Weak<VideoClient>,
) -> anyhow::Result<(gstreamer::Pipeline, Option<JoinHandle<()>>)> {
    let pipeline_description = pipeline_description(source)?;

    info!(
        channel = channel.label(),
        "starting GStreamer video pipeline"
    );

    let pipeline = gstreamer::parse::launch(&pipeline_description)?
        .downcast::<gstreamer::Pipeline>()
        .map_err(|_| anyhow::anyhow!("GStreamer source did not produce a pipeline"))?;

    let appsink = pipeline
        .by_name("sink")
        .ok_or_else(|| anyhow::anyhow!("GStreamer pipeline has no appsink named sink"))?
        .downcast::<AppSink>()
        .map_err(|_| anyhow::anyhow!("GStreamer appsink has an unexpected type"))?;

    let watcher_client = client.clone();
    appsink.set_callbacks(
        AppSinkCallbacks::builder()
            .new_sample({
                let events = events.clone();
                let client = client.clone();
                move |appsink| {
                    if let Some(client) = client.upgrade()
                        && client.lock_channels()[channel.index()].generation != generation
                    {
                        // A restarted or torn-down pipeline can still deliver a
                        // sample while it transitions to Null; drop stale frames.
                        return Ok(gstreamer::FlowSuccess::Ok);
                    }

                    match appsink.pull_sample() {
                        Ok(sample) => match frame_from_sample(channel, &sample) {
                            Some(frame) => {
                                if events.try_send(Event::VideoFrame(frame)).is_err() {
                                    debug!(
                                        channel = channel.label(),
                                        "video frame queue full; dropping frame"
                                    );
                                }
                            }
                            None => {
                                debug!(
                                    channel = channel.label(),
                                    "video sample had no usable JPEG buffer"
                                );
                            }
                        },
                        Err(error) => {
                            debug!(
                                channel = channel.label(),
                                %error,
                                "failed to pull video sample"
                            );
                        }
                    }

                    Ok(gstreamer::FlowSuccess::Ok)
                }
            })
            .build(),
    );

    if let Err(error) = pipeline.set_state(gstreamer::State::Playing) {
        let _ = pipeline.set_state(gstreamer::State::Null);
        return Err(anyhow::anyhow!(
            "failed to start GStreamer pipeline: {error}"
        ));
    }

    let watcher = watch_bus(
        handle,
        events,
        channel,
        &pipeline,
        generation,
        retry,
        watcher_client,
    );

    Ok((pipeline, watcher))
}

fn pipeline_description(source: &VideoSourceConfig) -> anyhow::Result<String> {
    let url = source.url.trim();
    let input = rtsp_url(url).map_or_else(
        || {
            parse_udp_url(url)
                .map(|(host, port)| {
                    let address = host
                        .as_deref()
                        .map(|host| format!("address=\"{}\" ", escape_location(host)))
                        .unwrap_or_default();
                    format!(
                        "udpsrc {address}port={port} reuse=true \
                         caps=\"application/x-rtp,media=(string)video,\
                         encoding-name=(string){},clock-rate=(int)90000\" ! \
                         rtpjitterbuffer latency=200 ! decodebin",
                        encoding_name(source.codec)
                    )
                })
                .ok_or_else(|| {
                    anyhow::anyhow!("unsupported video URL; expected rtsp:// or udp://host:port")
                })
        },
        |location| {
            Ok(format!(
                "rtspsrc location=\"{}\" latency=200 ! decodebin",
                escape_location(location)
            ))
        },
    )?;

    Ok(format!(
        "{input} ! queue max-size-buffers=2 leaky=downstream ! \
         videoconvert ! videoscale add-borders=true ! videorate ! \
         video/x-raw,format=RGB,width={VIDEO_WIDTH},height={VIDEO_HEIGHT},framerate={VIDEO_FPS}/1 ! \
         jpegenc quality={JPEG_QUALITY} ! \
         appsink name=sink max-buffers=1 drop=true sync=false emit-signals=true"
    ))
}

fn rtsp_url(url: &str) -> Option<&str> {
    let (scheme, _) = url.split_once("://")?;

    scheme.eq_ignore_ascii_case("rtsp").then_some(url)
}

fn encoding_name(codec: VideoCodec) -> &'static str {
    match codec {
        VideoCodec::H264 => "H264",
        VideoCodec::H265 => "H265",
    }
}

fn escape_location(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn parse_udp_url(url: &str) -> Option<(Option<String>, u16)> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;

    if !scheme.eq_ignore_ascii_case("udp") {
        return None;
    }

    let authority = rest.split('/').next().unwrap_or(rest);

    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, port) = rest.split_once("]:")?;
        (host.to_owned(), port)
    } else {
        let (host, port) = authority.rsplit_once(':')?;
        (host.to_owned(), port)
    };
    let port = port.parse::<u16>().ok()?;
    let host = host.trim();

    if host.is_empty() || host == "0.0.0.0" || host == "*" {
        Some((None, port))
    } else {
        Some((Some(host.to_owned()), port))
    }
}

fn frame_from_sample(channel: VideoChannel, sample: &gstreamer::Sample) -> Option<VideoFrame> {
    let buffer = sample.buffer()?;
    let mapped = buffer.map_readable().ok()?;
    let bytes = mapped.as_slice();

    if bytes.is_empty() || bytes.len() > MAX_FRAME_BYTES {
        return None;
    }

    Some(VideoFrame {
        channel,
        data_url: format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)).into(),
        width: u32::try_from(VIDEO_WIDTH).unwrap_or(0),
        height: u32::try_from(VIDEO_HEIGHT).unwrap_or(0),
    })
}

fn redact_credentials(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(position) = rest.find("://") {
        let (prefix, tail) = rest.split_at(position + 3);
        output.push_str(prefix);

        let authority_end = tail.find(['/', '?', '#']).unwrap_or(tail.len());

        if let Some(at) = tail[..authority_end].find('@') {
            let (_userinfo, suffix) = tail.split_at(at);
            output.push_str("***");
            rest = suffix;
            continue;
        }

        rest = tail;
    }

    output.push_str(rest);
    output
}

#[allow(clippy::too_many_arguments)]
fn watch_bus(
    handle: &Handle,
    events: mpsc::Sender<Event>,
    channel: VideoChannel,
    pipeline: &gstreamer::Pipeline,
    generation: u64,
    retry: bool,
    client: Weak<VideoClient>,
) -> Option<JoinHandle<()>> {
    let bus = pipeline.bus()?;
    let mut stream = bus.stream();
    let handle = handle.clone();
    let task_handle = handle.clone();

    Some(handle.spawn(async move {
        while let Some(message) = stream.next().await {
            match message.view() {
                gstreamer::MessageView::Error(error) => {
                    let detail = error
                        .debug()
                        .map_or_else(String::new, |debug| format!(" ({debug})"));
                    let text = redact_credentials(&format!("{}{detail}", error.error()));
                    warn!(channel = channel.label(), "{text}");
                    let _ = events
                        .send(Event::VideoError {
                            channel,
                            error: text,
                        })
                        .await;
                    retry_pipeline(&task_handle, channel, generation, retry, &client);
                    break;
                }
                gstreamer::MessageView::Eos(_) => {
                    let _ = events
                        .send(Event::VideoError {
                            channel,
                            error: "Video stream ended".to_owned(),
                        })
                        .await;
                    retry_pipeline(&task_handle, channel, generation, retry, &client);
                    break;
                }
                _ => {}
            }
        }
    }))
}

fn retry_pipeline(
    handle: &Handle,
    channel: VideoChannel,
    generation: u64,
    retry: bool,
    client: &Weak<VideoClient>,
) {
    let Some(client) = client.upgrade() else {
        return;
    };

    if !retry {
        client.teardown_if_current(channel, generation);
        return;
    }
    handle.clone().spawn(async move {
        time::sleep(RETRY_DELAY).await;
        client.restart_after_error(channel, generation);
    });
}

fn send_error(events: &mpsc::Sender<Event>, channel: VideoChannel, error: String) {
    // Errors are low-rate and must not be dropped when the queue is busy.
    if let Err(send_error) = events.blocking_send(Event::VideoError { channel, error }) {
        debug!(%send_error, "failed to send video error");
    }
}

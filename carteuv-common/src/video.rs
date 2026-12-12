//! `GStreamer` video capture for the left-hand video panel.
//!
//! Each configured source is turned into a small JPEG appsink feed. Frames are
//! converted to data URLs and sent through the shell event channel, so the UI
//! stays renderer-agnostic (the same images work in the native and webview
//! builds).
//!
//! Sources are RTSP or UDP/RTP streams carrying H.264 or H.265. Configure them
//! with `CARTEUV_VIDEO_URL` and `CARTEUV_VIDEO_URL_2`; UDP streams use
//! `CARTEUV_VIDEO_CODEC` / `CARTEUV_VIDEO_CODEC_2` to select `h264` (default)
//! or `h265`.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use carteuv_core::{Event, VideoChannel, VideoFrame};
use futures::StreamExt;
use gstreamer::{glib::object::Cast, prelude::*};
use gstreamer_app::{AppSink, AppSinkCallbacks};
use tokio::{runtime::Handle, sync::mpsc};
use tracing::{debug, info, warn};

const VIDEO_WIDTH: i32 = 480;
const VIDEO_HEIGHT: i32 = 270;
const VIDEO_FPS: i32 = 12;
const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const JPEG_QUALITY: i32 = 70;

#[derive(Debug, Clone, Copy)]
enum VideoCodec {
    H264,
    H265,
}

impl VideoCodec {
    fn parse(variable: &str) -> Self {
        match std::env::var(variable)
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "h265" | "hevc" => Self::H265,
            _ => Self::H264,
        }
    }

    fn encoding_name(self) -> &'static str {
        match self {
            Self::H264 => "H264",
            Self::H265 => "H265",
        }
    }
}

#[derive(Debug, Clone)]
enum VideoSource {
    Rtsp(String),
    Udp {
        host: Option<String>,
        port: u16,
        codec: VideoCodec,
    },
}

/// Owns the running `GStreamer` pipelines for the lifetime of the shell.
pub struct VideoClient {
    pipelines: Vec<gstreamer::Pipeline>,
}

impl VideoClient {
    /// Start the configured video feeds.
    ///
    /// `CARTEUV_VIDEO_URL` configures the first feed and
    /// `CARTEUV_VIDEO_URL_2` the second. Supported values are
    /// `rtsp://…` and `udp://host:port`. UDP feeds are decoded as RTP and use
    /// `CARTEUV_VIDEO_CODEC` / `CARTEUV_VIDEO_CODEC_2` (`h264` or `h265`).
    #[must_use]
    pub fn start(events: &mpsc::Sender<Event>, handle: &Handle) -> Self {
        if let Err(error) = gstreamer::init() {
            let message = format!("failed to initialise GStreamer: {error}");
            warn!("{message}");
            send_error(events, VideoChannel::One, message.clone());
            send_error(events, VideoChannel::Two, message);
            return Self {
                pipelines: Vec::new(),
            };
        }

        let sources = [
            (
                VideoChannel::One,
                video_source("CARTEUV_VIDEO_URL", "CARTEUV_VIDEO_CODEC"),
            ),
            (
                VideoChannel::Two,
                video_source("CARTEUV_VIDEO_URL_2", "CARTEUV_VIDEO_CODEC_2"),
            ),
        ];
        let mut pipelines = Vec::new();

        for (channel, source) in sources {
            let Some(source) = source else {
                send_error(events, channel, "No GStreamer source configured".to_owned());
                continue;
            };

            match start_pipeline(events.clone(), handle, channel, &source) {
                Ok(pipeline) => pipelines.push(pipeline),
                Err(error) => {
                    warn!(channel = channel.label(), %error, "failed to start GStreamer video");
                    send_error(events, channel, error.to_string());
                }
            }
        }

        Self { pipelines }
    }
}

impl Drop for VideoClient {
    fn drop(&mut self) {
        for pipeline in &self.pipelines {
            let _ = pipeline.set_state(gstreamer::State::Null);
        }
    }
}

fn video_source(url_variable: &str, codec_variable: &str) -> Option<VideoSource> {
    let url = std::env::var(url_variable).ok()?;
    let url = url.trim();

    if url.is_empty() || url.eq_ignore_ascii_case("none") || url.eq_ignore_ascii_case("off") {
        return None;
    }

    if url.starts_with("rtsp://") {
        return Some(VideoSource::Rtsp(url.to_owned()));
    }

    if let Some((host, port)) = parse_udp_url(url) {
        return Some(VideoSource::Udp {
            host,
            port,
            codec: VideoCodec::parse(codec_variable),
        });
    }

    warn!(url, "unsupported video URL; expected rtsp:// or udp://");
    None
}

fn parse_udp_url(url: &str) -> Option<(Option<String>, u16)> {
    let authority = url.strip_prefix("udp://")?;
    let authority = authority.split('/').next().unwrap_or(authority);
    let (host, port) = authority.rsplit_once(':')?;
    let port = port.parse::<u16>().ok()?;
    let host = host.trim();
    let host = if host.is_empty() || host == "0.0.0.0" || host == "*" {
        None
    } else {
        Some(host.to_owned())
    };

    Some((host, port))
}

fn start_pipeline(
    events: mpsc::Sender<Event>,
    handle: &Handle,
    channel: VideoChannel,
    source: &VideoSource,
) -> anyhow::Result<gstreamer::Pipeline> {
    let pipeline_description = pipeline_description(source);

    info!(
        channel = channel.label(),
        pipeline = %pipeline_description,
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

    appsink.set_callbacks(
        AppSinkCallbacks::builder()
            .new_sample({
                let events = events.clone();
                move |appsink| {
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

    watch_bus(handle, events, channel, &pipeline);

    Ok(pipeline)
}

fn pipeline_description(source: &VideoSource) -> String {
    let input = match source {
        VideoSource::Rtsp(location) => {
            format!(
                "rtspsrc location=\"{}\" latency=200 ! decodebin",
                location.replace('"', "\\\"")
            )
        }
        VideoSource::Udp { host, port, codec } => {
            let address = host
                .as_deref()
                .map(|host| format!("address={host} "))
                .unwrap_or_default();
            format!(
                "udpsrc {address}port={port} reuse=true \
                 caps=\"application/x-rtp,media=(string)video,\
                 encoding-name=(string){},clock-rate=(int)90000\" ! \
                 rtpjitterbuffer latency=200 ! decodebin",
                codec.encoding_name()
            )
        }
    };

    format!(
        "{input} ! queue max-size-buffers=2 leaky=downstream ! \
         videoconvert ! videoscale add-borders=true ! videorate ! \
         video/x-raw,format=RGB,width={VIDEO_WIDTH},height={VIDEO_HEIGHT},framerate={VIDEO_FPS}/1 ! \
         jpegenc quality={JPEG_QUALITY} ! \
         appsink name=sink max-buffers=1 drop=true sync=false emit-signals=true"
    )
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

fn watch_bus(
    handle: &Handle,
    events: mpsc::Sender<Event>,
    channel: VideoChannel,
    pipeline: &gstreamer::Pipeline,
) {
    let Some(bus) = pipeline.bus() else {
        return;
    };
    let mut stream = bus.stream();

    handle.spawn(async move {
        while let Some(message) = stream.next().await {
            match message.view() {
                gstreamer::MessageView::Error(error) => {
                    let detail = error
                        .debug()
                        .map_or_else(String::new, |debug| format!(" ({debug})"));
                    let text = format!("{}{detail}", error.error());
                    warn!(channel = channel.label(), "{text}");
                    let _ = events
                        .send(Event::VideoError {
                            channel,
                            error: text,
                        })
                        .await;
                }
                gstreamer::MessageView::Eos(_) => {
                    let _ = events
                        .send(Event::VideoError {
                            channel,
                            error: "Video stream ended".to_owned(),
                        })
                        .await;
                }
                _ => {}
            }
        }
    });
}

fn send_error(events: &mpsc::Sender<Event>, channel: VideoChannel, error: String) {
    if let Err(send_error) = events.try_send(Event::VideoError { channel, error }) {
        debug!(%send_error, "failed to send video error");
    }
}

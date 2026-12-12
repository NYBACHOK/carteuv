use std::sync::Arc;

use carteuv_common::Shell;
use carteuv_core::{Event, UiEvent, VideoChannel, VideoPaneView, ViewModel};
use dioxus::prelude::*;

#[component]
pub fn VideoPanel(vm: Arc<ViewModel>) -> Element {
    let shell = use_context::<Shell>();
    let video = &vm.video;
    let split = video.split;
    let split_label = if split { "ONE" } else { "SPLIT" };
    let split_title = if split {
        "Collapse to a single video pane"
    } else {
        "Split between two video panes"
    };

    rsx! {
        aside { class: "video-panel",
            div { class: "video-content",
                if split {
                    {video_pane(&video.top, "split-top")}
                    {video_pane(&video.bottom, "split-bottom")}
                } else {
                    {video_pane(&video.top, "single")}
                }
            }

            div { class: "bar right video-bar",
                div { class: "bar-group",
                    {channel_button(video.top.channel, VideoChannel::One, true, &shell)}
                    {channel_button(video.top.channel, VideoChannel::Two, true, &shell)}
                }

                div { class: "bar-group",
                    if split {
                        {channel_button(video.bottom.channel, VideoChannel::One, false, &shell)}
                        {channel_button(video.bottom.channel, VideoChannel::Two, false, &shell)}
                        div { class: "bar-divider" }
                    }
                    button {
                        class: "bar-btn split",
                        title: "{split_title}",
                        onclick: {
                            let shell = shell.clone();
                            move |_| shell.dispatch(Event::Ui(UiEvent::VideoToggleSplit))
                        },
                        "{split_label}"
                    }
                }
            }
        }
    }
}

fn video_pane(pane: &VideoPaneView, layout: &str) -> Element {
    let title = pane.channel.label();
    let resolution = match (pane.width, pane.height) {
        (Some(width), Some(height)) => format!("{width}×{height}"),
        _ => String::new(),
    };

    rsx! {
        div { class: "pane video-pane {layout}",
            div { class: "pane-header",
                span { class: "pane-title", "{title}" }
                if !resolution.is_empty() {
                    span { class: "count", "{resolution}" }
                }
            }
            div { class: "video-body",
                if let Some(data) = &pane.frame {
                    img {
                        class: "video-frame",
                        src: "{data}",
                        alt: "{title}",
                    }
                }
                if let Some(error) = &pane.error {
                    div { class: "video-placeholder error", "{error}" }
                } else if pane.frame.is_none() {
                    div { class: "video-placeholder", "Waiting for video…" }
                }
            }
        }
    }
}

fn channel_button(
    active_channel: VideoChannel,
    channel: VideoChannel,
    top: bool,
    shell: &Shell,
) -> Element {
    let shell = shell.clone();
    let active = channel == active_channel;
    let event = if top {
        UiEvent::VideoSelectTop(channel)
    } else {
        UiEvent::VideoSelectBottom(channel)
    };
    let title = if top {
        format!("Top pane: {}", channel.label())
    } else {
        format!("Bottom pane: {}", channel.label())
    };

    rsx! {
        button {
            class: if active { "bar-btn active" } else { "bar-btn" },
            title: "{title}",
            onclick: move |_| shell.dispatch(Event::Ui(event.clone())),
            "{channel.short_label()}"
        }
    }
}

use std::sync::Arc;

use carteuv_common_shell::Shell;
use carteuv_core::{Event, UiEvent, VideoChannel, VideoPaneView, ViewModel};
use dioxus::prelude::*;

use carteuv_ui_icons as icons;

#[component]
pub fn VideoPanel(vm: Arc<ViewModel>) -> Element {
    let shell = use_context::<Shell>();
    let video = &vm.video;
    let editing = &video.cameras[video.editing.index()];
    let running = video
        .cameras
        .iter()
        .filter(|camera| camera.running)
        .collect::<Vec<_>>();
    let mut url = use_signal(|| editing.source_url.clone());
    let editing_channel = editing.channel;
    let source_url = editing.source_url.clone();

    use_effect(use_reactive(
        (&editing_channel, &source_url),
        move |(_, source)| {
            url.set(source);
        },
    ));

    rsx! {
        aside { class: "video-panel",
            div { class: "pane video-pane single",
                div { class: "pane-header",
                    span { class: "pane-title", "VIDEO" }
                    div { class: "channel-switch",
                        for channel in VideoChannel::ALL {
                            {channel_button(video.editing, channel, &shell)}
                        }
                    }
                    span { class: "count", "{editing.channel.label()}" }
                }

                div { class: "video-source",
                    input {
                        class: "input video-url",
                        r#type: "text",
                        value: "{url}",
                        placeholder: "rtsp://127.0.0.1:8554/cam1",
                        spellcheck: "false",
                        oninput: move |event| url.set(event.value()),
                        onblur: {
                            let shell = shell.clone();
                            let channel = editing.channel;
                            let source_url = source_url.clone();
                            move |_| {
                                let value = url();
                                if value.trim().is_empty() {
                                    // Keep the field in sync with the source the
                                    // model will actually use.
                                    url.set(source_url.clone());
                                } else {
                                    shell.dispatch(Event::Ui(UiEvent::VideoSourceChanged {
                                        channel,
                                        url: value,
                                    }));
                                }
                            }
                        },
                    }
                    button {
                        class: "button compact",
                        title: "Switch between H.264 and H.265 for UDP sources",
                        onclick: {
                            let shell = shell.clone();
                            let channel = editing.channel;
                            move |_| shell.dispatch(Event::Ui(UiEvent::VideoCodecToggle(channel)))
                        },
                        "{editing.codec.label()}"
                    }
                    button {
                        class: "button compact primary",
                        disabled: url().trim().is_empty(),
                        title: if editing.running { "Restart this camera with the current source" } else { "Start this camera" },
                        onclick: {
                            let shell = shell.clone();
                            let channel = editing.channel;
                            move |_| {
                                let value = url();
                                shell.dispatch(Event::Ui(UiEvent::VideoSourceChanged {
                                    channel,
                                    url: value,
                                }));
                                shell.dispatch(Event::Ui(UiEvent::VideoStart(channel)));
                            }
                        },
                        if editing.running { "Restart" } else { "Start" }
                    }
                    if editing.running {
                        button {
                            class: "button compact danger",
                            onclick: {
                                let shell = shell.clone();
                                let channel = editing.channel;
                                move |_| shell.dispatch(Event::Ui(UiEvent::VideoStop(channel)))
                            },
                            "Stop"
                        }
                    }
                }

                if !editing.history.is_empty() {
                    div { class: "video-history",
                        span { class: "video-history-label", "Recent:" }
                        for entry in editing.history.iter() {
                            button {
                                class: "video-history-btn",
                                title: "{entry}",
                                onclick: {
                                    let shell = shell.clone();
                                    let channel = editing.channel;
                                    let entry = entry.clone();
                                    move |_| {
                                        url.set(entry.clone());
                                        shell.dispatch(Event::Ui(UiEvent::VideoSourceChanged {
                                            channel,
                                            url: entry.clone(),
                                        }));
                                    }
                                },
                                "{entry}"
                            }
                        }
                    }
                }

                div { class: "video-previews",
                    if running.is_empty() {
                        div { class: "video-placeholder",
                            "No camera running. Select a channel and press Start."
                        }
                    } else {
                        for camera in running {
                            {camera_preview(camera)}
                        }
                    }
                }
            }
        }
    }
}

fn camera_preview(camera: &VideoPaneView) -> Element {
    let resolution = match (camera.width, camera.height) {
        (Some(width), Some(height)) => format!("{width}×{height}"),
        _ => String::new(),
    };

    rsx! {
        div { class: "video-preview", key: "{camera.channel.label()}",
            div { class: "video-preview-header",
                span { "{camera.channel.label()}" }
                if !resolution.is_empty() {
                    span { class: "count", "{resolution}" }
                }
            }
            div { class: "video-body",
                if let Some(error) = &camera.error {
                    div { class: "video-placeholder error", "{error}" }
                } else if let Some(data) = &camera.frame {
                    img {
                        class: "video-frame",
                        src: "{data}",
                        alt: "{camera.channel.label()}",
                    }
                } else {
                    div { class: "video-placeholder", "Waiting for video…" }
                }
            }
        }
    }
}

fn channel_button(editing: VideoChannel, channel: VideoChannel, shell: &Shell) -> Element {
    let shell = shell.clone();
    let active = channel == editing;
    let title = format!("Edit {}", channel.label());

    rsx! {
        button {
            class: if active { "channel-btn active" } else { "channel-btn" },
            title: "{title}",
            onclick: move |_| {
                shell.dispatch(Event::Ui(UiEvent::VideoSelectChannel(channel)));
            },
            span { class: "channel-icon", dangerous_inner_html: icons::CAMERA }
            "{channel.short_label()}"
        }
    }
}

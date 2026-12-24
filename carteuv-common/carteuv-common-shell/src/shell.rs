//! Rust shell for the Crux core.
//!
//! Owns the runtime, the `MAVLink` transport, UDP autodetection, map tile
//! downloads and the forwarding fan-out. The UI only dispatches events and
//! subscribes to the latest view model.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use carteuv_core::{
    AppOptions, CarteuvApp, CommandAckKind, Event, UiEvent, VideoChannel, ViewModel,
};
use crux_core::Core;
use tokio::{
    runtime::{Builder, Handle, Runtime},
    sync::{
        mpsc::{self, error::TrySendError},
        watch,
    },
};

use carteuv_common_link::LinkManager;
use carteuv_common_scan::scan_ports;
use carteuv_common_storage::{ForwardHistory, OptionsStore, VideoHistory};
use carteuv_common_tiles::TileClient;
#[cfg(feature = "video")]
use carteuv_common_video::VideoClient;

const EVENT_QUEUE_CAPACITY: usize = 4096;
const PARAM_STATUS_TTL: std::time::Duration = std::time::Duration::from_secs(2);
const COMMAND_ACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

#[derive(Clone)]
pub struct Shell {
    events: mpsc::Sender<Event>,
    views: watch::Receiver<Arc<ViewModel>>,
    _runtime: Arc<Runtime>,
}

impl Shell {
    /// Create the shell and start its background event loop.
    ///
    /// This opens the tile cache, history and options fjall databases, so it may
    /// block on disk I/O; call it before starting the UI event loop.
    ///
    /// # Panics
    ///
    /// Panics if the Tokio runtime for the shell cannot be created.
    #[must_use]
    pub fn new() -> Self {
        let runtime = Builder::new_multi_thread()
            .thread_name("carteuv-shell")
            .enable_all()
            .build()
            .expect("failed to start CarteUV shell runtime");
        let handle = runtime.handle().clone();

        let (event_tx, mut event_rx) = mpsc::channel::<Event>(EVENT_QUEUE_CAPACITY);
        let (view_tx, view_rx) = watch::channel(Arc::new(ViewModel::default()));
        let history = match VideoHistory::open() {
            Ok(history) => Some(Arc::new(history)),
            Err(error) => {
                tracing::warn!(error = ?error, "video history is unavailable");
                None
            }
        };
        let forward_history = match ForwardHistory::open() {
            Ok(history) => Some(Arc::new(history)),
            Err(error) => {
                tracing::warn!(error = ?error, "forwarding history is unavailable");
                None
            }
        };
        let options = match OptionsStore::open() {
            Ok(options) => Some(Arc::new(options)),
            Err(error) => {
                tracing::warn!(error = ?error, "application options are unavailable");
                None
            }
        };

        if let Some(history) = &history {
            for channel in VideoChannel::ALL {
                let entries = history.load(channel);
                let _ = event_tx.try_send(Event::VideoHistory { channel, entries });
            }
        }

        if let Some(history) = &forward_history {
            let entries = history.load();
            let _ = event_tx.try_send(Event::ForwardHistory(entries));
        }

        if let Some(options) = &options
            && let Some(font_size) = options.font_size()
        {
            let _ = event_tx.try_send(Event::OptionsLoaded(AppOptions { font_size }));
        }

        let forward_history_writer =
            spawn_forward_history_worker(forward_history.as_ref(), event_tx.clone(), &handle);
        let options_writer = spawn_options_worker(options.as_ref(), &handle);

        let runner = EffectRunner {
            core: Arc::new(Core::<CarteuvApp>::new()),
            views: view_tx,
            generation: Arc::new(AtomicU64::new(0)),
            events: event_tx.clone(),
            handle: handle.clone(),
            history,
            forward_history: forward_history_writer,
            options: options_writer,
            link: LinkManager::new(event_tx.clone(), handle.clone()),
            tiles: TileClient::new(event_tx.clone(), handle.clone()),
            #[cfg(feature = "video")]
            video: VideoClient::start(&event_tx, &handle),
        };

        runner.publish();

        let loop_runner = runner.clone();
        let loop_handle = runtime.spawn(async move {
            while let Some(event) = event_rx.recv().await {
                loop_runner.dispatch(event);
            }
        });

        runtime.spawn(async move {
            match loop_handle.await {
                Ok(()) => tracing::debug!("CarteUV shell event loop stopped"),
                Err(error) => {
                    tracing::error!(error = ?error, "CarteUV shell event loop terminated");
                }
            }
        });

        let connection = std::env::var_os("CARTEUV_CONNECTION")
            .map(|value| value.to_string_lossy().trim().to_owned())
            .filter(|value| !value.is_empty());

        if let Some(connection) = &connection {
            let _ = event_tx.try_send(Event::Ui(UiEvent::ConnectionInputChanged(
                connection.clone(),
            )));
        }

        let auto_scan = connection.is_none() && std::env::var_os("CARTEUV_NO_AUTOSCAN").is_none();
        let _ = event_tx.try_send(Event::Init { auto_scan });

        if connection.is_some() {
            let _ = event_tx.try_send(Event::Ui(UiEvent::ConnectToggle));
        }

        Self {
            events: event_tx,
            views: view_rx,
            _runtime: Arc::new(runtime),
        }
    }

    pub fn dispatch(&self, event: Event) {
        let user_command = matches!(event, Event::Ui(_));

        match self.events.try_send(event) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                if user_command {
                    tracing::warn!("CarteUV shell event queue is full; dropping a UI command");
                } else {
                    tracing::debug!("CarteUV shell event queue is full; dropping UI event");
                }
            }
            Err(TrySendError::Closed(_)) => {
                tracing::warn!("CarteUV shell event loop has stopped");
            }
        }
    }

    #[must_use]
    pub fn current_view(&self) -> Arc<ViewModel> {
        self.views.borrow().clone()
    }

    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<Arc<ViewModel>> {
        self.views.clone()
    }
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

fn spawn_forward_history_worker(
    history: Option<&Arc<ForwardHistory>>,
    events: mpsc::Sender<Event>,
    handle: &Handle,
) -> Option<mpsc::UnboundedSender<String>> {
    let history = Arc::clone(history?);
    let (sender, mut receiver) = mpsc::unbounded_channel::<String>();

    handle.spawn_blocking(move || {
        while let Some(target) = receiver.blocking_recv() {
            match history.record(&target) {
                Ok(entries) => {
                    if let Err(error) = events.try_send(Event::ForwardHistory(entries)) {
                        tracing::debug!(
                            error = ?error,
                            "failed to deliver forwarding history to shell"
                        );
                    }
                }
                Err(error) => {
                    tracing::warn!(error = ?error, "failed to record forwarding history");
                }
            }
        }
    });

    Some(sender)
}

fn spawn_options_worker(
    options: Option<&Arc<OptionsStore>>,
    handle: &Handle,
) -> Option<mpsc::UnboundedSender<f32>> {
    let options = Arc::clone(options?);
    let (sender, mut receiver) = mpsc::unbounded_channel::<f32>();

    handle.spawn_blocking(move || {
        while let Some(font_size) = receiver.blocking_recv() {
            if let Err(error) = options.set_font_size(font_size) {
                tracing::warn!(error = ?error, "failed to save application options");
            }
        }
    });

    Some(sender)
}

#[derive(Clone)]
struct EffectRunner {
    core: Arc<Core<CarteuvApp>>,
    views: watch::Sender<Arc<ViewModel>>,
    generation: Arc<AtomicU64>,
    events: mpsc::Sender<Event>,
    handle: Handle,
    history: Option<Arc<VideoHistory>>,
    forward_history: Option<mpsc::UnboundedSender<String>>,
    options: Option<mpsc::UnboundedSender<f32>>,
    link: LinkManager,
    tiles: TileClient,
    #[cfg(feature = "video")]
    video: Arc<VideoClient>,
}

impl EffectRunner {
    fn dispatch(&self, event: Event) {
        let effects = self.core.process_event(event);
        self.handle_effects(effects);
        self.publish();
    }

    fn publish(&self) {
        let mut view = self.core.view();
        view.generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.views.send(Arc::new(view));
    }

    #[allow(clippy::too_many_lines)]
    fn handle_effects(&self, effects: Vec<carteuv_core::Effect>) {
        use carteuv_core::Effect;

        for effect in effects {
            match effect {
                Effect::Render(_) => {}
                Effect::Scan(_) => {
                    let events = self.events.clone();
                    self.handle.spawn(async move {
                        let result = scan_ports().await;
                        let _ = events.send(Event::ScanFinished(result)).await;
                    });
                }
                Effect::Connect(request) => {
                    let runner = self.clone();
                    self.handle.spawn(async move {
                        runner.link.connect(request.operation.url).await;
                    });
                }
                Effect::Disconnect(_) => {
                    let runner = self.clone();
                    self.handle.spawn(async move {
                        runner.link.disconnect().await;
                    });
                }
                Effect::SetForwarding(request) => {
                    let runner = self.clone();
                    self.handle.spawn(async move {
                        runner.link.set_forwarding(request.operation.targets).await;
                    });
                }
                Effect::RecordForwardHistory(request) => {
                    if let Some(writer) = &self.forward_history
                        && let Err(error) = writer.send(request.operation.target)
                    {
                        tracing::warn!(error = ?error, "failed to queue forwarding history update");
                    }
                }
                Effect::SaveOptions(request) => {
                    if let Some(writer) = &self.options
                        && let Err(error) = writer.send(request.operation.options.font_size)
                    {
                        tracing::warn!(error = ?error, "failed to queue application options update");
                    }
                }
                Effect::RequestParams(_) => {
                    let runner = self.clone();
                    self.handle.spawn(async move {
                        runner.link.request_params().await;
                    });
                }
                Effect::SetParam(request) => {
                    let runner = self.clone();
                    let events = self.events.clone();
                    let operation = request.operation;
                    self.handle.spawn(async move {
                        let confirmed = runner
                            .link
                            .set_param(&operation.name, operation.value, &operation.value_type)
                            .await;

                        if !confirmed {
                            let _ = events
                                .send(Event::ParamWriteTimeout {
                                    name: operation.name.clone(),
                                    request_id: operation.request_id,
                                })
                                .await;
                        }

                        tokio::time::sleep(PARAM_STATUS_TTL).await;
                        let _ = events
                            .send(Event::ParamWriteSettled {
                                name: operation.name,
                                request_id: operation.request_id,
                            })
                            .await;
                    });
                }
                Effect::ArmDisarm(request) => {
                    let runner = self.clone();
                    let events = self.events.clone();
                    let operation = request.operation;
                    self.handle.spawn(async move {
                        runner
                            .link
                            .set_armed(operation.arm, operation.request_id)
                            .await;
                        tokio::time::sleep(COMMAND_ACK_TIMEOUT).await;
                        let _ = events
                            .send(Event::CommandAckTimeout {
                                kind: CommandAckKind::ArmDisarm,
                                request_id: operation.request_id,
                            })
                            .await;
                    });
                }
                Effect::SetMode(request) => {
                    let runner = self.clone();
                    let events = self.events.clone();
                    let operation = request.operation;
                    self.handle.spawn(async move {
                        runner
                            .link
                            .set_mode(operation.mode, operation.request_id)
                            .await;
                        tokio::time::sleep(COMMAND_ACK_TIMEOUT).await;
                        let _ = events
                            .send(Event::CommandAckTimeout {
                                kind: CommandAckKind::SetMode,
                                request_id: operation.request_id,
                            })
                            .await;
                    });
                }
                Effect::FetchTiles(request) => {
                    self.tiles.fetch(request.operation.tiles);
                }
                Effect::Video(request) => {
                    let channel = request.operation.channel;
                    let source = request.operation.source;

                    if let Some(history) = &self.history {
                        let history = Arc::clone(history);
                        let events = self.events.clone();
                        let url = source.url.clone();
                        self.handle.spawn_blocking(move || {
                            let entries = match history.record(channel, &url) {
                                Ok(entries) => entries,
                                Err(error) => {
                                    tracing::warn!(
                                        error = ?error,
                                        "failed to record video history"
                                    );
                                    return;
                                }
                            };

                            if let Err(error) =
                                events.try_send(Event::VideoHistory { channel, entries })
                            {
                                tracing::debug!(
                                    error = ?error,
                                    "failed to deliver video history to shell"
                                );
                            }
                        });
                    }

                    #[cfg(feature = "video")]
                    {
                        let video = Arc::clone(&self.video);
                        self.handle
                            .spawn_blocking(move || video.set_source(channel, &source));
                    }
                    #[cfg(not(feature = "video"))]
                    {
                        let _ = source;
                        let _ = self.events.try_send(Event::VideoError {
                            channel,
                            error: "this build has no video support".to_owned(),
                        });
                    }
                }
                Effect::VideoStop(request) => {
                    let channel = request.operation.channel;

                    #[cfg(feature = "video")]
                    {
                        let video = Arc::clone(&self.video);
                        self.handle.spawn_blocking(move || video.stop(channel));
                    }
                    #[cfg(not(feature = "video"))]
                    {
                        let _ = self.events.try_send(Event::VideoError {
                            channel,
                            error: "this build has no video support".to_owned(),
                        });
                    }
                }
            }
        }
    }
}

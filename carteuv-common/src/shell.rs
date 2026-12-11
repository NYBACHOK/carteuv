//! Rust shell for the Crux core.
//!
//! Owns the runtime, the `MAVLink` transport, UDP autodetection, map tile
//! downloads and the forwarding fan-out. The UI only dispatches events and
//! subscribes to the latest view model.

use std::sync::Arc;

use carteuv_core::{CarteuvApp, Event, ViewModel};
use crux_core::Core;
use tokio::{
    runtime::{Builder, Handle, Runtime},
    sync::{mpsc, watch},
};

use crate::{link::LinkManager, scan::scan_ports, tiles::TileClient};

#[derive(Clone)]
pub struct Shell {
    events: mpsc::UnboundedSender<Event>,
    views: watch::Receiver<ViewModel>,
    _runtime: Arc<Runtime>,
}

impl Shell {
    /// Create the shell and start its background event loop.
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

        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<Event>();
        let (view_tx, view_rx) = watch::channel(ViewModel::default());

        let runner = EffectRunner {
            core: Arc::new(Core::<CarteuvApp>::new()),
            views: view_tx,
            handle: handle.clone(),
            link: LinkManager::new(event_tx.clone(), handle.clone()),
            tiles: TileClient::new(event_tx.clone(), handle),
        };

        runner.publish();

        let loop_runner = runner.clone();
        runtime.spawn(async move {
            while let Some(event) = event_rx.recv().await {
                loop_runner.dispatch(event);
            }
        });

        let _ = event_tx.send(Event::Init);

        Self {
            events: event_tx,
            views: view_rx,
            _runtime: Arc::new(runtime),
        }
    }

    pub fn dispatch(&self, event: Event) {
        if self.events.send(event).is_err() {
            tracing::warn!("CarteUV shell event loop has stopped");
        }
    }

    #[must_use]
    pub fn current_view(&self) -> ViewModel {
        self.views.borrow().clone()
    }

    #[must_use]
    pub fn subscribe(&self) -> watch::Receiver<ViewModel> {
        self.views.clone()
    }
}

impl Default for Shell {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
struct EffectRunner {
    core: Arc<Core<CarteuvApp>>,
    views: watch::Sender<ViewModel>,
    handle: Handle,
    link: LinkManager,
    tiles: TileClient,
}

impl EffectRunner {
    fn dispatch(&self, event: Event) {
        let effects = self.core.process_event(event);
        self.handle_effects(effects);
        self.publish();
    }

    fn publish(&self) {
        let _ = self.views.send(self.core.view());
    }

    fn handle_effects(&self, effects: Vec<carteuv_core::Effect>) {
        use carteuv_core::Effect;

        for effect in effects {
            match effect {
                Effect::Render(_) => {}
                Effect::Scan(mut request) => {
                    let runner = self.clone();
                    self.handle.spawn(async move {
                        let result = scan_ports().await;
                        match runner.core.resolve(&mut request, result) {
                            Ok(effects) => runner.handle_effects(effects),
                            Err(error) => tracing::error!(error = ?error, "scan resolve failed"),
                        }
                        runner.publish();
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
                Effect::RequestParams(_) => {
                    let runner = self.clone();
                    self.handle.spawn(async move {
                        runner.link.request_params().await;
                    });
                }
                Effect::FetchTiles(request) => {
                    self.tiles.fetch(request.operation.tiles);
                }
            }
        }
    }
}

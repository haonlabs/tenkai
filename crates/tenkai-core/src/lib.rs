// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! Tenkai's app logic, independent of the UI host (Tauri today, GPUI later).

#[macro_use]
pub mod journal;
pub mod api;
pub mod carry;
pub mod event;
pub mod host;
pub mod kvm;
pub mod network;
pub mod platform;
pub mod settings;
pub mod state;

pub use api::session::{last_crossing, PROBE};
pub use event::Event;
pub use host::{Host, Prompt};
pub use state::{portal_label, SharedState, State, BAND, DRIVER_UPS, DRIVING, MAIN_WINDOW, PORTS};

use crate::{
    network::{
        discovery::DeviceInfo,
        secure::Tls,
    },
    platform::SpatialPlatformEngine,
};
use std::{
    future::Future,
    sync::{Arc, Mutex},
};
use tokio::{
    runtime::{Handle, Runtime},
    sync::{
        mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
        watch,
    },
};

/// The app logic with a UI host attached: owns the tokio runtime, the shared state and the one event
/// channel the UI drains. Every host (Tauri today, GPUI later) holds one `Arc<Core>` and either calls
/// its methods or sends them to [`Core::handle`].
pub struct Core {
    /// settings, peers and the live session; the host's own commands lock the same handle.
    pub state: SharedState,
    /// windows, tray and the domains not yet moved out of the host (C2b–C2d, C3).
    pub host: Arc<dyn Host>,
    pub(crate) tls: Arc<Tls>,
    /// this computer as discovery announces it (`controllable` follows the OS permission).
    pub(crate) me: watch::Sender<DeviceInfo>,
    pub(crate) engine: Arc<dyn SpatialPlatformEngine>,
    runtime: Runtime,
    events: UnboundedSender<Event>,
    events_rx: Mutex<Option<UnboundedReceiver<Event>>>,
}

impl Core {
    /// `me` is this computer's discovery announcement; the host keeps its receiver for discovery.
    pub fn new(host: Arc<dyn Host>, state: SharedState, me: watch::Sender<DeviceInfo>, tls: Arc<Tls>) -> Self {
        let (events, events_rx) = unbounded_channel();
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("tenkai").build().expect("tokio runtime");
        let engine: Arc<dyn SpatialPlatformEngine> = platform::engine().into();
        Self { state, host, tls, me, engine, runtime, events, events_rx: Mutex::new(Some(events_rx)) }
    }

    /// The event channel, once: the host drains it in one loop and fans it out to its windows.
    pub fn take_events(&self) -> Option<UnboundedReceiver<Event>> {
        self.events_rx.lock().unwrap().take()
    }

    /// Send one event to the UI. A closed channel (no UI yet, as in tests) is not an error.
    pub fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    pub fn engine(&self) -> Arc<dyn SpatialPlatformEngine> {
        self.engine.clone()
    }

    /// The Core runtime, for host code that needs a task next to Core's own.
    pub fn handle(&self) -> Handle {
        self.runtime.handle().clone()
    }

    pub fn spawn<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.runtime.spawn(future);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        network::discovery::{DeviceType, Peer},
        platform::{Edge, Portal, Rect},
        settings::Settings,
    };
    use std::{collections::HashMap, net::SocketAddr, path::PathBuf};

    /// Only the seams tests touch; the rest would panic if a test ever needed them.
    struct NoHost;
    impl Host for NoHost {
        fn screens(&self) -> Vec<Rect> {
            Vec::new()
        }
        fn open_overlay(&self, _: &str, _: Option<String>, _: Edge) -> Result<(), String> {
            Ok(())
        }
        fn place_overlay(&self, _: &str, _: &Portal) -> Result<(), String> {
            Ok(())
        }
        fn set_click_through(&self, _: &str, _: bool) {}
        fn hide_window(&self, _: &str) {}
        fn show_main(&self) {}
        fn refresh_tray(&self) {}
        fn ask_pair(&self, _: Peer, _: String) -> Prompt {
            Box::pin(async { kvm::PairAnswer::NoAnswer })
        }
        fn mirror_portal(&self, _: &str, _: Option<Edge>) -> bool {
            false
        }
        fn forget(&self, _: &str) {}
        fn allows_service(&self, _: kvm::Service, _: &str) -> bool {
            false
        }
        fn on_service(&self, _: kvm::Service, _: String, _: crate::network::secure::Stream) {}
        fn sync_clipboard(&self, _: SocketAddr, _: String) {}
        fn hand_off_drag(&self, _: SocketAddr, _: String) -> Option<u64> {
            None
        }
        fn hold_drag(&self, _: &str, _: u64) {}
    }

    fn harness() -> (Arc<Core>, tokio::sync::mpsc::UnboundedReceiver<Event>) {
        let state: SharedState = Arc::new(Mutex::new(State {
            settings: Settings::default(),
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: BAND.into(),
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: Vec::<PathBuf>::new(),
        }));
        let tls = Arc::new(Tls::new(&crate::network::secure::Identity::generate()));
        let me = DeviceInfo { alias: "test".into(), device_type: DeviceType::Desktop, os: "test".into(), fingerprint: tls.me.clone(), aspect_ratio: 1.0, telemetry_port: 1, transfer_port: 2, kvm_port: 3, proto: kvm::PROTOCOL, mac: None, controllable: true, text: true };
        let (me, _) = watch::channel(me);
        let core = Arc::new(Core::new(Arc::new(NoHost), state, me, tls));
        let events = core.take_events().expect("the channel is taken once");
        (core, events)
    }

    #[test]
    fn core_owns_the_state_and_drains_events_in_order() {
        let (core, mut events) = harness();
        core.emit(Event::Device);
        core.emit(Event::Lock(true));
        core.emit(Event::Notify { title: "Tenkai".into(), body: "x".into() });
        assert!(matches!(events.try_recv(), Ok(Event::Device)));
        assert!(matches!(events.try_recv(), Ok(Event::Lock(true))));
        assert!(matches!(events.try_recv(), Ok(Event::Notify { .. })));
        assert!(events.try_recv().is_err(), "nothing else queued");
        assert!(core.take_events().is_none(), "the receiver is handed out once");
    }
}


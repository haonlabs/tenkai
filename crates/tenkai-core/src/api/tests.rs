// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! What moved into `Core` in C2b: pairing, portals and the device snapshot.

use crate::{
    event::Event,
    host::Host,
    kvm,
    network::{
        discovery::{DeviceInfo, DeviceType},
        secure::{Identity, Tls},
    },
    platform::{Edge, Portal, Rect},
    portal_label,
    settings::{PairedDevice, Settings},
    state::{SharedState, State, BAND},
    Core,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

/// A host that records the windows it closes and answers one screen the size of a laptop.
#[derive(Default)]
struct FakeHost {
    closed: Mutex<Vec<String>>,
}

impl Host for FakeHost {
    fn screens(&self) -> Vec<Rect> {
        vec![Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0,
        }]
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
    fn close_window(&self, label: &str) {
        self.closed.lock().unwrap().push(label.into());
    }
}

fn harness() -> (
    Arc<Core>,
    Arc<FakeHost>,
    tokio::sync::mpsc::UnboundedReceiver<Event>,
) {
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
    let tls = Arc::new(Tls::new(&Identity::generate()));
    let me = DeviceInfo {
        alias: "test".into(),
        device_type: DeviceType::Desktop,
        os: "test".into(),
        fingerprint: tls.me.clone(),
        aspect_ratio: 1.0,
        telemetry_port: 1,
        transfer_port: 2,
        kvm_port: 3,
        proto: kvm::PROTOCOL,
        mac: None,
        controllable: true,
        text: true,
    };
    let (me, _) = watch::channel(me);
    let host = Arc::new(FakeHost::default());
    let core = Arc::new(Core::new(host.clone(), state, me, tls));
    let events = core.take_events().expect("the channel is taken once");
    (core, host, events)
}

fn pair(core: &Core, fp: &str) {
    core.state.lock().unwrap().settings.pair(PairedDevice {
        fingerprint: fp.into(),
        alias: "other".into(),
    });
}

#[test]
fn mirror_portal_places_a_paired_device_and_takes_it_off() {
    let (core, _, mut events) = harness();
    pair(&core, "abcd");
    assert!(
        !core.mirror_portal("nope", Some(Edge::Left)),
        "an unpaired device never gets a portal"
    );

    assert!(
        core.mirror_portal("abcd", Some(Edge::Left)),
        "paired device goes on the free left edge"
    );
    let portal = core
        .state
        .lock()
        .unwrap()
        .settings
        .portals
        .get("abcd")
        .copied()
        .expect("portal saved");
    assert_eq!(portal.edge, Edge::Left);
    // its overlay is redrawn on the new edge, then the layout map follows
    assert!(matches!(events.try_recv(), Ok(Event::PortalEdge { .. })));
    assert!(matches!(events.try_recv(), Ok(Event::Device)));

    // the same edge again is a quiet no-op, not a second portal
    assert!(core.mirror_portal("abcd", Some(Edge::Left)));
    assert!(events.try_recv().is_err());

    assert!(
        core.mirror_portal("abcd", None),
        "None takes it off this computer's screens"
    );
    assert!(!core
        .state
        .lock()
        .unwrap()
        .settings
        .portals
        .contains_key("abcd"));
    assert!(matches!(events.try_recv(), Ok(Event::Device)));
}

#[test]
fn forget_drops_the_pairing_the_portal_and_its_overlay() {
    let (core, host, mut events) = harness();
    pair(&core, "abcd");
    core.state.lock().unwrap().settings.portals.insert(
        "abcd".into(),
        Portal {
            edge: Edge::Right,
            monitor: Rect {
                x: 0.0,
                y: 0.0,
                w: 1920.0,
                h: 1080.0,
            },
            start: 0.35,
            end: 0.65,
            reach: 120.0,
        },
    );

    core.forget("abcd");

    let s = core.state.lock().unwrap();
    assert!(!s.settings.is_paired("abcd"));
    assert!(!s.settings.portals.contains_key("abcd"));
    assert_eq!(*host.closed.lock().unwrap(), vec![portal_label("abcd")]);
    drop(s);
    assert!(matches!(events.try_recv(), Ok(Event::Paired)));
}

#[test]
fn answer_pair_releases_the_prompt_the_receiver_awaits() {
    let (core, _, _) = harness();
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    core.state.lock().unwrap().pending.insert(7, tx);

    core.answer_pair(7, true);

    assert_eq!(
        rx.try_recv(),
        Ok(true),
        "the user's answer reaches the waiting receiver"
    );
    assert!(
        core.state.lock().unwrap().pending.is_empty(),
        "and the prompt is gone"
    );
}

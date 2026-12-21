// Modified for Tenkai (2026).

//! What moved into `Core` in C2b: pairing, portals and the device snapshot.

use crate::{
    event::Event,
    host::Host,
    kvm,
    network::{
        discovery::{DeviceInfo, DeviceType, Peer},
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
        carry_press: None,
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
        available: true,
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
fn a_new_pairing_lands_on_the_full_right_edge() {
    let (core, _, _) = harness();
    pair(&core, "new");
    core.handle().block_on(core.place_new("new"));

    let portal = core
        .state
        .lock()
        .unwrap()
        .settings
        .portals
        .get("new")
        .copied()
        .expect("a newly paired device is placed");
    assert_eq!(portal.edge, Edge::Right);
    assert_eq!(
        portal.monitor,
        Rect {
            x: 0.0,
            y: 0.0,
            w: 1920.0,
            h: 1080.0
        }
    );
    assert!((portal.start - 150.0 / 1080.0).abs() < 1e-9);
    assert!((portal.end - (1.0 - 150.0 / 1080.0)).abs() < 1e-9);

    // re-pairing a device the user already placed never moves it
    let placed = Portal {
        edge: Edge::Left,
        start: 0.2,
        end: 0.4,
        ..portal
    };
    core.state
        .lock()
        .unwrap()
        .settings
        .portals
        .insert("new".into(), placed);
    core.handle().block_on(core.place_new("new"));
    assert_eq!(
        core.state.lock().unwrap().settings.portals.get("new"),
        Some(&placed)
    );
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

#[test]
fn an_accepted_pairing_replaces_the_same_computers_old_identity() {
    let (core, host, mut events) = harness();
    pair(&core, "old");
    {
        let mut s = core.state.lock().unwrap();
        // the record was learned under this name, with this machine's hardware address
        s.settings.paired[0].alias = "MacBook".into();
        s.settings
            .macs
            .insert("old".into(), "aa:bb:cc:dd:ee:01".into());
        s.settings.portals.insert(
            "old".into(),
            Portal {
                edge: Edge::Left,
                monitor: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 1920.0,
                    h: 1080.0,
                },
                start: 0.0,
                end: 1.0,
                reach: 120.0,
            },
        );
    }

    // the other computer was reinstalled: a new certificate, the same name and hardware, an explicit accept
    core.paired("new", "MacBook", Some("aa:bb:cc:dd:ee:01"));

    let s = core.state.lock().unwrap();
    assert!(!s.settings.is_paired("old"), "the stale record is gone");
    assert!(s.settings.is_paired("new"), "the new identity is paired");
    assert!(
        !s.settings.portals.contains_key("old"),
        "its portal went with it"
    );
    assert_eq!(
        s.settings.macs.get("new").map(String::as_str),
        Some("aa:bb:cc:dd:ee:01")
    );
    drop(s);
    assert_eq!(*host.closed.lock().unwrap(), vec![portal_label("old")]);
    assert!(matches!(events.try_recv(), Ok(Event::Paired)));
}

#[test]
fn a_live_peer_on_the_same_address_keeps_both_records() {
    let (core, _, _) = harness();
    pair(&core, "old");
    {
        let mut s = core.state.lock().unwrap();
        s.settings.paired[0].alias = "MacBook".into();
        s.settings
            .macs
            .insert("old".into(), "aa:bb:cc:dd:ee:02".into());
        // another computer is heard on that address right now (spoofed or a genuine clash)
        s.peers.insert(
            "live".into(),
            Peer {
                info: DeviceInfo {
                    alias: "MacBook".into(),
                    device_type: DeviceType::Desktop,
                    os: "macos".into(),
                    fingerprint: "live".into(),
                    aspect_ratio: 1.0,
                    telemetry_port: 1,
                    transfer_port: 2,
                    kvm_port: 3,
                    proto: kvm::PROTOCOL,
                    mac: Some("aa:bb:cc:dd:ee:02".into()),
                    controllable: true,
                    available: true,
                    text: true,
                },
                addr: "192.168.1.9".parse().unwrap(),
                seen: std::time::Instant::now(),
            },
        );
    }

    core.paired("new", "MacBook", Some("aa:bb:cc:dd:ee:01"));

    let s = core.state.lock().unwrap();
    assert!(s.settings.is_paired("old"), "the old record is kept");
    assert!(s.settings.is_paired("new"));
}

#[test]
fn a_differently_named_device_on_the_same_address_is_not_replaced() {
    let (core, _, _) = harness();
    pair(&core, "old");
    {
        let mut s = core.state.lock().unwrap();
        s.settings.paired[0].alias = "MacBook".into();
        s.settings
            .macs
            .insert("old".into(), "aa:bb:cc:dd:ee:03".into());
    }

    core.paired("new", "Some other Mac", Some("aa:bb:cc:dd:ee:03"));

    let s = core.state.lock().unwrap();
    assert!(s.settings.is_paired("old"), "names must match too");
    assert!(s.settings.is_paired("new"));
}

#[test]
fn a_placeholder_address_never_replaces_a_record_or_becomes_a_wake_target() {
    let (core, _, _) = harness();
    pair(&core, "old");
    {
        let mut s = core.state.lock().unwrap();
        s.settings.paired[0].alias = "MacBook".into();
        // an address learned before placeholders were ignored
        s.settings
            .macs
            .insert("old".into(), "02:00:00:00:00:00".into());
    }

    core.paired("new", "MacBook", Some("02:00:00:00:00:00"));

    let s = core.state.lock().unwrap();
    assert!(
        s.settings.is_paired("old"),
        "a shared placeholder is no identity"
    );
    assert!(s.settings.is_paired("new"));
    assert_eq!(
        s.settings.macs.get("new"),
        None,
        "no bogus wake target is stored"
    );
    drop(s);
    assert!(
        !core
            .device(std::env::temp_dir())
            .wakeable
            .contains(&"old".to_string()),
        "an address stored before the check no longer offers Wake"
    );
}

#[test]
fn a_pairing_with_another_computers_address_keeps_that_computer_paired() {
    let (core, _, _) = harness();
    pair(&core, "desk");
    core.state
        .lock()
        .unwrap()
        .settings
        .macs
        .insert("desk".into(), "11:22:33:44:55:66".into());

    core.paired("laptop", "Laptop", Some("aa:bb:cc:dd:ee:04"));

    let s = core.state.lock().unwrap();
    assert!(s.settings.is_paired("desk"), "no silent unpaired computer");
    assert!(s.settings.is_paired("laptop"));
}

// Modified for Tenkai (2026).

//! This computer: identity, settings, discovery, peers, and the 2 s watchdog over both.

#[cfg(target_os = "macos")]
use crate::state::DRIVING;
use crate::{
    event::Event,
    kvm,
    network::{
        discovery::{self, DeviceInfo, Peer},
        secure,
    },
    platform::{self, Portal, Rect},
    settings::{CursorPrefs, PairedDevice},
    state::{portal_label, BAND},
    Core,
};
use std::{
    collections::HashMap,
    net::IpAddr,
    path::PathBuf,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

/// A portal the watchdog moved: (alias, fingerprint, new place, the screen it now shares an edge with).
type Moved = Vec<(String, String, Portal, Option<Rect>)>;

/// This computer as the main window sees it (`get_device`).
#[derive(serde::Serialize)]
pub struct Device {
    pub info: DeviceInfo,
    pub paired: Vec<PairedDevice>,
    pub portals: HashMap<String, Portal>,
    /// this computer's LAN addresses, to type into another Tenkai's "Add by IP"
    pub ips: Vec<std::net::Ipv4Addr>,
    pub hosts: Vec<IpAddr>,
    pub cursor: CursorPrefs,
    pub sharing: crate::settings::Sharing,
    /// the folder received files go to
    pub received: PathBuf,
    /// paired devices that can be woken up
    pub wakeable: Vec<String>,
    /// per-device shared sound volume (0–100%, default 100), keyed by fingerprint
    pub volumes: HashMap<String, u8>,
}

impl Core {
    /// This computer's name as other devices list it.
    pub fn device(&self, received: PathBuf) -> Device {
        let s = self.state.lock().unwrap();
        Device {
            info: self.me.borrow().clone(),
            paired: s.settings.paired.clone(),
            portals: s.settings.portals.clone(),
            ips: discovery::local_ipv4(),
            hosts: s.settings.hosts.clone(),
            cursor: s.settings.cursor,
            sharing: s.settings.sharing.clone(),
            received,
            wakeable: s
                .settings
                .macs
                .iter()
                .filter(|(_, mac)| discovery::usable_mac(mac))
                .map(|(fingerprint, _)| fingerprint.clone())
                .collect(),
            volumes: s.settings.volumes.clone(),
        }
    }

    /// Applies from the next crossing on.
    pub fn set_cursor_prefs(&self, prefs: CursorPrefs) {
        let mut s = self.state.lock().unwrap();
        s.settings.cursor = prefs;
        s.settings.save();
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.state.lock().unwrap().live_peers().cloned().collect()
    }

    /// Remember a device by address (networks that drop multicast) and ask it to answer now.
    pub async fn add_host(&self, ip: String) -> Result<(), String> {
        let ip: std::net::Ipv4Addr = ip
            .trim()
            .parse()
            .map_err(|_| "Type an address like 192.168.1.20")?;
        if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() || ip.is_loopback() {
            return Err("That address can't be another computer".into());
        }
        let ip = IpAddr::V4(ip);
        {
            let mut s = self.state.lock().unwrap();
            if !s.settings.hosts.contains(&ip) {
                s.settings.hosts.push(ip);
                s.settings.save();
            }
        }
        let info = self.me.borrow().clone();
        discovery::poke(ip, &info).await.map_err(|e| e.to_string())
    }

    pub fn remove_host(&self, ip: IpAddr) {
        let mut s = self.state.lock().unwrap();
        s.settings.hosts.retain(|h| *h != ip);
        s.settings.save();
    }

    /// Wake-on-LAN: the magic packet (6×0xFF, then the MAC 16 times) to every local broadcast address.
    pub async fn wake(&self, fingerprint: String) -> Result<(), String> {
        let mac = self
            .state
            .lock()
            .unwrap()
            .settings
            .macs
            .get(&fingerprint)
            .cloned()
            .ok_or(
                "Tenkai hasn't learned that computer's network address yet: open Tenkai on it once",
            )?;
        // a placeholder (02:00:00:00:00:00) is shared by every adapter that reports it: the packet
        // would go nowhere, or to whatever happens to share it
        if !discovery::usable_mac(&mac) {
            return Err("that computer announced an unusable network address".into());
        }
        let bytes: Vec<u8> = mac
            .split([':', '-'])
            .filter_map(|b| u8::from_str_radix(b, 16).ok())
            .collect();
        if bytes.len() != 6 {
            return Err("that computer announced an unusable network address".into());
        }
        let mut packet = vec![0xFF; 6];
        (0..16).for_each(|_| packet.extend_from_slice(&bytes));
        let sock = tokio::net::UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| e.to_string())?;
        sock.set_broadcast(true).map_err(|e| e.to_string())?;
        let mut targets = vec![std::net::Ipv4Addr::BROADCAST];
        // per-subnet broadcasts reach it on routers that drop 255.255.255.255 (assumes /24, the home default)
        targets.extend(
            discovery::local_ipv4()
                .into_iter()
                .map(|ip| std::net::Ipv4Addr::from(u32::from(ip) | 0xFF)),
        );
        for ip in targets {
            for port in [9, 7] {
                let _ = sock.send_to(&packet, (ip, port)).await;
            }
        }
        crate::pause::wake_peer();
        self.set_paused(false, crate::pause::PauseReason::NoPeer);
        Ok(())
    }

    /// A stream to paired device `fingerprint`'s `service` (it must share it). Err = user-readable message.
    pub async fn open_service(
        &self,
        fingerprint: &str,
        service: kvm::Service,
    ) -> Result<secure::Stream, String> {
        let to = self
            .state
            .lock()
            .unwrap()
            .addr(fingerprint, |i| i.kvm_port)
            .ok_or("that device isn't paired or isn't on the network")?;
        kvm::open(&self.tls, to, fingerprint, service)
            .await
            .map_err(|e| self.explain(fingerprint, &e))
    }

    /// `e` from talking to device `fp`, as a message the user can act on (`kvm::explain`).
    pub fn explain(&self, fp: &str, e: &std::io::Error) -> String {
        let (alias, os, heard) = self.state.lock().unwrap().who(fp);
        kvm::explain(
            e,
            &alias,
            &os,
            &kvm::hint(std::env::consts::OS, &os, &alias, heard),
        )
    }

    /// What discovery announces, reporting arrivals and changes to the UI and the tray.
    pub fn start_discovery(self: &Arc<Self>) {
        let core = self.clone();
        self.spawn(async move {
            let hosts_state = core.state.clone();
            let hosts = move || hosts_state.lock().unwrap().settings.hosts.clone();
            let listener = core.clone();
            let me = core.me.subscribe();
            let r = discovery::run(me, hosts, |peer| {
                let previous = {
                    let mut s = listener.state.lock().unwrap();
                    // remember paired devices' hardware addresses while they're awake, to wake them later
                    if let (Some(mac), true) =
                        (&peer.info.mac, s.settings.is_paired(&peer.info.fingerprint))
                    {
                        if discovery::usable_mac(mac)
                            && s.settings.macs.get(&peer.info.fingerprint) != Some(mac)
                        {
                            s.settings
                                .macs
                                .insert(peer.info.fingerprint.clone(), mac.clone());
                            s.settings.save();
                        }
                    }
                    s.peers.insert(peer.info.fingerprint.clone(), peer.clone())
                };
                // the tray's "Control …" follows whether it can be driven (first sight included), not every heartbeat
                if previous
                    .as_ref()
                    .map(|p| (p.info.controllable, p.info.available))
                    != Some((peer.info.controllable, peer.info.available))
                {
                    listener.host.refresh_tray();
                }
                // heartbeats are frequent; only tell the UI about arrivals and changes
                if previous.is_none_or(|p| {
                    p.info != peer.info
                        || p.addr != peer.addr
                        || p.seen.elapsed() >= discovery::STALE
                }) {
                    listener.emit(Event::Peer(peer));
                }
            })
            .await;
            if let Err(e) = r {
                journal!("discovery stopped: {e}");
            }
        });
    }

    /// Every 2 s: logs what changed (devices heard, screens, cursor lock), follows screen changes with the
    /// portals, and clears a driven session whose loop stopped running, so a stuck one can't hold the cursor.
    pub fn start_watchdog(self: &Arc<Self>) {
        let core = self.clone();
        self.spawn(async move { core.watchdog().await });
    }

    async fn watchdog(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        let (mut heard, mut shown, mut lock) = (
            HashMap::<String, (String, IpAddr)>::new(),
            Vec::<Rect>::new(),
            false,
        );
        // `screens()` waits on the main thread in some hosts; keep at most one such query in flight.
        let mut pending_screens = {
            let host = self.host.clone();
            Some(tokio::task::spawn_blocking(move || host.screens()))
        };
        loop {
            tick.tick().await;
            if kvm::beat_age() > Duration::from_secs(10)
                && self.state.lock().unwrap().session.is_some()
            {
                let age = kvm::beat_age().as_secs();
                if let Some(by) = self.free_driven() {
                    journal!("watchdog: cleared the session driven by {by}: its loop hasn't run for {age} s");
                }
            }
            let now: HashMap<String, (String, IpAddr)> = self
                .state
                .lock()
                .unwrap()
                .live_peers()
                .map(|p| (p.info.fingerprint.clone(), (p.info.alias.clone(), p.addr)))
                .collect();
            for (fp, (alias, addr)) in &now {
                if heard.get(fp).is_none_or(|(_, a)| a != addr) {
                    journal!("heard {alias} at {addr}");
                }
            }
            for (fp, (alias, _)) in &heard {
                if !now.contains_key(fp) {
                    journal!(
                        "lost {alias}: not heard for {} s",
                        discovery::STALE.as_secs()
                    );
                }
            }
            heard = now;
            if kvm::LOCKED.load(Ordering::SeqCst) != lock {
                lock = !lock;
                journal!("cursor lock {}", if lock { "on" } else { "off" });
            }
            // At home and still hidden: CGDisplayShowCursor's count can be off, so verify and re-show. Only
            // when we hid it: an app that hides the cursor itself (full-screen video, a game) is not ours to
            // fight, and retrying every 2 s there just fills the log.
            #[cfg(target_os = "macos")]
            {
                let at_home =
                    !DRIVING.load(Ordering::SeqCst) && self.state.lock().unwrap().session.is_none();
                if at_home && crate::platform::cursor_hidden() && !crate::platform::cursor_visible()
                {
                    journal!(
                        "watchdog: cursor hidden while at home, re-showing it: {}",
                        crate::platform::ensure_cursor_visible()
                    );
                }
            }
            {
                // Query monitors on a blocking thread, one at a time: the answer comes from the main thread, and
                // this loop must not stall (or pile up blocked workers) while that thread is busy or hung.
                let ready = pending_screens.as_ref().is_some_and(|h| h.is_finished());
                let screens = if pending_screens.is_none() || ready {
                    let result = match pending_screens.take() {
                        Some(h) => h.await.unwrap_or_default(),
                        None => Vec::new(),
                    };
                    let host = self.host.clone();
                    pending_screens = Some(tokio::task::spawn_blocking(move || host.screens()));
                    Some(result)
                } else {
                    None
                };
                let Some(screens) = screens else { continue };
                if screens.is_empty() || screens == shown {
                    continue;
                }
                journal!("screens: {screens:?}");
                shown = screens.clone();
                // (alias, fingerprint, portal, the screen it shared an edge with) and the live band
                let (moved, lost, band): (Moved, Vec<String>, Option<(String, Portal)>) = {
                    let mut s = self.state.lock().unwrap();
                    // a snapshot of every portal, so each one that moves avoids the others
                    let all: Vec<(String, Portal)> = s
                        .settings
                        .portals
                        .iter()
                        .map(|(fp, p)| (fp.clone(), *p))
                        .collect();
                    let mut moved: Vec<(String, String, Portal, Option<Rect>)> = Vec::new();
                    for (fp, saved) in &all {
                        let others: Vec<Portal> = all
                            .iter()
                            .filter(|(f, _)| f != fp)
                            .map(|(_, p)| *p)
                            .collect();
                        let mut p = *saved;
                        let refit = platform::refit(p.monitor, &screens);
                        if let Some(m) = refit {
                            p.monitor = m;
                        }
                        // portals saved before 0.9.6 may sit over the corners
                        let cut = screens.contains(&p.monitor) && platform::off_corners(&mut p);
                        // a screen was plugged in beside it: the segment now sits on the border between two
                        // screens, and moving toward it would enter the other screen instead of the device
                        let unshared = screens
                            .contains(&p.monitor)
                            .then(|| platform::unshare(&screens, p, &others))
                            .flatten();
                        let (shared, changed) = match unshared {
                            Some((shared, moved_portal)) => {
                                p = moved_portal;
                                (Some(shared), true)
                            }
                            None => (None, refit.is_some() || cut),
                        };
                        if changed {
                            moved.push((s.who(fp).0, fp.clone(), p, shared));
                            s.settings.portals.insert(fp.clone(), p);
                        }
                    }
                    if !moved.is_empty() {
                        s.settings.save();
                    }
                    // the band back to whoever drives this computer follows the screens as they are now: a
                    // monitor plugged in during a session must still be able to push the cursor home
                    let mut band = None;
                    let driven = s.session.as_ref().map(|(fp, _)| fp.clone());
                    if let Some(fp) = driven {
                        let alias = s.who(&fp).0;
                        if let Some((_, b)) = s.session.as_mut() {
                            let area = kvm::bounds(&screens);
                            if b.monitor != area {
                                b.monitor = area;
                                band = Some((alias, *b));
                            }
                        }
                    }
                    let lost = s
                        .settings
                        .portals
                        .iter()
                        .filter(|(_, p)| !screens.contains(&p.monitor))
                        .map(|(fp, _)| s.who(fp).0)
                        .collect();
                    (moved, lost, band)
                };
                for (alias, fp, p, shared) in &moved {
                    match shared {
                        Some(n) if n != &p.monitor => {
                            let n = screens.iter().position(|s| s == n).map_or(1, |i| i + 1);
                            journal!("portal to {alias} moved off the edge shared with screen {n}: now {:?} {:.2}–{:.2}", p.monitor, p.start, p.end);
                        }
                        _ => journal!(
                            "portal to {alias} moved: now {:?} {:.2}–{:.2}",
                            p.monitor,
                            p.start,
                            p.end
                        ),
                    }
                    if let Err(e) = self.place_portal(fp, p) {
                        journal!("overlay: {e}");
                    }
                }
                if let Some((alias, b)) = &band {
                    journal!("the way back to {alias} now covers {:?}", b.monitor);
                    if let Err(e) = self.host.place_overlay(BAND, b) {
                        journal!("overlay: {e}");
                    }
                }
                for alias in lost {
                    journal!("portal to {alias} is on a screen that isn't there now: it works again once that screen is back, or place it again");
                }
                if !moved.is_empty() {
                    self.emit(Event::Device);
                }
            }
        }
    }

    /// Make sure overlay `label` exists, then put it on `portal`'s band (screen changes, no settings write).
    pub(crate) fn place_portal(&self, fp: &str, portal: &Portal) -> Result<(), String> {
        let label = portal_label(fp);
        self.host
            .open_overlay(&label, Some(fp.to_string()), portal.edge)?;
        self.host.place_overlay(&label, portal)
    }
}

/// This computer's name as other devices list it.
pub fn alias() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        // macOS GUI apps get no HOSTNAME and have no /proc: ask for the name set in System Settings
        .or_else(|| {
            cfg!(target_os = "macos")
                .then(|| {
                    std::process::Command::new("scutil")
                        .args(["--get", "ComputerName"])
                        .output()
                        .ok()
                })
                .flatten()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|h| !h.is_empty())
        })
        .unwrap_or_else(|| "Tenkai".into())
}

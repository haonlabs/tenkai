// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! This computer: identity, settings, discovery, and the 2 s watchdog over both.

use crate::{
    kvm,
    network::{
        discovery::{self, DeviceInfo, Peer},
        secure::{self, Tls},
    },
    platform::{self, Portal, Rect, SpatialPlatformEngine},
    portal_label,
    portals::place_overlay,
    session::free_driven,
    settings::{CursorPrefs, PairedDevice},
    transfers::received_dir,
    tray::refresh_tray,
    AppState, Shared, BAND,
};
#[cfg(target_os = "macos")]
use crate::DRIVING;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        atomic::Ordering,
        Arc,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tenkai_core::journal;
use tokio::sync::watch;

/// A stream to paired device `fingerprint`'s `service` (it must share it). Err = user-readable message.
pub(crate) async fn open_service(app: &AppHandle, fingerprint: &str, service: kvm::Service) -> Result<secure::Stream, String> {
    let to = app.state::<AppState>().lock().unwrap().addr(fingerprint, |i| i.kvm_port).ok_or("that device isn't paired or isn't on the network")?;
    let tls = app.state::<Arc<Tls>>().inner().clone();
    kvm::open(&tls, to, fingerprint, service).await.map_err(|e| explain(app, fingerprint, &e))
}

/// `e` from talking to device `fp`, as a message the user can act on (`kvm::explain`).
pub(crate) fn explain(app: &AppHandle, fp: &str, e: &std::io::Error) -> String {
    let (alias, os, heard) = app.state::<AppState>().lock().unwrap().who(fp);
    kvm::explain(e, &alias, &os, &kvm::hint(std::env::consts::OS, &os, &alias, heard))
}

/// Keeps `controllable` in what discovery announces current: a granted input permission can be taken away
/// while Tenkai runs. `on_change` runs when it flips.
pub(crate) async fn watch_controllable(engine: Arc<dyn SpatialPlatformEngine>, me: watch::Sender<DeviceInfo>, on_change: impl Fn() + Send) {
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    loop {
        tick.tick().await;
        let e = engine.clone();
        let now = tokio::task::spawn_blocking(move || e.can_inject()).await.unwrap_or(false);
        if me.send_if_modified(|i| std::mem::replace(&mut i.controllable, now) != now) {
            journal!("controllable: {now}");
            on_change();
        }
    }
}

/// Wake-on-LAN: the magic packet (6×0xFF, then the MAC 16 times) to every local broadcast address.
#[tauri::command]
pub async fn wake(state: State<'_, AppState>, fingerprint: String) -> Result<(), String> {
    let mac = state.lock().unwrap().settings.macs.get(&fingerprint).cloned().ok_or("Tenkai hasn't learned that computer's network address yet: open Tenkai on it once")?;
    let bytes: Vec<u8> = mac.split([':', '-']).filter_map(|b| u8::from_str_radix(b, 16).ok()).collect();
    if bytes.len() != 6 {
        return Err("that computer announced an unusable network address".into());
    }
    let mut packet = vec![0xFF; 6];
    (0..16).for_each(|_| packet.extend_from_slice(&bytes));
    let sock = tokio::net::UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
    sock.set_broadcast(true).map_err(|e| e.to_string())?;
    let mut targets = vec![std::net::Ipv4Addr::BROADCAST];
    // per-subnet broadcasts reach it on routers that drop 255.255.255.255 (assumes /24, the home default)
    targets.extend(discovery::local_ipv4().into_iter().map(|ip| std::net::Ipv4Addr::from(u32::from(ip) | 0xFF)));
    for ip in targets {
        for port in [9, 7] {
            let _ = sock.send_to(&packet, (ip, port)).await;
        }
    }
    Ok(())
}

impl Shared {
    pub(crate) fn live_peers(&self) -> impl Iterator<Item = &Peer> {
        self.peers.values().filter(|p| p.seen.elapsed() < discovery::STALE)
    }

    /// A paired device we know an address for (not only live ones: a few lost heartbeats must not
    /// lock it out mid-use).
    pub(crate) fn paired_peer(&self, fp: &str) -> Option<&Peer> {
        self.peers.get(fp).filter(|_| self.settings.is_paired(fp))
    }

    pub(crate) fn addr(&self, fp: &str, port: impl Fn(&DeviceInfo) -> u16) -> Option<SocketAddr> {
        self.paired_peer(fp).map(|p| SocketAddr::new(p.addr, port(&p.info)))
    }

    /// Name and OS of device `fp` for messages, and whether its announcements still arrive.
    pub(crate) fn who(&self, fp: &str) -> (String, String, bool) {
        if let Some(p) = self.peers.get(fp) {
            return (p.info.alias.clone(), p.info.os.clone(), p.seen.elapsed() < discovery::STALE);
        }
        let alias = self.settings.paired.iter().find(|d| d.fingerprint == fp).map_or_else(|| "The other device".into(), |d| d.alias.clone());
        (alias, String::new(), false)
    }
}

#[derive(serde::Serialize)]
pub struct Device {
    info: DeviceInfo,
    paired: Vec<PairedDevice>,
    portals: HashMap<String, Portal>,
    /// this computer's LAN addresses, to type into another Tenkai's "Add by IP"
    ips: Vec<std::net::Ipv4Addr>,
    hosts: Vec<IpAddr>,
    cursor: CursorPrefs,
    sharing: crate::settings::Sharing,
    /// the folder received files go to
    received: PathBuf,
    /// paired devices that can be woken up
    wakeable: Vec<String>,
}

#[tauri::command]
pub fn get_device(app: AppHandle, state: State<AppState>, me: State<watch::Sender<DeviceInfo>>) -> Device {
    let received = received_dir(&app);
    let s = state.lock().unwrap();
    Device {
        info: me.borrow().clone(),
        paired: s.settings.paired.clone(),
        portals: s.settings.portals.clone(),
        ips: discovery::local_ipv4(),
        hosts: s.settings.hosts.clone(),
        cursor: s.settings.cursor,
        sharing: s.settings.sharing.clone(),
        received,
        wakeable: s.settings.macs.keys().cloned().collect(),
    }
}

/// Applies from the next crossing on.
#[tauri::command]
pub fn set_cursor_prefs(state: State<AppState>, prefs: CursorPrefs) {
    let mut s = state.lock().unwrap();
    s.settings.cursor = prefs;
    s.settings.save();
}

#[tauri::command]
pub fn peers(state: State<AppState>) -> Vec<Peer> {
    state.lock().unwrap().live_peers().cloned().collect()
}

/// Remember a device by address (networks that drop multicast) and ask it to answer now.
#[tauri::command]
pub async fn add_host(state: State<'_, AppState>, me: State<'_, watch::Sender<DeviceInfo>>, ip: String) -> Result<(), String> {
    let ip: std::net::Ipv4Addr = ip.trim().parse().map_err(|_| "Type an address like 192.168.1.20")?;
    if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() || ip.is_loopback() {
        return Err("That address can't be another computer".into());
    }
    let ip = IpAddr::V4(ip);
    {
        let mut s = state.lock().unwrap();
        if !s.settings.hosts.contains(&ip) {
            s.settings.hosts.push(ip);
            s.settings.save();
        }
    }
    let info = me.borrow().clone();
    discovery::poke(ip, &info).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_host(state: State<AppState>, ip: IpAddr) {
    let mut s = state.lock().unwrap();
    s.settings.hosts.retain(|h| *h != ip);
    s.settings.save();
}

/// This computer's name as other devices list it.
pub(crate) fn alias() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        // macOS GUI apps get no HOSTNAME and have no /proc: ask for the name set in System Settings
        .or_else(|| cfg!(target_os = "macos").then(|| std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok()).flatten().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|h| !h.is_empty()))
        .unwrap_or_else(|| "Tenkai".into())
}

pub(crate) fn spawn_discovery(app: AppHandle, state: AppState, me: watch::Receiver<DeviceInfo>) {
    tauri::async_runtime::spawn(async move {
        let hosts_state = state.clone();
        let hosts = move || hosts_state.lock().unwrap().settings.hosts.clone();
        let r = discovery::run(me, hosts, |peer| {
            let previous = {
                let mut s = state.lock().unwrap();
                // remember paired devices' hardware addresses while they're awake, to wake them later
                if let (Some(mac), true) = (&peer.info.mac, s.settings.is_paired(&peer.info.fingerprint)) {
                    if s.settings.macs.get(&peer.info.fingerprint) != Some(mac) {
                        s.settings.macs.insert(peer.info.fingerprint.clone(), mac.clone());
                        s.settings.save();
                    }
                }
                s.peers.insert(peer.info.fingerprint.clone(), peer.clone())
            };
            // the tray's "Control …" follows whether it can be driven (first sight included), not every heartbeat
            if previous.as_ref().map(|p| p.info.controllable) != Some(peer.info.controllable) {
                refresh_tray(&app);
            }
            // heartbeats are frequent; only tell the UI about arrivals and changes
            if previous.map_or(true, |p| p.info != peer.info || p.addr != peer.addr || p.seen.elapsed() >= discovery::STALE) {
                let _ = app.emit("peer", peer);
            }
        })
        .await;
        if let Err(e) = r {
            journal!("discovery stopped: {e}");
        }
    });
}

/// This computer's screens, in the canonical space.
pub(crate) fn screens(app: &AppHandle) -> Vec<Rect> {
    let monitors = app.available_monitors().unwrap_or_default();
    monitors.iter().map(|m| Rect { x: m.position().x as f64, y: m.position().y as f64, w: m.size().width as f64, h: m.size().height as f64 }).collect()
}

/// Every 2 s: logs what changed (devices heard, screens, cursor lock), follows screen changes with the
/// portals, and clears a driven session whose loop stopped running, so a stuck one can't hold the cursor.
pub(crate) fn spawn_watchdog(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        let (mut heard, mut shown, mut lock) = (HashMap::<String, (String, IpAddr)>::new(), Vec::<Rect>::new(), false);
        // `screens()` waits on the main thread; keep at most one such query in flight (see the desktop block).
        #[cfg(desktop)]
        let mut pending_screens = {
            let app = app.clone();
            Some(tokio::task::spawn_blocking(move || screens(&app)))
        };
        loop {
            tick.tick().await;
            if kvm::beat_age() > Duration::from_secs(10) && state.lock().unwrap().session.is_some() {
                let age = kvm::beat_age().as_secs();
                if let Some(by) = free_driven(&app, &state) {
                    journal!("watchdog: cleared the session driven by {by}: its loop hasn't run for {age} s");
                }
            }
            let now: HashMap<String, (String, IpAddr)> = state.lock().unwrap().live_peers().map(|p| (p.info.fingerprint.clone(), (p.info.alias.clone(), p.addr))).collect();
            for (fp, (alias, addr)) in &now {
                if heard.get(fp).is_none_or(|(_, a)| a != addr) {
                    journal!("heard {alias} at {addr}");
                }
            }
            for (fp, (alias, _)) in &heard {
                if !now.contains_key(fp) {
                    journal!("lost {alias}: not heard for {} s", discovery::STALE.as_secs());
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
                let at_home = !DRIVING.load(Ordering::SeqCst) && state.lock().unwrap().session.is_none();
                if at_home && crate::platform::cursor_hidden() && !crate::platform::cursor_visible() {
                    journal!("watchdog: cursor hidden while at home, re-showing it: {}", crate::platform::ensure_cursor_visible());
                }
            }
            #[cfg(desktop)]
            {
                // Query monitors on a blocking thread, one at a time: the answer comes from the main thread, and
                // this loop must not stall (or pile up blocked workers) while that thread is busy or hung.
                let ready = pending_screens.as_ref().is_some_and(|h| h.is_finished());
                let screens = if pending_screens.is_none() || ready {
                    let result = match pending_screens.take() {
                        Some(h) => h.await.unwrap_or_default(),
                        None => Vec::new(),
                    };
                    let for_screens = app.clone();
                    pending_screens = Some(tokio::task::spawn_blocking(move || screens(&for_screens)));
                    Some(result)
                } else {
                    None
                };
                let Some(screens) = screens else { continue; };
                if screens.is_empty() || screens == shown {
                    continue;
                }
                journal!("screens: {screens:?}");
                shown = screens.clone();
                // (alias, fingerprint, portal, the screen it shared an edge with) and the live band
                let (moved, lost, band): (Vec<(String, String, Portal, Option<Rect>)>, Vec<String>, Option<(String, Portal)>) = {
                    let mut s = state.lock().unwrap();
                    // a snapshot of every portal, so each one that moves avoids the others
                    let all: Vec<(String, Portal)> = s.settings.portals.iter().map(|(fp, p)| (fp.clone(), *p)).collect();
                    let mut moved: Vec<(String, String, Portal, Option<Rect>)> = Vec::new();
                    for (fp, saved) in &all {
                        let others: Vec<Portal> = all.iter().filter(|(f, _)| f != fp).map(|(_, p)| *p).collect();
                        let mut p = *saved;
                        let refit = platform::refit(p.monitor, &screens);
                        if let Some(m) = refit {
                            p.monitor = m;
                        }
                        // portals saved before 0.9.6 may sit over the corners
                        let cut = screens.contains(&p.monitor) && platform::off_corners(&mut p);
                        // a screen was plugged in beside it: the segment now sits on the border between two
                        // screens, and moving toward it would enter the other screen instead of the device
                        let unshared = screens.contains(&p.monitor).then(|| platform::unshare(&screens, p, &others)).flatten();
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
                    let lost = s.settings.portals.iter().filter(|(_, p)| !screens.contains(&p.monitor)).map(|(fp, _)| s.who(fp).0).collect();
                    (moved, lost, band)
                };
                for (alias, fp, p, shared) in &moved {
                    match shared {
                        Some(n) if n != &p.monitor => {
                            let n = screens.iter().position(|s| s == n).map_or(1, |i| i + 1);
                            journal!("portal to {alias} moved off the edge shared with screen {n}: now {:?} {:.2}–{:.2}", p.monitor, p.start, p.end);
                        }
                        _ => journal!("portal to {alias} moved: now {:?} {:.2}–{:.2}", p.monitor, p.start, p.end),
                    }
                    let _ = place_overlay(&app, &portal_label(fp), p);
                }
                if let Some((alias, b)) = &band {
                    journal!("the way back to {alias} now covers {:?}", b.monitor);
                    let _ = place_overlay(&app, BAND, b);
                }
                for alias in lost {
                    journal!("portal to {alias} is on a screen that isn't there now: it works again once that screen is back, or place it again");
                }
                if !moved.is_empty() {
                    let _ = app.emit("device", ());
                }
            }
        }
    });
}


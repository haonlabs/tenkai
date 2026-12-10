// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.

//! Connection checks, diagnostics, troubleshoot, firewall, lock screen.

use crate::{
    device::{open_service, screens},
    kvm,
    network::{
        discovery::{self, DeviceInfo},
        secure::{self, Tls},
    },
    platform::{self, Rect, SpatialPlatformEngine},
    portals::place_overlay,
    portal_label,
    session::free_driven,
    AppState, DRIVING, PORTS,
};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        atomic::Ordering,
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::watch;
use tenkai_core::journal;

#[derive(serde::Serialize)]
pub struct Probe {
    ok: bool,
    /// round trip
    ms: Option<u32>,
    error: Option<String>,
}

#[derive(serde::Serialize)]
pub struct Check {
    kvm: Probe,
    transfer: Probe,
    /// what to do about a failed probe
    hint: Option<String>,
}

/// Can this device reach `fingerprint` right now, on the input link and the file link; if not, what to do.
#[tauri::command]
pub async fn check_device(state: State<'_, AppState>, tls: State<'_, Arc<Tls>>, fingerprint: String) -> Result<Check, String> {
    let (peer, (alias, os, heard)) = {
        let s = state.lock().unwrap();
        if !s.settings.is_paired(&fingerprint) && !s.peers.contains_key(&fingerprint) {
            return Err("that device isn't paired or nearby".into());
        }
        (s.peers.get(&fingerprint).cloned(), s.who(&fingerprint))
    };
    let rtt = |port: fn(&DeviceInfo) -> u16| {
        let (tls, fp, to) = (tls.inner().clone(), fingerprint.clone(), peer.as_ref().map(|p| SocketAddr::new(p.addr, port(&p.info))));
        async move {
            let to = to.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "never heard on the network"))?;
            tokio::time::timeout(Duration::from_secs(5), tls.rtt(to, &fp)).await.unwrap_or_else(|_| Err(std::io::ErrorKind::HostUnreachable.into()))
        }
    };
    let (k, t) = tokio::join!(rtt(|i| i.kvm_port), rtt(|i| i.transfer_port));
    // another device answering says more than any network hint
    let hint = [&k, &t].into_iter().find_map(|r| r.as_ref().err()).map(|e| {
        if e.to_string() == secure::WRONG_DEVICE { kvm::explain(e, &alias, &os, "") } else { kvm::hint(std::env::consts::OS, &os, &alias, heard) }
    });
    let probe = |r: std::io::Result<Duration>| match r {
        Ok(d) => Probe { ok: true, ms: Some(d.as_millis() as u32), error: None },
        Err(e) if e.kind() == std::io::ErrorKind::HostUnreachable => Probe { ok: false, ms: None, error: Some("no answer".into()) },
        Err(e) => Probe { ok: false, ms: None, error: Some(e.to_string()) },
    };
    Ok(Check { kvm: probe(k), transfer: probe(t), hint })
}

/// Plain-text report for support: this device, what it hears, its pairings, layout, screens, state right now
/// and the log's tail. No keys.
pub(crate) fn report(app: &AppHandle) -> String {
    use std::fmt::Write;
    let me = app.state::<watch::Sender<DeviceInfo>>().borrow().clone();
    let screens = screens(app);
    let state = app.state::<AppState>();
    // Window geometry is answered by the main thread. Read it before taking the state lock, so a slow or
    // hung main thread can never deadlock against a holder of that lock (the 2026-12-09 hang candidate).
    let geometry: HashMap<String, String> = {
        let fps: Vec<String> = state.lock().unwrap().settings.portals.keys().cloned().collect();
        fps.into_iter()
            .filter_map(|fp| {
                let w = app.get_webview_window(&portal_label(&fp))?;
                let at = w.outer_position().ok()?;
                let size = w.outer_size().ok()?;
                Some((fp, format!("{},{} {}×{}", at.x, at.y, size.width, size.height)))
            })
            .collect()
    };
    let s = state.lock().unwrap();
    let yes = |b: bool| if b { "yes" } else { "no" };
    let rect = |r: &Rect| format!("{},{} {}×{}", r.x, r.y, r.w, r.h);
    let mut r = format!("Tenkai {} · {} {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(r, "This device: {} ({}…), controllable: {}", me.alias, &me.fingerprint[..me.fingerprint.len().min(12)], yes(me.controllable));
    let ips: Vec<String> = discovery::local_ipv4().iter().map(|ip| ip.to_string()).collect();
    let _ = writeln!(r, "IPs: {}", ips.join(", "));
    let _ = writeln!(r, "Ports (UDP): discovery {}, telemetry {}, transfer {}, kvm {}", discovery::PORT, PORTS.0, PORTS.1, PORTS.2);
    let _ = writeln!(r, "Heard on the network:");
    for p in s.peers.values() {
        let (i, paired) = (&p.info, s.settings.is_paired(&p.info.fingerprint));
        let heard = p.seen.elapsed().as_secs();
        let _ = writeln!(r, "  {} · {} · {} · proto {} · controllable {} · {heard} s ago · {}", i.alias, i.os, p.addr, i.proto, yes(i.controllable), if paired { "paired" } else { "not paired" });
    }
    let offline: Vec<&str> = s.settings.paired.iter().filter(|d| s.live_peers().all(|p| p.info.fingerprint != d.fingerprint)).map(|d| d.alias.as_str()).collect();
    let _ = writeln!(r, "Paired, offline: {}", if offline.is_empty() { "none".to_string() } else { offline.join(", ") });
    let _ = writeln!(r, "Screens: {}", screens.iter().map(rect).collect::<Vec<_>>().join(" | "));
    let _ = writeln!(r, "Layout:");
    for (fp, p) in &s.settings.portals {
        let window = geometry.get(fp).map_or_else(|| "none".into(), String::clone);
        let _ = writeln!(r, "  {}: {:?} edge of {}, {:.2}–{:.2}, overlay window {window}", s.who(fp).0, p.edge, rect(&p.monitor), p.start, p.end);
    }
    let driven = s.session.as_ref().map_or("no".into(), |(fp, _)| format!("by {} (session loop ran {} ms ago)", s.who(fp).0, kvm::beat_age().as_millis()));
    let _ = writeln!(r, "Being driven: {driven} · driving another device: {} · cursor lock: {}", yes(DRIVING.load(Ordering::SeqCst)), yes(kvm::LOCKED.load(Ordering::SeqCst)));
    if let Some(c) = app.state::<Arc<dyn SpatialPlatformEngine>>().cursor() {
        let _ = writeln!(r, "Cursor: {:.0}, {:.0}", c.x, c.y);
    }
    let _ = writeln!(r, "Start with computer: {}", yes(!s.settings.manual_start));
    if let Some((e, at)) = &*LAST_CROSSING.lock().unwrap() {
        let _ = writeln!(r, "Last crossing error ({} s ago): {e}", at.elapsed().as_secs());
    }
    let _ = write!(r, "Log (UTC):\n{}\n", journal::tail(300));
    r
}

/// This device's report plus every reachable paired device's, so one copy shows both sides of a problem.
#[tauri::command]
pub async fn diagnostics(app: AppHandle) -> String {
    let mut r = report(&app);
    if let Ok(fw) = firewall_status().await {
        r.insert_str(r.find("Log (UTC)").unwrap_or(r.len()), &format!("Windows Firewall: {fw}\n"));
    }
    let others: Vec<(String, String)> = {
        let state = app.state::<AppState>();
        let s = state.lock().unwrap();
        s.settings.paired.iter().filter(|d| s.live_peers().any(|p| p.info.fingerprint == d.fingerprint)).map(|d| (d.fingerprint.clone(), d.alias.clone())).collect()
    };
    for (fp, alias) in others {
        match peer_report(&app, &fp).await {
            Ok(text) => r.push_str(&format!("\n===== {alias} =====\n{text}")),
            Err(e) => r.push_str(&format!("\n===== {alias}: no report ({e}; Tenkai before 0.9.4 doesn't send one) =====\n")),
        }
    }
    r
}

/// Paired device `fp`'s `report` (Diagnostics service, 0.9.4+), within 8 s.
async fn peer_report(app: &AppHandle, fp: &str) -> Result<String, String> {
    use tokio::io::AsyncReadExt;
    let theirs = async {
        let s = open_service(app, fp, kvm::Service::Diagnostics).await?;
        let mut buf = Vec::new();
        s.take(4 << 20).read_to_end(&mut buf).await.map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&buf).into_owned())
    };
    tokio::time::timeout(Duration::from_secs(8), theirs).await.unwrap_or_else(|_| Err("no answer in 8 s".into()))
}

#[cfg(desktop)]
#[derive(serde::Serialize)]
pub struct Step {
    title: &'static str,
    /// "ok", "fixed" (was wrong, put right here) or "failed"
    result: &'static str,
    detail: String,
}

/// "Troubleshoot": every reason the cursor might not cross into `fingerprint`, putting right what can be
/// put right here, then a real crossing through its portal (tracker path), confirmed by the other side.
/// Stops at the first failure.
#[cfg(desktop)]
#[tauri::command]
pub async fn troubleshoot(app: AppHandle, fingerprint: String) -> Vec<Step> {
    use tauri::Listener;
    let fp = fingerprint;
    let state = app.state::<AppState>().inner().clone();
    let mut steps = Vec::new();
    let mut step = |title: &'static str, result: &'static str, detail: String| {
        journal!("troubleshoot: {title}: {result}, {detail}");
        steps.push(Step { title, result, detail });
        result != "failed"
    };
    let ((alias, os, heard), paired, peer, portal, delay) = {
        let s = state.lock().unwrap();
        let peer = s.live_peers().find(|p| p.info.fingerprint == fp).map(|p| (p.info.clone(), p.addr));
        (s.who(&fp), s.settings.is_paired(&fp), peer, s.settings.portals.get(&fp).copied(), s.settings.cursor.edge_delay_ms)
    };
    journal!("troubleshoot: {alias}");
    let ok = 'checks: {
        if !step("Paired", if paired { "ok" } else { "failed" }, if paired { format!("{alias} is paired with this computer") } else { "pair with it first".into() }) {
            break 'checks false;
        }
        let Some((info, addr)) = peer else {
            break 'checks step("On the network", "failed", format!("{alias} isn't heard on this network: {}", kvm::hint(std::env::consts::OS, &os, &alias, heard)));
        };
        step("On the network", "ok", format!("heard at {addr}"));
        if info.proto != kvm::PROTOCOL {
            break 'checks step("Same Tenkai protocol", "failed", format!("{alias} runs a Tenkai that doesn't match this one: update both to the newest"));
        }
        if !info.controllable {
            break 'checks step("Can be controlled", "failed", kvm::not_controllable(&alias, &os));
        }
        step("Can be controlled", "ok", format!("{alias} accepts mouse and keyboard"));
        match check_device(app.state(), app.state(), fp.clone()).await {
            Ok(c) if c.kvm.ok => step("Connection", "ok", format!("answers in {} ms", c.kvm.ms.unwrap_or(0))),
            Ok(c) => break 'checks step("Connection", "failed", format!("{} {}", c.kvm.error.unwrap_or_default(), c.hint.unwrap_or_default())),
            Err(e) => break 'checks step("Connection", "failed", e),
        };
        match free_driven(&app, &state) {
            Some(by) => step("This computer is free", "fixed", format!("it was still being controlled by {by}, which blocks every crossing from here: freed it")),
            None => step("This computer is free", "ok", "not being controlled by another device".into()),
        };
        if kvm::LOCKED.swap(false, Ordering::SeqCst) {
            let _ = app.emit("lock", false);
            step("Cursor lock", "fixed", "cursor lock was on (Scroll Lock / F14): turned it off".into());
        } else {
            step("Cursor lock", "ok", "off".into());
        }
        let Some(portal) = portal else {
            break 'checks step("Portal", "failed", format!("{alias} isn't placed next to a screen: drag it to an edge on the layout map"));
        };
        if !screens(&app).contains(&portal.monitor) {
            break 'checks step("Portal", "failed", format!("{alias}'s portal is on a screen that isn't connected now: place it again on the layout map"));
        }
        let _ = place_overlay(&app, &portal_label(&fp), &portal);
        let m = portal.monitor;
        step("Portal", "ok", format!("{:?} edge of the screen at {},{} ({}×{})", portal.edge, m.x, m.y, m.w, m.h));
        if DRIVING.load(Ordering::SeqCst) {
            break 'checks step("Crossing", "failed", "this computer is controlling a device right now: come back first".into());
        }
        // the real path: the tracker sees the cursor resting on the portal's edge pixel and crosses
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<serde_json::Value>();
        let id = app.listen("kvm", move |e| {
            let _ = tx.send(serde_json::from_str(e.payload()).unwrap_or_default());
        });
        let since = std::time::Instant::now();
        *PROBE.lock().unwrap() = Some(portal.point(0.5, 0.0));
        async fn next(rx: &mut tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>, secs: u64) -> Option<serde_json::Value> {
            tokio::time::timeout(Duration::from_secs(secs), rx.recv()).await.ok().flatten()
        }
        let entered = next(&mut rx, u64::from(delay) / 1000 + 3).await;
        *PROBE.lock().unwrap() = None;
        let ok = match entered {
            Some(v) if v["active"] == true => {
                // ask the other side while the session runs; it may also end first (an error, or the mouse moved back)
                let (mut confirmed, mut ended) = (None::<Result<String, String>>, None::<serde_json::Value>);
                let until = std::time::Instant::now() + Duration::from_secs(3);
                while confirmed.is_none() && ended.is_none() && std::time::Instant::now() < until {
                    tokio::select! {
                        v = rx.recv() => ended = Some(v.unwrap_or_default()),
                        r = peer_report(&app, &fp) => match r {
                            Ok(t) => {
                                let line = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).map(str::to_string);
                                if line("Being driven: ").is_some_and(|d| d.starts_with("by ")) {
                                    confirmed = Some(Ok(line("Cursor: ").map_or(String::new(), |c| format!(", its cursor at {c}"))));
                                } else {
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                }
                            }
                            Err(e) => confirmed = Some(Err(e)),
                        },
                    }
                }
                match ended {
                    Some(v) if v["error"].is_string() => step("Crossing", "failed", v["error"].as_str().unwrap_or_default().into()),
                    // only the other side sends the cursor back: it was controlled
                    Some(_) => step("Crossing", "ok", format!("the cursor went into {alias} and came back by itself (the mouse moved back)")),
                    None => {
                        let crossed = match confirmed {
                            Some(Ok(at)) => step("Crossing", "ok", format!("the cursor went into {alias}, which confirms this computer controls it{at}")),
                            Some(Err(e)) => step("Crossing", "ok", format!("the cursor went into {alias} ({alias} couldn't confirm: {e})")),
                            None => step("Crossing", "failed", format!("the cursor left this computer, but {alias} doesn't see itself controlled")),
                        };
                        kvm::end_sessions();
                        let back = match next(&mut rx, 3).await {
                            Some(v) if v["error"].is_string() => step("Coming back", "failed", v["error"].as_str().unwrap_or_default().into()),
                            Some(_) => step("Coming back", "ok", "the cursor came back to this computer".into()),
                            None => step("Coming back", "failed", "the session didn't end within 3 s: use the tray's Disconnect, or Ctrl+Alt+Esc".into()),
                        };
                        crossed && back
                    }
                }
            }
            _ => {
                let e = LAST_CROSSING.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() <= since.elapsed() + Duration::from_secs(30)).map(|(e, _)| e.clone());
                step("Crossing", "failed", e.unwrap_or_else(|| format!("the cursor at {alias}'s edge didn't cross: copy the diagnostics (About) and send them")))
            }
        };
        app.unlisten(id);
        ok
    };
    journal!("troubleshoot: {}", if ok { "everything works" } else { "stopped at a failure" });
    steps
}

/// Windows: allow Tenkai inbound on every network profile (one UAC prompt). The first-run firewall
/// prompt often only allows Public or Private, and Windows marks new networks Public. Earlier inbound
/// rules for this exe go first: a Block one (prompt cancelled) would win over the allow.
#[tauri::command]
pub async fn allow_firewall() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let program = format!("dir=in program=\"{}\"", exe.display());
        let args = format!("/c netsh advfirewall firewall delete rule name=all {program} & netsh advfirewall firewall add rule name=Tenkai action=allow profile=any {program}");
        // Start-Process throws when the UAC prompt is declined → exit 1
        let script = format!("$p = Start-Process cmd -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '{}'; exit $p.ExitCode", args.replace('\'', "''"));
        let out = powershell(script).await?;
        return if out.status.success() { Ok(()) } else { Err("Windows Firewall was not changed".into()) };
    }
    #[allow(unreachable_code)]
    Err("Only needed on Windows".into())
}

/// Windows: this exe's inbound firewall rules: `blocked` (any Block rule), `allowed` (an Allow on every profile) or `none`.
#[tauri::command]
pub async fn firewall_status() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // the firewall COM API: Get-NetFirewall* takes ~8 s
        let script = format!(
            "$r = @((New-Object -ComObject HNetCfg.FwPolicy2).Rules | ? {{ $_.ApplicationName -eq '{}' -and $_.Direction -eq 1 -and $_.Enabled }}); \
             if ($r | ? Action -eq 0) {{ 'blocked' }} elseif ($r | ? {{ $_.Action -eq 1 -and ($_.Profiles -band 7) -eq 7 }}) {{ 'allowed' }} else {{ 'none' }}",
            exe.display().to_string().replace('\'', "''")
        );
        let out = powershell(script).await?;
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    #[allow(unreachable_code)]
    Err("Only needed on Windows".into())
}

/// Windows: the lock screen service (`platform::lockscreen`). `on` installs (or refreshes) / removes it, one UAC
/// prompt; returns whether it's installed now.
#[tauri::command]
pub async fn lock_screen(on: Option<bool>) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use base64::Engine;
        let target = platform::lockscreen::installed_exe();
        if let Some(on) = on {
            let q = |p: &std::path::Path| p.display().to_string().replace('\'', "''");
            let (svc, exe, dir) = (platform::lockscreen::SERVICE, q(&target), q(target.parent().unwrap()));
            let script = if on {
                let src = q(&std::env::current_exe().map_err(|e| e.to_string())?);
                format!(
                    "$ErrorActionPreference = 'Stop'; Stop-Service {svc} -EA 0; New-Item -ItemType Directory -Force '{dir}' | Out-Null; Copy-Item -Force '{src}' '{exe}'; \
                     if (-not (Get-Service {svc} -EA 0)) {{ New-Service {svc} -BinaryPathName '\"{exe}\" --secure-service' -DisplayName 'Tenkai lock screen input' -StartupType Automatic | Out-Null }}; Start-Service {svc}"
                )
            } else {
                format!("Stop-Service {svc} -EA 0; sc.exe delete {svc} | Out-Null; Start-Sleep 1; Remove-Item -Recurse -Force '{dir}' -EA 0; exit 0")
            };
            let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let b64 = base64::engine::general_purpose::STANDARD.encode(utf16);
            // Start-Process throws when the UAC prompt is declined
            powershell(format!("$p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-EncodedCommand','{b64}'; exit $p.ExitCode")).await?;
            journal!("lock screen service {}: now {}", if on { "install" } else { "removal" }, if target.exists() { "installed" } else { "absent" });
            if target.exists() != on {
                return Err(if on { "Lock screen control was not turned on" } else { "Lock screen control was not turned off" }.into());
            }
        }
        return Ok(target.exists());
    }
    #[allow(unreachable_code)]
    {
        let _ = on;
        Err("Only on Windows".into())
    }
}

#[cfg(target_os = "windows")]
async fn powershell(script: String) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    tauri::async_runtime::spawn_blocking(move || std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).creation_flags(CREATE_NO_WINDOW).output())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Let Tenkai send input: macOS Accessibility (prompt + its pane).
#[tauri::command]
pub async fn allow_input() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return tauri::async_runtime::spawn_blocking(platform::allow_input).await.map_err(|e| e.to_string())?;
    #[allow(unreachable_code)]
    Err("Only needed on macOS".into())
}

/// Open a web page in the default browser.
#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https links".into());
    }
    let _ = app;
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("explorer").arg(&url).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    r.map(drop).map_err(|e| e.to_string())
}

/// The last crossing that failed and when, for `diagnostics`.
static LAST_CROSSING: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

/// `troubleshoot`'s live test: while set, the tracker sees the cursor at this point (button up) instead of the real one.
#[cfg(desktop)]
pub(crate) static PROBE: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// The reason a crossing failed, as a notification: the main window showing it is usually hidden.
/// The same reason again within 30 s stays quiet (the cursor keeps pushing the edge).
pub(crate) fn crossing_failed(app: &AppHandle, error: String) {
    use tauri_plugin_notification::NotificationExt;
    let mut last = LAST_CROSSING.lock().unwrap();
    if last.as_ref().is_some_and(|(e, at)| *e == error && at.elapsed() < Duration::from_secs(30)) {
        return;
    }
    journal!("couldn't cross: {error}");
    let _ = app.notification().builder().title("Tenkai couldn't move over").body(&error).show();
    *last = Some((error, std::time::Instant::now()));
}


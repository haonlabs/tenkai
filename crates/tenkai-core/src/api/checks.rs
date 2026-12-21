// Modified for Tenkai (2026).

//! Connection checks, diagnostics, troubleshoot, firewall, lock screen, `open_url`.
//!
//! Moved out of the old Tauri app's `checks.rs` (piece C2d): those commands were one-line wrappers
//! around these `Core` methods, so the GPUI move did not change behaviour.

use crate::{
    api::session::{last_crossing, reset_last_crossing, PROBE},
    event::Event,
    journal, kvm,
    network::{
        discovery::{self, DeviceInfo},
        secure,
    },
    platform::Rect,
    state::{portal_label, DRIVING, PORTS},
    Core,
};
use std::{collections::HashMap, net::SocketAddr, sync::atomic::Ordering, time::Duration};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Probe {
    pub ok: bool,
    /// round trip
    pub ms: Option<u32>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Check {
    pub kvm: Probe,
    pub transfer: Probe,
    /// what to do about a failed probe
    pub hint: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Step {
    pub title: &'static str,
    /// "ok", "fixed" (was wrong, put right here) or "failed"
    pub result: &'static str,
    pub detail: String,
}

impl Core {
    /// Can this device reach `fingerprint` right now, on the input link and the file link; if not, what to do.
    pub async fn check_device(&self, fingerprint: String) -> Result<Check, String> {
        let (peer, (alias, os, heard)) = {
            let s = self.state.lock().unwrap();
            if !s.settings.is_paired(&fingerprint) && !s.peers.contains_key(&fingerprint) {
                return Err("that device isn't paired or nearby".into());
            }
            (s.peers.get(&fingerprint).cloned(), s.who(&fingerprint))
        };
        let tls = self.tls.clone();
        let rtt = |port: fn(&DeviceInfo) -> u16| {
            let (tls, fp, to) = (
                tls.clone(),
                fingerprint.clone(),
                peer.as_ref()
                    .map(|p| SocketAddr::new(p.addr, port(&p.info))),
            );
            async move {
                let to = to.ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::NotFound, "never heard on the network")
                })?;
                tokio::time::timeout(Duration::from_secs(5), tls.rtt(to, &fp))
                    .await
                    .unwrap_or_else(|_| Err(std::io::ErrorKind::HostUnreachable.into()))
            }
        };
        let (k, t) = tokio::join!(rtt(|i| i.kvm_port), rtt(|i| i.transfer_port));
        // another device answering says more than any network hint
        let hint = [&k, &t]
            .into_iter()
            .find_map(|r| r.as_ref().err())
            .map(|e| {
                if e.to_string() == secure::WRONG_DEVICE {
                    kvm::explain(e, &alias, &os, "")
                } else {
                    kvm::hint(std::env::consts::OS, &os, &alias, heard)
                }
            });
        let probe = |r: std::io::Result<Duration>| match r {
            Ok(d) => Probe {
                ok: true,
                ms: Some(d.as_millis() as u32),
                error: None,
            },
            Err(e) if e.kind() == std::io::ErrorKind::HostUnreachable => Probe {
                ok: false,
                ms: None,
                error: Some("no answer".into()),
            },
            Err(e) => Probe {
                ok: false,
                ms: None,
                error: Some(e.to_string()),
            },
        };
        Ok(Check {
            kvm: probe(k),
            transfer: probe(t),
            hint,
        })
    }

    /// Plain-text report for support: this device, what it hears, its pairings, layout, screens, state right now
    /// and the log's tail. No keys.
    pub fn report(&self) -> String {
        use std::fmt::Write;
        let me = (*self.me.borrow()).clone();
        let screens = self.host.screens();
        // Window geometry is answered by the host's main thread. Read it before taking the state lock, so a slow or
        // hung main thread can never deadlock against a holder of that lock (the 2026-12-09 hang candidate).
        let geometry: HashMap<String, String> = {
            let fps: Vec<String> = self
                .state
                .lock()
                .unwrap()
                .settings
                .portals
                .keys()
                .cloned()
                .collect();
            fps.into_iter()
                .filter_map(|fp| {
                    let (x, y, w, h) = self.host.window_geometry(&portal_label(&fp))?;
                    Some((fp, format!("{x},{y} {w}×{h}")))
                })
                .collect()
        };
        let s = self.state.lock().unwrap();
        let yes = |b: bool| if b { "yes" } else { "no" };
        let rect = |r: &Rect| format!("{},{} {}×{}", r.x, r.y, r.w, r.h);
        let mut r = format!(
            "Tenkai {} · {} {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(
            r,
            "This device: {} ({}…), controllable: {}",
            me.alias,
            &me.fingerprint[..me.fingerprint.len().min(12)],
            yes(me.controllable)
        );
        let ips: Vec<String> = discovery::local_ipv4()
            .iter()
            .map(|ip| ip.to_string())
            .collect();
        let _ = writeln!(r, "IPs: {}", ips.join(", "));
        let _ = writeln!(
            r,
            "Ports (UDP): discovery {}, telemetry {}, transfer {}, kvm {}",
            discovery::PORT,
            PORTS.0,
            PORTS.1,
            PORTS.2
        );
        let _ = writeln!(r, "Heard on the network:");
        for p in s.peers.values() {
            let (i, paired) = (&p.info, s.settings.is_paired(&p.info.fingerprint));
            let heard = p.seen.elapsed().as_secs();
            let _ = writeln!(
                r,
                "  {} · {} · {} · proto {} · controllable {} · available {} · {heard} s ago · {}",
                i.alias,
                i.os,
                p.addr,
                i.proto,
                yes(i.controllable),
                yes(i.available),
                if paired { "paired" } else { "not paired" }
            );
        }
        let offline: Vec<&str> = s
            .settings
            .paired
            .iter()
            .filter(|d| s.live_peers().all(|p| p.info.fingerprint != d.fingerprint))
            .map(|d| d.alias.as_str())
            .collect();
        let _ = writeln!(
            r,
            "Paired, offline: {}",
            if offline.is_empty() {
                "none".to_string()
            } else {
                offline.join(", ")
            }
        );
        let _ = writeln!(
            r,
            "Screens: {}",
            screens.iter().map(rect).collect::<Vec<_>>().join(" | ")
        );
        let _ = writeln!(r, "Layout:");
        for (fp, p) in &s.settings.portals {
            let window = geometry
                .get(fp)
                .map_or_else(|| "none".into(), String::clone);
            let _ = writeln!(
                r,
                "  {}: {:?} edge of {}, {:.2}–{:.2}, overlay window {window}",
                s.who(fp).0,
                p.edge,
                rect(&p.monitor),
                p.start,
                p.end
            );
        }
        let driven = s.session.as_ref().map_or("no".into(), |(fp, _)| {
            format!(
                "by {} (session loop ran {} ms ago)",
                s.who(fp).0,
                kvm::beat_age().as_millis()
            )
        });
        let _ = writeln!(
            r,
            "Being driven: {driven} · driving another device: {} · cursor lock: {}",
            yes(DRIVING.load(Ordering::SeqCst)),
            yes(kvm::LOCKED.load(Ordering::SeqCst))
        );
        if let Some(c) = self.engine.cursor() {
            let _ = writeln!(r, "Cursor: {:.0}, {:.0}", c.x, c.y);
        }
        let _ = writeln!(r, "Start with computer: {}", yes(!s.settings.manual_start));
        if let Some((e, at)) = last_crossing() {
            let _ = writeln!(r, "Last crossing error ({} s ago): {e}", at.as_secs());
        }
        let _ = write!(r, "Log (UTC):\n{}\n", journal::tail(300));
        r
    }

    /// This device's report plus every reachable paired device's, so one copy shows both sides of a problem.
    pub async fn diagnostics(&self) -> String {
        let mut r = self.report();
        if let Ok(fw) = self.firewall_status().await {
            r.insert_str(
                r.find("Log (UTC)").unwrap_or(r.len()),
                &format!("Windows Firewall: {fw}\n"),
            );
        }
        let others: Vec<(String, String)> = {
            let s = self.state.lock().unwrap();
            s.settings
                .paired
                .iter()
                .filter(|d| s.live_peers().any(|p| p.info.fingerprint == d.fingerprint))
                .map(|d| (d.fingerprint.clone(), d.alias.clone()))
                .collect()
        };
        for (fp, alias) in others {
            match self.peer_report(&fp).await {
                Ok(text) => r.push_str(&format!("\n===== {alias} =====\n{text}")),
                Err(e) => r.push_str(&format!("\n===== {alias}: no report ({e}; Tenkai before 0.9.4 doesn't send one) =====\n")),
            }
        }
        r
    }

    /// Paired device `fp`'s `report` (Diagnostics service, 0.9.4+), within 8 s.
    async fn peer_report(&self, fp: &str) -> Result<String, String> {
        use tokio::io::AsyncReadExt;
        let theirs = async {
            let to = self
                .state
                .lock()
                .unwrap()
                .addr(fp, |i| i.kvm_port)
                .ok_or("that device isn't paired or isn't on the network")?;
            let s = kvm::open(&self.tls, to, fp, kvm::Service::Diagnostics)
                .await
                .map_err(|e| self.explain(fp, &e))?;
            let mut buf = Vec::new();
            s.take(4 << 20)
                .read_to_end(&mut buf)
                .await
                .map_err(|e| e.to_string())?;
            Ok(String::from_utf8_lossy(&buf).into_owned())
        };
        tokio::time::timeout(Duration::from_secs(8), theirs)
            .await
            .unwrap_or_else(|_| Err("no answer in 8 s".into()))
    }

    /// "Troubleshoot": every reason the cursor might not cross into `fingerprint`, putting right what can be
    /// put right here, then a real crossing through its portal (tracker path), confirmed by the other side.
    /// Stops at the first failure.
    pub async fn troubleshoot(&self, fingerprint: String) -> Vec<Step> {
        let fp = fingerprint;
        let mut steps = Vec::new();
        let mut step = |title: &'static str, result: &'static str, detail: String| {
            journal!("troubleshoot: {title}: {result}, {detail}");
            steps.push(Step {
                title,
                result,
                detail,
            });
            result != "failed"
        };
        let ((alias, os, heard), paired, peer, portal, delay) = {
            let s = self.state.lock().unwrap();
            let peer = s
                .live_peers()
                .find(|p| p.info.fingerprint == fp)
                .map(|p| (p.info.clone(), p.addr));
            (
                s.who(&fp),
                s.settings.is_paired(&fp),
                peer,
                s.settings.portals.get(&fp).copied(),
                s.settings.cursor.edge_delay_ms,
            )
        };
        journal!("troubleshoot: {alias}");
        let ok = 'checks: {
            if !step(
                "Paired",
                if paired { "ok" } else { "failed" },
                if paired {
                    format!("{alias} is paired with this computer")
                } else {
                    "pair with it first".into()
                },
            ) {
                break 'checks false;
            }
            let Some((info, addr)) = peer else {
                break 'checks step(
                    "On the network",
                    "failed",
                    format!(
                        "{alias} isn't heard on this network: {}",
                        kvm::hint(std::env::consts::OS, &os, &alias, heard)
                    ),
                );
            };
            step("On the network", "ok", format!("heard at {addr}"));
            if info.proto != kvm::PROTOCOL {
                break 'checks step("Same Tenkai protocol", "failed", format!("{alias} runs a Tenkai that doesn't match this one: update both to the newest"));
            }
            if !info.controllable {
                break 'checks step(
                    "Can be controlled",
                    "failed",
                    kvm::not_controllable(&alias, &os),
                );
            }
            step(
                "Can be controlled",
                "ok",
                format!("{alias} accepts mouse and keyboard"),
            );
            match self.check_device(fp.clone()).await {
                Ok(c) if c.kvm.ok => step(
                    "Connection",
                    "ok",
                    format!("answers in {} ms", c.kvm.ms.unwrap_or(0)),
                ),
                Ok(c) => {
                    break 'checks step(
                        "Connection",
                        "failed",
                        format!(
                            "{} {}",
                            c.kvm.error.unwrap_or_default(),
                            c.hint.unwrap_or_default()
                        ),
                    )
                }
                Err(e) => break 'checks step("Connection", "failed", e),
            };
            match self.free_driven() {
                Some(by) => step("This computer is free", "fixed", format!("it was still being controlled by {by}, which blocks every crossing from here: freed it")),
                None => step("This computer is free", "ok", "not being controlled by another device".into()),
            };
            if kvm::LOCKED.swap(false, Ordering::SeqCst) {
                self.emit(Event::Lock(false));
                step(
                    "Cursor lock",
                    "fixed",
                    "cursor lock was on (Scroll Lock / F14): turned it off".into(),
                );
            } else {
                step("Cursor lock", "ok", "off".into());
            }
            let Some(portal) = portal else {
                break 'checks step("Portal", "failed", format!("{alias} isn't placed next to a screen: drag it to an edge on the layout map"));
            };
            if !self.host.screens().contains(&portal.monitor) {
                break 'checks step("Portal", "failed", format!("{alias}'s portal is on a screen that isn't connected now: place it again on the layout map"));
            }
            let _ = self.host.place_overlay(&portal_label(&fp), &portal);
            let m = portal.monitor;
            step(
                "Portal",
                "ok",
                format!(
                    "{:?} edge of the screen at {},{} ({}×{})",
                    portal.edge, m.x, m.y, m.w, m.h
                ),
            );
            if DRIVING.load(Ordering::SeqCst) {
                break 'checks step(
                    "Crossing",
                    "failed",
                    "this computer is controlling a device right now: come back first".into(),
                );
            }
            // the real path: the tracker sees the cursor resting on the portal's edge pixel and crosses
            reset_last_crossing();
            let since = std::time::Instant::now();
            *PROBE.lock().unwrap() = Some(portal.point(0.5, 0.0));
            let deadline = since + Duration::from_secs(u64::from(delay) / 1000 + 3);
            let mut entered = DRIVING.load(Ordering::SeqCst);
            while !entered && std::time::Instant::now() < deadline {
                if last_crossing().is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
                entered = DRIVING.load(Ordering::SeqCst);
            }
            *PROBE.lock().unwrap() = None;
            let ok = if let Some((e, _)) = last_crossing() {
                step("Crossing", "failed", e)
            } else if !entered {
                step("Crossing", "failed", format!("the cursor at {alias}'s edge didn't cross: copy the diagnostics (About) and send them"))
            } else {
                // ask the other side while the session runs; it may also end first (an error, or the mouse moved back)
                let (mut confirmed, mut ended) = (None::<Result<String, String>>, false);
                let until = std::time::Instant::now() + Duration::from_secs(3);
                while confirmed.is_none() && !ended && std::time::Instant::now() < until {
                    if !DRIVING.load(Ordering::SeqCst) {
                        ended = true;
                        break;
                    }
                    let left = until.saturating_duration_since(std::time::Instant::now());
                    match tokio::time::timeout(left, self.peer_report(&fp)).await {
                        Ok(Ok(t)) => {
                            let line = |k: &str| {
                                t.lines()
                                    .find_map(|l| l.strip_prefix(k))
                                    .map(str::to_string)
                            };
                            if line("Being driven: ").is_some_and(|d| d.starts_with("by ")) {
                                confirmed = Some(Ok(line("Cursor: ")
                                    .map_or(String::new(), |c| format!(", its cursor at {c}"))));
                            } else {
                                tokio::time::sleep(Duration::from_millis(200)).await;
                            }
                        }
                        Ok(Err(e)) => confirmed = Some(Err(e)),
                        Err(_) => break,
                    }
                }
                if ended {
                    match last_crossing() {
                        Some((e, _)) => step("Crossing", "failed", e),
                        // only the other side sends the cursor back: it was controlled
                        None => step("Crossing", "ok", format!("the cursor went into {alias} and came back by itself (the mouse moved back)")),
                    }
                } else {
                    let crossed = match confirmed {
                        Some(Ok(at)) => step("Crossing", "ok", format!("the cursor went into {alias}, which confirms this computer controls it{at}")),
                        Some(Err(e)) => step("Crossing", "ok", format!("the cursor went into {alias} ({alias} couldn't confirm: {e})")),
                        None => step("Crossing", "failed", format!("the cursor left this computer, but {alias} doesn't see itself controlled")),
                    };
                    kvm::end_sessions();
                    reset_last_crossing();
                    let back_deadline = std::time::Instant::now() + Duration::from_secs(3);
                    while DRIVING.load(Ordering::SeqCst)
                        && std::time::Instant::now() < back_deadline
                    {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    let back = if DRIVING.load(Ordering::SeqCst) {
                        step("Coming back", "failed", "the session didn't end within 3 s: use the tray's Disconnect, or Ctrl+Alt+Esc".into())
                    } else {
                        match last_crossing() {
                            Some((e, _)) => step("Coming back", "failed", e),
                            None => step(
                                "Coming back",
                                "ok",
                                "the cursor came back to this computer".into(),
                            ),
                        }
                    };
                    crossed && back
                }
            };
            ok
        };
        journal!(
            "troubleshoot: {}",
            if ok {
                "everything works"
            } else {
                "stopped at a failure"
            }
        );
        steps
    }

    /// Windows: allow Tenkai inbound on every network profile (one UAC prompt). The first-run firewall
    /// prompt often only allows Public or Private, and Windows marks new networks Public. Earlier inbound
    /// rules for this exe go first: a Block one (prompt cancelled) would win over the allow.
    pub async fn allow_firewall(&self) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let program = format!("dir=in program=\"{}\"", exe.display());
            let args = format!("/c netsh advfirewall firewall delete rule name=all {program} & netsh advfirewall firewall add rule name=Tenkai action=allow profile=any {program}");
            // Start-Process throws when the UAC prompt is declined → exit 1
            let script = format!("$p = Start-Process cmd -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '{}'; exit $p.ExitCode", args.replace('\'', "''"));
            let out = self.powershell(script).await?;
            return if out.status.success() {
                Ok(())
            } else {
                Err("Windows Firewall was not changed".into())
            };
        }
        #[allow(unreachable_code)]
        Err("Only needed on Windows".into())
    }

    /// Windows: this exe's inbound firewall rules: `blocked` (any Block rule), `allowed` (an Allow on every profile) or `none`.
    pub async fn firewall_status(&self) -> Result<String, String> {
        #[cfg(target_os = "windows")]
        {
            return self
                .handle()
                .spawn_blocking(crate::platform::windows_firewall_status)
                .await
                .map_err(|e| e.to_string())?;
        }
        #[allow(unreachable_code)]
        Err("Only needed on Windows".into())
    }

    /// Windows: the lock screen service (`platform::lockscreen`). `on` installs (or refreshes) / removes it, one UAC
    /// prompt; returns whether it's installed now.
    pub async fn lock_screen(&self, on: Option<bool>) -> Result<bool, String> {
        #[cfg(target_os = "windows")]
        {
            use base64::Engine;
            let target = crate::platform::lockscreen::installed_exe();
            if let Some(on) = on {
                let q = |p: &std::path::Path| p.display().to_string().replace('\'', "''");
                let (svc, exe, dir) = (
                    crate::platform::lockscreen::SERVICE,
                    q(&target),
                    q(target.parent().unwrap()),
                );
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
                self.powershell(format!("$p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-EncodedCommand','{b64}'; exit $p.ExitCode")).await?;
                journal!(
                    "lock screen service {}: now {}",
                    if on { "install" } else { "removal" },
                    if target.exists() {
                        "installed"
                    } else {
                        "absent"
                    }
                );
                if target.exists() != on {
                    return Err(if on {
                        "Lock screen control was not turned on"
                    } else {
                        "Lock screen control was not turned off"
                    }
                    .into());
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

    /// Open a web page in the default browser.
    pub fn open_url(&self, url: String) -> Result<(), String> {
        if !url.starts_with("https://") {
            return Err("only https links".into());
        }
        #[cfg(target_os = "windows")]
        let r = {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::process::Command::new("explorer")
                .arg(&url)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        };
        #[cfg(target_os = "macos")]
        let r = std::process::Command::new("open").arg(&url).spawn();
        r.map(drop).map_err(|e| e.to_string())
    }

    #[cfg(target_os = "windows")]
    async fn powershell(&self, script: String) -> Result<std::process::Output, String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        self.handle()
            .spawn_blocking(move || {
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", &script])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        network::{
            discovery::DeviceType,
            secure::{Identity, Tls},
        },
        platform::{Edge, Portal},
        settings::Settings,
        state::State,
    };
    use std::{
        collections::HashMap,
        path::PathBuf,
        sync::{Arc, Mutex},
    };
    use tokio::sync::watch;

    /// Only what `report` and `check_device` touch; anything else is a test bug.
    struct TestHost;
    impl crate::Host for TestHost {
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
        fn close_window(&self, _: &str) {}
    }

    fn harness() -> Arc<Core> {
        let state: crate::SharedState = Arc::new(Mutex::new(State {
            settings: Settings::default(),
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: crate::BAND.into(),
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
        Arc::new(Core::new(Arc::new(TestHost), state, me, tls))
    }

    #[test]
    fn check_device_rejects_a_device_that_is_neither_paired_nor_nearby() {
        let core = harness();
        let err = core
            .handle()
            .block_on(async { core.check_device("unknown".into()).await.unwrap_err() });
        assert_eq!(err, "that device isn't paired or nearby");
    }

    #[test]
    fn report_names_this_device_and_carries_the_log_tail() {
        let core = harness();
        let r = core.report();
        assert!(r.starts_with("Tenkai "), "{r}");
        assert!(r.contains("This device: test ("), "{r}");
        assert!(r.contains("Heard on the network:"), "{r}");
        assert!(r.contains("Log (UTC):"), "{r}");
    }

    #[test]
    fn report_includes_peer_availability() {
        use crate::network::discovery::{DeviceType, Peer};
        let core = harness();
        let peer = Peer {
            info: DeviceInfo {
                alias: "sleepy".into(),
                device_type: DeviceType::Desktop,
                os: "macos".into(),
                fingerprint: "fp".into(),
                aspect_ratio: 1.6,
                telemetry_port: 1,
                transfer_port: 2,
                kvm_port: 3,
                proto: kvm::PROTOCOL,
                mac: None,
                controllable: true,
                available: false,
                text: true,
            },
            addr: "192.168.1.2".parse().unwrap(),
            seen: std::time::Instant::now(),
        };
        core.state.lock().unwrap().peers.insert("fp".into(), peer);
        let r = core.report();
        assert!(r.contains("controllable yes · available no"), "{r}");
    }

    #[test]
    fn open_url_only_takes_https() {
        let core = harness();
        assert_eq!(
            core.open_url("http://example.com".into()).unwrap_err(),
            "only https links"
        );
    }
}

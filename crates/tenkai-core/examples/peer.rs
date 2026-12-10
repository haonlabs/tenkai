// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! Headless driver for one Tenkai install, to exercise a paired peer without its UI.
//!
//! It is the same `Core` the GPUI app builds, with a stub `Host` (no windows, no tray) and the
//! identity from a COPY of the data folder. Every `Event` is printed as `EVT …`.
//!
//! ```text
//! cargo run -p tenkai-core --example peer -- <data-copy> status
//! cargo run -p tenkai-core --example peer -- <data-copy> send <path…> [--cancel-after-ms 3000]
//! cargo run -p tenkai-core --example peer -- <data-copy> clip "<text>"
//! cargo run -p tenkai-core --example peer -- <data-copy> image <picture.png>
//! cargo run -p tenkai-core --example peer -- <data-copy> ps <script.ps1>
//! cargo run -p tenkai-core --example peer -- <data-copy> cmd "hostname"
//! cargo run -p tenkai-core --example peer -- <data-copy> mirror 30
//! cargo run -p tenkai-core --example peer -- <data-copy> dav [PROPFIND|GET|PUT|DELETE] /path
//! cargo run -p tenkai-core --example peer -- <data-copy> diag
//! ```
//!
//! Run it with the app quit: it owns UDP 53318 and the identity while it runs.

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use base64::Engine;
use tenkai_core::{
    api::transfers,
    journal,
    kvm::{self, Msg},
    network::{
        discovery::{DeviceInfo, DeviceType, Peer},
        secure::{Identity, Tls},
        transfer::{self, TransferEvent},
    },
    platform::{self, Edge, Rect},
    settings::Settings,
    Core, Event, Host, State,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::mpsc::UnboundedReceiver,
};

// --- what the event printer reports back to the command that is running ---

static SENT: AtomicUsize = AtomicUsize::new(0);
static FAILED: AtomicUsize = AtomicUsize::new(0);
static RECEIVED: AtomicUsize = AtomicUsize::new(0);
static CANCEL_FIRED: AtomicBool = AtomicBool::new(false);
static CANCEL_AFTER_MS: AtomicU64 = AtomicU64::new(0);
static CANCEL_NAME: Mutex<Option<String>> = Mutex::new(None);
static LAST_DECILE: AtomicU64 = AtomicU64::new(0);

struct StubHost {
    screens: Vec<Rect>,
    cache: PathBuf,
}

impl Host for StubHost {
    fn screens(&self) -> Vec<Rect> {
        self.screens.clone()
    }
    fn open_overlay(&self, _: &str, _: Option<String>, _: Edge) -> Result<(), String> {
        Ok(())
    }
    fn place_overlay(&self, _: &str, _: &tenkai_core::platform::Portal) -> Result<(), String> {
        Ok(())
    }
    fn set_click_through(&self, _: &str, _: bool) {}
    fn hide_window(&self, _: &str) {}
    fn show_main(&self) {}
    fn refresh_tray(&self) {}
    fn close_window(&self, _: &str) {}
    fn cache_dir(&self) -> PathBuf {
        self.cache.clone()
    }
    fn download_dir(&self) -> PathBuf {
        self.cache.join("Downloads")
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(
        args.next()
            .expect("usage: peer <data-copy> <command> [args]"),
    );
    let command = args.next().unwrap_or_else(|| "status".into());
    let rest: Vec<String> = args.collect();

    let settings = Settings::load(&dir);
    let paired = settings
        .paired
        .first()
        .map(|d| d.fingerprint.clone())
        .expect("the data copy has a paired device");
    let cache = std::env::temp_dir().join("tenkai-peer-cache");
    let _ = std::fs::create_dir_all(&cache);
    journal::init(&dir);

    let identity = Identity::load_or_create(&dir);
    let tls = Arc::new(Tls::new(&identity));
    // a second endpoint for raw KVM frames (the Core's own TLS is private to Core)
    let raw = Tls::new(&Identity::load_or_create(&dir));
    let me = device_info(&tls);
    println!(
        "DRIVER as {} ({}) · peer {} ({})",
        me.alias,
        &me.fingerprint[..12],
        settings.paired[0].alias,
        &paired[..12]
    );

    let screens = screens(&settings);
    let shared: tenkai_core::SharedState = Arc::new(Mutex::new(State {
        settings,
        peers: HashMap::new(),
        last_y: 0.0,
        session: None,
        hover: None,
        handoff: false,
        carry: Default::default(),
        carry_window: tenkai_core::BAND.into(),
        pending: HashMap::new(),
        next_request: 0,
        recent: Vec::new(),
        outbox: Vec::<PathBuf>::new(),
    }));
    let (me_tx, _) = tokio::sync::watch::channel(me.clone());
    let core = Arc::new(Core::new(
        Arc::new(StubHost { screens, cache }),
        shared,
        me_tx,
        tls,
    ));
    if let Some(events) = core.take_events() {
        spawn_logger(&core, events);
    }
    let rt = core.handle();

    if command != "report" && wait_peer(&core, &paired, 15).is_none() {
        println!("TEST discovery failed: {paired} not heard in 15 s");
        return;
    }

    match command.as_str() {
        "status" => {
            for p in core.peers() {
                println!(
                    "PEER {} · {} · {} · proto {} · controllable {} · fp {}",
                    p.info.alias,
                    p.info.os,
                    p.addr,
                    p.info.proto,
                    p.info.controllable,
                    &p.info.fingerprint[..12]
                );
            }
            match rt.block_on(core.check_device(paired.clone())) {
                Ok(c) => println!("TEST handshake {}", serde_json::to_string(&c).unwrap()),
                Err(e) => println!("TEST handshake failed: {e}"),
            }
        }
        "report" => println!("{}", core.report()),
        "diag" => println!("{}", rt.block_on(core.diagnostics())),
        "send" => send(&core, &rt, &paired, &rest),
        "clip" => {
            let text = rest.join(" ");
            if text.is_empty() {
                println!("TEST nothing to copy");
                return;
            }
            platform::set_clipboard_text(&text);
            let to = addr(&core, &paired, |i| i.kvm_port);
            let Some(to) = to else {
                println!("TEST no kvm address for {paired}");
                return;
            };
            match rt.block_on(kvm_clipboard(&raw, to, &paired, &text)) {
                Ok(()) => println!("TEST clipboard text sent ({} bytes)", text.len()),
                Err(e) => println!("TEST clipboard text failed: {e}"),
            }
        }
        "image" => {
            let Some(path) = rest.first() else {
                println!("TEST no picture");
                return;
            };
            let (w, h, rgba) = match picture(Path::new(path)) {
                Ok(p) => p,
                Err(e) => {
                    println!("TEST picture: {e}");
                    return;
                }
            };
            let px = |x: usize, y: usize| -> u32 {
                let i = (y * w + x) * 4;
                let b = &rgba[i..i + 4];
                ((b[3] as u32) << 24) | ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32
            };
            println!(
                "IMG_SRC={w}x{h} P0={:#x} P128={:#x} P255={:#x}",
                px(0, 0),
                px(128, 128),
                px(w - 1, h - 1)
            );
            platform::set_clipboard_image(w, h, rgba);
            let to = addr(&core, &paired, |i| i.transfer_port);
            let Some(to) = to else {
                println!("TEST no transfer address for {paired}");
                return;
            };
            core.sync_clipboard(to, paired.clone());
            println!("TEST clipboard picture handed to the crossing");
            std::thread::sleep(Duration::from_secs(5));
            println!("TEST clipboard picture done");
        }
        "ps" => {
            let Some(path) = rest.first() else {
                println!("TEST no script");
                return;
            };
            let script = std::fs::read_to_string(path).unwrap_or_default();
            let nonce = nonce();
            let full = format!("{script}\nWrite-Output ('__END_' + '{nonce}')\n");
            let utf16: Vec<u8> = full.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let b64 = base64::engine::general_purpose::STANDARD.encode(utf16);
            let line = format!("powershell -NoProfile -NonInteractive -EncodedCommand {b64}");
            shell(
                &core,
                &rt,
                &paired,
                &line,
                &format!("__END_{nonce}"),
                1,
                120,
            );
        }
        "cmd" => {
            let nonce = nonce();
            // the marker on its own short line: the echo of it plus its output are the two hits
            let line = format!("{}\r echo __END_{nonce}__", rest.join(" "));
            shell(
                &core,
                &rt,
                &paired,
                &line,
                &format!("__END_{nonce}__"),
                2,
                120,
            );
        }
        "mirror" => {
            let secs: u64 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(15);
            if let Err(e) = rt.block_on(core.set_mirroring(paired.clone(), true)) {
                println!("TEST mirroring failed: {e}");
                return;
            }
            println!("TEST mirroring on for {secs} s");
            std::thread::sleep(Duration::from_secs(secs));
            let _ = rt.block_on(core.set_mirroring(paired.clone(), false));
            println!("TEST mirroring off");
        }
        // mirroring on, then raise a toast on the peer from inside the same run
        "notify" => {
            let secs: u64 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(25);
            if let Err(e) = rt.block_on(core.set_mirroring(paired.clone(), true)) {
                println!("TEST mirroring failed: {e}");
                return;
            }
            println!("TEST mirroring on for {secs} s");
            if let Some(path) = rest.get(1) {
                let script = std::fs::read_to_string(path).unwrap_or_default();
                let nonce = nonce();
                let full = format!("{script}\nWrite-Output ('__END_' + '{nonce}')\n");
                let utf16: Vec<u8> = full.encode_utf16().flat_map(u16::to_le_bytes).collect();
                let b64 = base64::engine::general_purpose::STANDARD.encode(utf16);
                let (core2, fp2, marker) = (core.clone(), paired.clone(), format!("__END_{nonce}"));
                core.handle().spawn(async move {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    let Some((id, mut out)) = shell_open(&core2, &fp2).await else {
                        return;
                    };
                    tenkai_core::shell::write(
                        id,
                        format!("powershell -NoProfile -NonInteractive -EncodedCommand {b64}\r"),
                    );
                    let (mut seen, mut answered) = (Vec::new(), false);
                    let _ = tokio::time::timeout(Duration::from_secs(25), async {
                        while let Some(chunk) = out.recv().await {
                            if chunk.is_empty() {
                                break;
                            }
                            if !answered && chunk.windows(4).any(|w| w == b"\x1b[6n") {
                                answered = true;
                                tenkai_core::shell::write(id, "\x1b[1;1R".into());
                            }
                            seen.extend_from_slice(&chunk);
                            if count(&seen, marker.as_bytes()) > 0 {
                                break;
                            }
                        }
                    })
                    .await;
                    println!(
                        "NOTIFY SHELL begin\n{}\nNOTIFY SHELL end",
                        String::from_utf8_lossy(&seen)
                    );
                    tenkai_core::shell::close(id);
                });
            }
            std::thread::sleep(Duration::from_secs(secs));
            let _ = rt.block_on(core.set_mirroring(paired.clone(), false));
            println!("TEST mirroring off");
        }
        "dav" => dav(&core, &rt, &paired, &rest),
        other => println!("unknown command {other}"),
    }

    // let the logger flush the last events
    std::thread::sleep(Duration::from_millis(300));
}

fn nonce() -> String {
    format!(
        "{:x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    )
}

fn device_info(tls: &Tls) -> DeviceInfo {
    DeviceInfo {
        alias: tenkai_core::api::device::alias(),
        device_type: DeviceType::Desktop,
        os: std::env::consts::OS.into(),
        fingerprint: tls.me.clone(),
        aspect_ratio: 3600.0 / 2338.0,
        telemetry_port: tenkai_core::PORTS.0,
        transfer_port: tenkai_core::PORTS.1,
        kvm_port: tenkai_core::PORTS.2,
        proto: kvm::PROTOCOL,
        mac: None,
        controllable: false, // this driver can't capture input: it isn't the signed app
        text: true,
    }
}

fn screens(settings: &Settings) -> Vec<Rect> {
    settings
        .portals
        .values()
        .next()
        .map(|p| vec![p.monitor])
        .unwrap_or_else(|| {
            vec![Rect {
                x: 0.0,
                y: 0.0,
                w: 3600.0,
                h: 2338.0,
            }]
        })
}

fn addr(core: &Arc<Core>, fp: &str, port: impl Fn(&DeviceInfo) -> u16) -> Option<SocketAddr> {
    core.state.lock().unwrap().addr(fp, port)
}

fn wait_peer(core: &Arc<Core>, fp: &str, secs: u64) -> Option<Peer> {
    core.start_discovery();
    let until = std::time::Instant::now() + Duration::from_secs(secs);
    while std::time::Instant::now() < until {
        if let Some(p) = core.state.lock().unwrap().peers.get(fp).cloned() {
            return Some(p);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn spawn_logger(core: &Arc<Core>, mut events: UnboundedReceiver<Event>) {
    core.handle().spawn(async move {
        while let Some(e) = events.recv().await {
            match &e {
                Event::Transfer(t) => {
                    report_transfer(t);
                    continue;
                }
                _ => println!("EVT {e:?}"),
            }
        }
    });
}

fn report_transfer(t: &TransferEvent) {
    match t {
        TransferEvent::Progress {
            id,
            outgoing,
            name,
            done,
            total,
        } => {
            let pct = if *total == 0 {
                100
            } else {
                (*done * 100 / *total) as u64
            };
            let decile = pct / 10;
            if decile != LAST_DECILE.swap(decile, Ordering::SeqCst) || done == total {
                println!(
                    "EVT {} {name} {done}/{total} ({pct}%)",
                    if *outgoing { "out" } else { "in" }
                );
            }
            let name_matches = CANCEL_NAME
                .lock()
                .unwrap()
                .as_deref()
                .is_none_or(|n| name.contains(n));
            if *outgoing
                && name_matches
                && !CANCEL_FIRED.swap(true, Ordering::SeqCst)
                && CANCEL_AFTER_MS.load(Ordering::SeqCst) > 0
            {
                let delay = CANCEL_AFTER_MS.load(Ordering::SeqCst);
                let id = *id;
                println!("TEST cancelling {name} (id {id}) after {delay} ms");
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    transfers::cancel(id);
                });
            }
        }
        TransferEvent::Sent { id } => {
            SENT.fetch_add(1, Ordering::SeqCst);
            println!("EVT sent id={id}");
        }
        TransferEvent::Failed {
            outgoing,
            name,
            error,
            ..
        } => {
            if *outgoing {
                FAILED.fetch_add(1, Ordering::SeqCst);
            }
            let side = if *outgoing { "out" } else { "in" };
            println!("EVT {side} FAILED {name}: {error}");
        }
        TransferEvent::File { path, .. } => {
            RECEIVED.fetch_add(1, Ordering::SeqCst);
            println!("EVT received {}", path.display());
        }
        TransferEvent::ClipImage { png } => println!("EVT clipboard picture {} bytes", png.len()),
        other => println!("EVT {other:?}"),
    }
}

fn send(core: &Arc<Core>, rt: &tokio::runtime::Handle, fp: &str, rest: &[String]) {
    let mut paths = Vec::new();
    let mut cancel_after = 0u64;
    let mut cancel_name = None;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--cancel-after-ms" => {
                i += 1;
                cancel_after = rest.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
            }
            "--cancel-name" => {
                i += 1;
                cancel_name = rest.get(i).cloned();
            }
            p => paths.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if paths.is_empty() {
        println!("TEST nothing to send");
        return;
    }
    let files = transfer::expand(&paths);
    println!(
        "TEST sending {} file(s), {} bytes",
        files.len(),
        files
            .iter()
            .filter_map(|(p, _)| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum::<u64>()
    );
    SENT.store(0, Ordering::SeqCst);
    FAILED.store(0, Ordering::SeqCst);
    CANCEL_FIRED.store(false, Ordering::SeqCst);
    CANCEL_AFTER_MS.store(cancel_after, Ordering::SeqCst);
    *CANCEL_NAME.lock().unwrap() = cancel_name;
    match rt.block_on(core.send_paths(fp.to_string(), paths)) {
        Ok(()) => {}
        Err(e) => {
            println!("TEST send failed: {e}");
            return;
        }
    }
    let until = std::time::Instant::now() + Duration::from_secs(600);
    while SENT.load(Ordering::SeqCst) + FAILED.load(Ordering::SeqCst) < files.len() {
        if std::time::Instant::now() > until {
            println!(
                "TEST timed out: {} sent, {} failed of {}",
                SENT.load(Ordering::SeqCst),
                FAILED.load(Ordering::SeqCst),
                files.len()
            );
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!(
        "TEST send finished: {} sent, {} failed of {}",
        SENT.load(Ordering::SeqCst),
        FAILED.load(Ordering::SeqCst),
        files.len()
    );
}

fn picture(path: &Path) -> Result<(usize, usize, Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let img = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let rgba = img.into_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    Ok((w, h, rgba.into_raw()))
}

async fn read_msg(s: &mut (impl tokio::io::AsyncRead + Unpin)) -> std::io::Result<Msg> {
    let mut b = [0u8; 9];
    s.read_exact(&mut b).await?;
    Msg::decode(&b).ok_or_else(|| std::io::Error::other("bad kvm frame"))
}

async fn kvm_clipboard(raw: &Tls, to: SocketAddr, fp: &str, text: &str) -> Result<(), String> {
    let (mut s, _) = raw.connect(to, Some(fp)).await.map_err(|e| e.to_string())?;
    // as if the cursor had crossed into the peer: it takes over its input from here
    s.write_all(
        &Msg::Enter {
            edge: Edge::Left,
            y: 0.5,
            dwell: 150,
        }
        .encode(),
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut frame = Msg::Clipboard {
        len: text.len() as u32,
    }
    .encode()
    .to_vec();
    frame.extend_from_slice(text.as_bytes());
    s.write_all(&frame).await.map_err(|e| e.to_string())?;
    s.flush().await.map_err(|e| e.to_string())?;
    println!("TEST clipboard frame sent");
    // let the peer put it on its clipboard (and pass the cooldown after the cursor arrived)
    tokio::time::sleep(Duration::from_millis(500)).await;
    // push the peer's cursor out through its entry edge (its right one) so it hands control back:
    // hand_back sends the clipboard from its OS first, which proves what it holds
    for _ in 0..8 {
        let w = s
            .write_all(&Msg::Input(platform::InputEvent::Move { dx: 400, dy: 0 }).encode())
            .await;
        if let Err(e) = w {
            // it already returned control and stopped reading: the answer is waiting on the read side
            println!("TEST moves stopped early: {e}");
            break;
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    let mut got_clipboard = false;
    let until = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let left = until.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            let _ = s.write_all(&Msg::Leave.encode()).await;
            return Err("the peer didn't return control".into());
        }
        match tokio::time::timeout(left, read_msg(&mut s)).await {
            Ok(Ok(Msg::Return { y })) => {
                println!(
                    "TEST peer returned control at y={y:.2} (clipboard back: {got_clipboard})"
                );
                return Ok(());
            }
            Ok(Ok(Msg::Refuse(r))) => return Err(format!("refused: {r:?}")),
            Ok(Ok(Msg::Clipboard { len })) => {
                let mut b = vec![0u8; len as usize];
                s.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                got_clipboard = true;
                println!(
                    "TEST peer clipboard back: {:?}",
                    String::from_utf8_lossy(&b)
                );
            }
            Ok(Ok(m)) => {
                println!("TEST frame {m:?}");
                continue;
            }
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => return Err("the peer didn't return control".into()),
        }
    }
}

fn shell(
    core: &Arc<Core>,
    rt: &tokio::runtime::Handle,
    fp: &str,
    line: &str,
    marker: &str,
    want_marker: usize,
    timeout_secs: u64,
) {
    let Some((id, mut out)) = rt.block_on(shell_open(core, fp)) else {
        return;
    };
    tenkai_core::shell::write(id, format!("{line}\r"));
    let mut seen = Vec::new();
    let mut answered = false;
    let until = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    rt.block_on(async {
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                println!("TEST shell timed out");
                break;
            }
            match tokio::time::timeout(left, out.recv()).await {
                Ok(Some(chunk)) => {
                    if chunk.is_empty() {
                        break; // the session ended
                    }
                    if !answered && chunk.windows(4).any(|w| w == b"\x1b[6n") {
                        answered = true;
                        tenkai_core::shell::write(id, "\x1b[1;1R".into());
                    }
                    seen.extend_from_slice(&chunk);
                    if count(&seen, marker.as_bytes()) >= want_marker {
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => break,
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    });
    tenkai_core::shell::close(id);
    println!("SHELL begin\n{}\nSHELL end", String::from_utf8_lossy(&seen));
}

async fn shell_open(
    core: &Arc<Core>,
    fp: &str,
) -> Option<(u64, tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>)> {
    match tenkai_core::shell::open(core, fp.to_string(), 200, 50).await {
        Ok(x) => Some(x),
        Err(e) => {
            println!("TEST remote terminal failed: {e}");
            None
        }
    }
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() || hay.len() < needle.len() {
        return 0;
    }
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

fn dav(core: &Arc<Core>, rt: &tokio::runtime::Handle, fp: &str, rest: &[String]) {
    let method = rest.first().cloned().unwrap_or_else(|| "PROPFIND".into());
    let path = rest.get(1).cloned().unwrap_or_else(|| "/".into());
    let body = rest.get(2).cloned().unwrap_or_default();
    let request = match method.as_str() {
        "PROPFIND" => format!(
            "PROPFIND {path} HTTP/1.1\r\nHost: x\r\nDepth: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ),
        "PUT" => format!(
            "PUT {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
        _ => format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
    };
    let r = rt.block_on(async {
        let mut s = core.open_service(fp, kvm::Service::Files).await?;
        s.write_all(request.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), s.read_to_end(&mut out)).await;
        Ok::<_, String>(out)
    });
    match r {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out);
            let head: String = text.chars().take(1200).collect();
            println!("DAV begin\n{head}\nDAV end");
        }
        Err(e) => println!("TEST shared folder failed: {e}"),
    }
}

// Modified for Tenkai (2026).
//! Hear one computer's sound on the other, or use its microphone. The owner captures what it plays
//! (system output loopback: WASAPI loopback on Windows, a CoreAudio process tap on macOS 14.6+, both via
//! cpal) or its default input device, and streams raw PCM; the listener plays sound on its default
//! output and a microphone into a virtual cable (VB-CABLE / BlackHole) that call apps pick as their
//! mic, both through a small jitter buffer.
//!
//! Wire format on the authenticated stream (owner → listener, little-endian; the listener sends
//! nothing, so any byte or EOF from it means it hung up):
//! ```text
//! header  b"LKSN" | rate u32 (8000..=384000) | channels u8 (1..=8)
//! chunk   frames u16 (1..=MAX_FRAMES) | frames * channels i16, interleaved
//! ```

use crate::{event::Event, kvm::Service, network::secure::Stream, platform, Core};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample, StreamConfig,
};
use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{
        atomic::{AtomicU64, AtomicU8, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};

const MAGIC: &[u8; 4] = b"LKSN";
const MAX_FRAMES: usize = 4096;
/// Captured chunks waiting for the network (~10 ms each); when full, new audio is dropped.
const QUEUE: usize = 8;
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
const JITTER_MS: usize = 80;
const MAX_BEHIND_MS: usize = 300;

/// Reference-counted tracker for muting the sharing device's local output while one or more paired
/// devices are listening to its sound. Pure state machine so tests can cover all transitions
/// without audio hardware.
struct MuteTracker<G> {
    active: usize,
    saved: Option<G>,
}

impl<G> MuteTracker<G> {
    const fn new() -> Self {
        Self {
            active: 0,
            saved: None,
        }
    }

    /// Acquire a mute lease. Calls `mute` only on the 0 → 1 transition.
    fn acquire(&mut self, mute: impl FnOnce() -> Result<G, String>) -> Result<(), String> {
        if self.active == 0 {
            self.saved = Some(mute()?);
        }
        self.active += 1;
        Ok(())
    }

    /// Release a mute lease. Calls `restore` only on the 1 → 0 transition.
    fn release(&mut self, restore: impl FnOnce(G) -> Result<(), String>) -> Result<(), String> {
        if self.active == 0 {
            return Ok(());
        }
        self.active -= 1;
        if self.active == 0 {
            if let Some(saved) = self.saved.take() {
                return restore(saved);
            }
        }
        Ok(())
    }
}

static LOCAL_MUTE: Mutex<MuteTracker<platform::OutputMute>> = Mutex::new(MuteTracker::new());

/// RAII lease on local output mute; restores local playback when the last active lease drops.
struct MuteGuard;

impl MuteGuard {
    fn acquire() -> Option<Self> {
        match lock(&LOCAL_MUTE).acquire(platform::mute_local_output) {
            Ok(()) => Some(Self),
            Err(e) => {
                journal!("sound: couldn't mute local output while sharing: {e}");
                None
            }
        }
    }
}

impl Drop for MuteGuard {
    fn drop(&mut self) {
        if let Err(e) = lock(&LOCAL_MUTE).release(platform::restore_local_output) {
            journal!("sound: couldn't restore local output after sharing: {e}");
        }
    }
}

/// Active `Service::Sound` servers: `(id, peer_fingerprint, cancel_tx)`. Dropping a sender or
/// sending `()` stops the matching `serve` loop and restores local playback.
static SERVING_SOUND: Mutex<Vec<(u64, String, oneshot::Sender<()>)>> = Mutex::new(Vec::new());

/// Stops active sound-sharing streams: all of them (`None`, when sharing sound is turned off) or
/// only those serving `fingerprint` (`Some(fp)`, when that device is unpaired).
pub fn stop_serving_sound(fingerprint: Option<&str>) {
    let mut active = lock(&SERVING_SOUND);
    let mut i = 0;
    while i < active.len() {
        if fingerprint.is_none_or(|fp| active[i].1 == fp) {
            let (_, _, tx) = active.swap_remove(i);
            let _ = tx.send(());
        } else {
            i += 1;
        }
    }
}

struct ServingGuard(u64);

impl ServingGuard {
    fn register(fingerprint: String) -> (Self, oneshot::Receiver<()>) {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&SERVING_SOUND).push((id, fingerprint, tx));
        (Self(id), rx)
    }
}

impl Drop for ServingGuard {
    fn drop(&mut self) {
        lock(&SERVING_SOUND).retain(|(id, _, _)| *id != self.0);
    }
}

/// Owns the capture stream and (when local output was muted via the endpoint fallback) the mute
/// lease. Field order matters: `_stream` drops first so loopback stops before speakers unmute.
struct Capture {
    _stream: cpal::Stream,
    _mute: Option<MuteGuard>,
}

/// Owner side: stream this computer's sound (or microphone, `mic`) until the listener hangs up or
/// sharing is turned off.
pub async fn serve(s: Stream, mic: bool, fingerprint: String) -> io::Result<()> {
    let (_serving, mut cancel) = if mic {
        (None, None)
    } else {
        let (guard, rx) = ServingGuard::register(fingerprint);
        (Some(guard), Some(rx))
    };
    let (tx, mut chunks) = mpsc::channel(QUEUE);
    let (etx, mut errors) = mpsc::unbounded_channel();
    let (capture, rate, channels) = off_runtime(move || capture(mic, tx, etx))
        .await
        .map_err(io::Error::other)?;
    if let Some(ref mut rx) = cancel {
        if !matches!(rx.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            return Ok(());
        }
    }
    let (mut rd, mut wr) = tokio::io::split(s);
    let mut header = MAGIC.to_vec();
    header.extend_from_slice(&rate.to_le_bytes());
    header.push(channels as u8);
    timeout(WRITE_TIMEOUT, wr.write_all(&header)).await??;
    let mut out = Vec::new();
    let mut probe = [0u8; 1];
    loop {
        tokio::select! {
            chunk = chunks.recv() => {
                let Some(chunk) = chunk else { break };
                out.clear();
                encode(&chunk, channels, &mut out);
                timeout(WRITE_TIMEOUT, wr.write_all(&out)).await??;
            }
            e = errors.recv() => return Err(io::Error::other(e.unwrap_or_default())),
            _ = rd.read(&mut probe) => break,
            _ = async {
                match cancel.as_mut() {
                    Some(rx) => { let _ = rx.await; }
                    None => std::future::pending::<()>().await,
                }
            } => break,
        }
    }
    drop(capture);
    Ok(())
}

/// Starts capture of the default input (`mic`) or loopback of the default output. For system sound
/// (`!mic`), silences local output (via CoreAudio tap muting on macOS, or the ref-counted endpoint
/// mute on Windows / macOS fallback) for the lifetime of the returned [`Capture`].
fn capture(
    mic: bool,
    tx: mpsc::Sender<Vec<i16>>,
    etx: mpsc::UnboundedSender<String>,
) -> Result<(Capture, u32, u16), String> {
    let host = cpal::default_host();
    let err = |e| capture_error(mic, e);
    let (device, config) = if mic {
        let d = host
            .default_input_device()
            .ok_or("This computer has no microphone")?;
        let c = d.default_input_config().map_err(err)?;
        (d, c)
    } else {
        let d = host
            .default_output_device()
            .ok_or("This computer has no sound output")?;
        let c = d.default_output_config().map_err(err)?;
        (d, c)
    };
    if !(1..=8).contains(&config.channels()) {
        return Err(format!(
            "Can't share sound with {} channels",
            config.channels()
        ));
    }
    let c = config.config();
    let stream = match config.sample_format() {
        SampleFormat::F32 => build_capture::<f32>(&device, c, tx, etx),
        SampleFormat::I16 => build_capture::<i16>(&device, c, tx, etx),
        SampleFormat::I32 => build_capture::<i32>(&device, c, tx, etx),
        f => return Err(format!("Can't share sound in {f} format")),
    }
    .map_err(err)?;
    let mute = if mic || platform::mute_capture_tap() {
        None
    } else {
        MuteGuard::acquire()
    };
    let capture = Capture {
        _stream: stream,
        _mute: mute,
    };
    capture._stream.play().map_err(err)?;
    Ok((capture, c.sample_rate, c.channels))
}

fn build_capture<T>(
    device: &cpal::Device,
    config: StreamConfig,
    tx: mpsc::Sender<Vec<i16>>,
    etx: mpsc::UnboundedSender<String>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    i16: FromSample<T>,
{
    let frame = config.channels as usize;
    // for an output device this is loopback (WASAPI loopback / CoreAudio process tap)
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            for part in data.chunks(MAX_FRAMES * frame) {
                let _ = tx.try_send(part.iter().map(|s| s.to_sample::<i16>()).collect());
            }
        },
        move |e| {
            if fatal(&e) {
                let _ = etx.send(e.to_string());
            }
        },
        None,
    )
}

fn capture_error(mic: bool, e: cpal::Error) -> String {
    match (mic, cfg!(target_os = "macos")) {
        (true, true) => format!("Sharing the microphone needs the Microphone permission: System Settings → Privacy & Security → Microphone ({e})"),
        (true, false) => format!("Can't use the microphone ({e}). Check that desktop apps may use it: Settings → Privacy & security → Microphone"),
        (false, true) => format!("Sharing sound needs macOS 14.6 or later and the System Audio Recording permission ({e})"),
        (false, false) => format!("Can't capture sound: {e}"),
    }
}

fn fatal(e: &cpal::Error) -> bool {
    !matches!(
        e.kind(),
        cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
    )
}

/// cpal joins COM (single-threaded apartment) on the thread that builds a stream on Windows; keep that
/// off the async runtime's threads. Also turns a setup panic into an error.
async fn off_runtime<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.await
        .unwrap_or_else(|_| Err("Sound setup failed".into()))
}

fn encode(samples: &[i16], channels: u16, out: &mut Vec<u8>) {
    out.extend_from_slice(&((samples.len() / channels as usize) as u16).to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

async fn read_header<R: AsyncRead + Unpin>(r: &mut R) -> io::Result<(u32, u16)> {
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic).await?;
    let rate = r.read_u32_le().await?;
    let channels = r.read_u8().await? as u16;
    if &magic != MAGIC || !(8_000..=384_000).contains(&rate) || !(1..=8).contains(&channels) {
        return Err(invalid("Not a sound stream"));
    }
    Ok((rate, channels))
}

/// Reads one chunk into `samples`; `bytes` is a reused scratch buffer.
async fn read_chunk<R: AsyncRead + Unpin>(
    r: &mut R,
    channels: u16,
    bytes: &mut Vec<u8>,
    samples: &mut Vec<i16>,
) -> io::Result<()> {
    let frames = r.read_u16_le().await? as usize;
    if frames == 0 || frames > MAX_FRAMES {
        return Err(invalid("Bad sound chunk"));
    }
    bytes.resize(frames * channels as usize * 2, 0);
    r.read_exact(bytes).await?;
    samples.clear();
    samples.extend(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b)),
    );
    Ok(())
}

/// Sender frames → the output device's channels and rate, as f32.
struct Convert {
    in_ch: usize,
    out_ch: usize,
    /// input frames per output frame
    step: f64,
    /// position of the next output frame in the current input chunk; -1 = `prev`
    pos: f64,
    prev: Vec<f32>,
    mapped: Vec<f32>,
    out: Vec<f32>,
}

impl Convert {
    fn new(in_ch: u16, from: u32, out_ch: u16, to: u32) -> Self {
        Self {
            in_ch: in_ch as usize,
            out_ch: out_ch as usize,
            step: from as f64 / to as f64,
            pos: 0.0,
            prev: vec![0.0; out_ch as usize],
            mapped: Vec::new(),
            out: Vec::new(),
        }
    }

    fn run(&mut self, input: &[i16]) -> &[f32] {
        let (ic, oc) = (self.in_ch, self.out_ch);
        self.mapped.clear();
        for f in input.chunks_exact(ic) {
            for c in 0..oc {
                let v = if oc == 1 {
                    f.iter().map(|&s| s as f32).sum::<f32>() / ic as f32
                } else if ic == 1 {
                    f[0] as f32
                } else if c < ic {
                    f[c] as f32
                } else {
                    0.0 // stereo into surround: front left/right only
                };
                self.mapped.push(v / 32768.0);
            }
        }
        if self.step == 1.0 {
            return &self.mapped;
        }
        // linear interpolation, carrying the last frame and the fractional position across chunks
        let n = self.mapped.len() / oc;
        self.out.clear();
        if n == 0 {
            return &self.out;
        }
        while self.pos < (n - 1) as f64 {
            let i = self.pos.floor();
            let t = (self.pos - i) as f32;
            let i = i as isize;
            for c in 0..oc {
                let a = if i < 0 {
                    self.prev[c]
                } else {
                    self.mapped[i as usize * oc + c]
                };
                let b = self.mapped[(i + 1) as usize * oc + c];
                self.out.push(a + (b - a) * t);
            }
            self.pos += self.step;
        }
        self.pos -= n as f64;
        self.prev.copy_from_slice(&self.mapped[(n - 1) * oc..]);
        &self.out
    }
}

/// Scales a normalized PCM sample by `volume` (0–100%, clamped) and clamps to `[-1.0, 1.0]`.
/// Volume 0 mutes cleanly to 0.0.
pub fn apply_gain(sample: f32, volume: u8) -> f32 {
    let volume = volume.min(100);
    if volume == 0 {
        return 0.0;
    }
    (sample * (volume as f32 / 100.0)).clamp(-1.0, 1.0)
}

/// Played samples, interleaved at the output's channels. Waits until `target` is buffered before
/// playing (again after running dry), and skips ahead to `target` once more than `max` is queued.
struct Jitter {
    buf: VecDeque<f32>,
    primed: bool,
    target: usize,
    max: usize,
}

impl Jitter {
    fn new(rate: u32, channels: u16) -> Self {
        let per_ms = rate as usize * channels as usize / 1000;
        let frame = channels as usize;
        Self {
            buf: VecDeque::new(),
            primed: false,
            target: per_ms * JITTER_MS / frame * frame,
            max: per_ms * MAX_BEHIND_MS / frame * frame,
        }
    }

    fn push(&mut self, s: &[f32]) {
        self.buf.extend(s);
        if self.buf.len() > self.max {
            self.buf.drain(..self.buf.len() - self.target);
        }
    }

    fn fill<T: FromSample<f32>>(&mut self, out: &mut [T], volume: u8) {
        if self.buf.len() >= self.target {
            self.primed = true;
        }
        for s in out {
            let v = if self.primed {
                self.buf.pop_front()
            } else {
                None
            };
            self.primed &= v.is_some();
            *s = T::from_sample_(v.map_or(0.0, |sample| apply_gain(sample, volume)));
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Playback {
    stream: cpal::Stream,
    jitter: Arc<Mutex<Jitter>>,
    convert: Convert,
    errors: mpsc::UnboundedReceiver<String>,
}

/// The virtual cable whose playback side shows up as a microphone in call apps, and what to install
/// if it is absent.
pub struct VirtualCable {
    /// the vendor's product name, for the UI
    pub title: &'static str,
    /// part of the cable's output device name
    pub name: &'static str,
    /// the cable's microphone, as call apps name it
    pub device: &'static str,
    /// where the vendor offers it
    pub url: &'static str,
    /// the error a missing cable produces
    pub hint: &'static str,
}

#[cfg(target_os = "macos")]
pub const CABLE: VirtualCable = VirtualCable {
    title: "BlackHole",
    name: "BlackHole",
    device: "BlackHole 2ch",
    url: "https://existential.audio/blackhole/",
    hint: "Using another computer's microphone needs BlackHole. Install it, then pick “BlackHole 2ch” as the microphone in your call app.",
};
#[cfg(not(target_os = "macos"))]
pub const CABLE: VirtualCable = VirtualCable {
    title: "VB-CABLE",
    name: "CABLE Input",
    device: "CABLE Output",
    url: "https://vb-audio.com/Cable/",
    hint: "Using another computer's microphone needs VB-CABLE. Install it, then pick “CABLE Output” as the microphone in your call app.",
};

/// Whether `name` is the cable (or the cable's own 2-channel variant, on macOS).
fn is_cable(name: &str) -> bool {
    name.contains(CABLE.name)
}

/// Whether the cable is one of this computer's output devices. Blocking, like everything cpal: call
/// it off the async runtime's threads (`cable_present`).
pub fn cable_installed() -> Result<bool, String> {
    let mut all = cpal::default_host()
        .output_devices()
        .map_err(|e| e.to_string())?;
    Ok(all.any(|d| d.description().is_ok_and(|n| is_cable(n.name()))))
}

/// [`cable_installed`] on a thread of its own (cpal joins COM on Windows and must not block the
/// runtime).
pub async fn cable_present() -> Result<bool, String> {
    off_runtime(cable_installed).await
}

/// Opens the default output (or the virtual cable, `mic`) at the sender's format if it takes it, else
/// at its own default format.
fn play(rate: u32, channels: u16, mic: bool, volume: Arc<AtomicU8>) -> Result<Playback, String> {
    let host = cpal::default_host();
    let device = if mic {
        let mut all = host.output_devices().map_err(|e| e.to_string())?;
        all.find(|d| d.description().is_ok_and(|n| is_cable(n.name())))
            .ok_or(CABLE.hint)?
    } else {
        host.default_output_device()
            .ok_or("This computer has no sound output")?
    };
    let usable =
        |f: SampleFormat| matches!(f, SampleFormat::F32 | SampleFormat::I16 | SampleFormat::I32);
    let config = match device.supported_output_configs().ok().and_then(|mut all| {
        all.find(|r| r.channels() == channels && r.contains_rate(rate) && usable(r.sample_format()))
            .map(|r| r.with_sample_rate(rate))
    }) {
        Some(c) => c,
        None => device.default_output_config().map_err(|e| e.to_string())?,
    };
    let c = config.config();
    let jitter = Arc::new(Mutex::new(Jitter::new(c.sample_rate, c.channels)));
    let (etx, errors) = mpsc::unbounded_channel();
    let stream = match config.sample_format() {
        SampleFormat::F32 => build_playback::<f32>(&device, c, jitter.clone(), volume, etx),
        SampleFormat::I16 => build_playback::<i16>(&device, c, jitter.clone(), volume, etx),
        SampleFormat::I32 => build_playback::<i32>(&device, c, jitter.clone(), volume, etx),
        f => return Err(format!("Can't play sound in {f} format")),
    }
    .map_err(|e| format!("Can't play sound: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("Can't play sound: {e}"))?;
    Ok(Playback {
        stream,
        jitter,
        convert: Convert::new(channels, rate, c.channels, c.sample_rate),
        errors,
    })
}

fn build_playback<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    jitter: Arc<Mutex<Jitter>>,
    volume: Arc<AtomicU8>,
    etx: mpsc::UnboundedSender<String>,
) -> Result<cpal::Stream, cpal::Error> {
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &_| lock(&jitter).fill(out, volume.load(Ordering::Relaxed)),
        move |e| {
            if fatal(&e) {
                let _ = etx.send(e.to_string());
            }
        },
        None,
    )
}

struct Session {
    id: u64,
    task: JoinHandle<()>,
    volume: Arc<AtomicU8>,
}

type Listening = HashMap<(Service, String), Session>;

/// (service, device fingerprint) → active playback session
static LISTENING: Mutex<Option<Listening>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(0);

/// Updates the playback volume (0–100%) for an active sound-sharing stream from `fingerprint`.
/// Applies live on the next audio callback; no stream restart needed.
pub fn set_volume(fingerprint: &str, volume: u8) {
    let volume = volume.min(100);
    if let Some(map) = lock(&LISTENING).as_ref() {
        if let Some(session) = map.get(&(Service::Sound, fingerprint.to_string())) {
            session.volume.store(volume, Ordering::Relaxed);
        }
    }
}

/// Plays paired device `fingerprint`'s sound here (`on`) or stops. Emits `sound`
/// `{ device, on: false, error }` when it stops on its own.
pub async fn set_listening(core: &Arc<Core>, fingerprint: String, on: bool) -> Result<(), String> {
    listen(core, fingerprint, on, Service::Sound).await
}

/// Plays paired device `fingerprint`'s microphone into the virtual cable (`on`) or stops. Emits `mic`
/// `{ device, on: false, error }` when it stops on its own.
pub async fn set_mic(core: &Arc<Core>, fingerprint: String, on: bool) -> Result<(), String> {
    listen(core, fingerprint, on, Service::Mic).await
}

async fn listen(
    core: &Arc<Core>,
    fingerprint: String,
    on: bool,
    service: Service,
) -> Result<(), String> {
    let mic = service == Service::Mic;
    let what = if mic { "microphone" } else { "sound" };
    let key = (service, fingerprint);
    if !on {
        if let Some(session) = lock(&LISTENING).get_or_insert_default().remove(&key) {
            session.task.abort();
        }
        return Ok(());
    }
    if lock(&LISTENING).get_or_insert_default().contains_key(&key) {
        return Ok(());
    }
    let mut s = core.open_service(&key.1, service).await?;
    let (rate, channels) = timeout(Duration::from_secs(5), read_header(&mut s))
        .await
        .map_err(|_| format!("That computer didn't start sharing its {what}"))?
        .map_err(|e| e.to_string())?;
    // Per-device volume scales received system sound (`Service::Sound`); mic streams stay at 100%
    // so muting a device's speakers does not mute a call microphone routed into the virtual cable.
    let initial_vol = if mic {
        crate::settings::DEFAULT_VOLUME
    } else {
        core.state.lock().unwrap().settings.device_volume(&key.1)
    };
    let volume = Arc::new(AtomicU8::new(initial_vol));
    let play_volume = volume.clone();
    let mut p = off_runtime(move || play(rate, channels, mic, play_volume)).await?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let mine = key.clone();
    // Lock `core.state` before `LISTENING` (matching `Core::set_device_volume`) so a slider
    // change during stream setup cannot be missed, and hold `LISTENING` while spawning so a
    // session that ends at once still finds itself registered.
    let state_guard = (!mic).then(|| core.state.lock().unwrap());
    if let Some(ref s) = state_guard {
        volume.store(s.settings.device_volume(&key.1), Ordering::Relaxed);
    }
    let mut listening = lock(&LISTENING);
    let c = core.clone();
    let task = core.handle().spawn(async move {
        let (mut bytes, mut samples) = (Vec::new(), Vec::new());
        let error = loop {
            tokio::select! {
                r = read_chunk(&mut s, channels, &mut bytes, &mut samples) => if let Err(e) = r {
                    break if e.kind() == io::ErrorKind::UnexpectedEof { format!("The other computer stopped sharing its {what}") } else { e.to_string() };
                },
                e = p.errors.recv() => break e.unwrap_or_default(),
            }
            lock(&p.jitter).push(p.convert.run(&samples));
        };
        drop(p.stream);
        let mut listening = lock(&LISTENING);
        let map = listening.get_or_insert_default();
        if map.get(&mine).is_some_and(|session| session.id == id) {
            map.remove(&mine);
            drop(listening);
            c.emit(Event::AudioStopped { mic, device: mine.1, error });
        }
    });
    if let Some(old) = listening
        .get_or_insert_default()
        .insert(key, Session { id, task, volume })
    {
        old.task.abort();
    }
    drop(listening);
    drop(state_guard);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn wire_round_trip_and_garbage() {
        let (mut a, mut b) = tokio::io::duplex(1 << 16);
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&48_000u32.to_le_bytes());
        out.push(2);
        encode(&[1, -2, 3, i16::MIN], 2, &mut out);
        encode(&[i16::MAX, 0], 2, &mut out);
        a.write_all(&out).await.unwrap();
        assert_eq!(read_header(&mut b).await.unwrap(), (48_000, 2));
        let (mut bytes, mut samples) = (Vec::new(), Vec::new());
        read_chunk(&mut b, 2, &mut bytes, &mut samples)
            .await
            .unwrap();
        assert_eq!(samples, [1, -2, 3, i16::MIN]);
        read_chunk(&mut b, 2, &mut bytes, &mut samples)
            .await
            .unwrap();
        assert_eq!(samples, [i16::MAX, 0]);

        for bad in [
            &b"LKSX\x80\xbb\x00\x00\x02"[..],
            b"LKSN\x80\xbb\x00\x00\x00",
            b"LKSN\x10\x00\x00\x00\x02",
        ] {
            assert!(read_header(&mut &bad[..]).await.is_err());
        }
        for frames in [0u16, MAX_FRAMES as u16 + 1] {
            let bad = frames.to_le_bytes();
            assert!(read_chunk(&mut &bad[..], 2, &mut bytes, &mut samples)
                .await
                .is_err());
        }
        assert!(
            read_chunk(&mut &[2u8, 0, 1, 0][..], 2, &mut bytes, &mut samples)
                .await
                .is_err(),
            "truncated"
        );
    }

    #[test]
    fn channel_mapping() {
        assert_eq!(Convert::new(2, 48_000, 1, 48_000).run(&[16384, 0]), [0.25]);
        assert_eq!(Convert::new(1, 48_000, 2, 48_000).run(&[16384]), [0.5, 0.5]);
        assert_eq!(
            Convert::new(2, 48_000, 4, 48_000).run(&[16384, -16384]),
            [0.5, -0.5, 0.0, 0.0]
        );
    }

    #[test]
    fn resample_is_continuous_across_chunks() {
        let mut c = Convert::new(1, 24_000, 1, 48_000);
        let mut got = c.run(&[0, 1000, 2000, 3000]).to_vec();
        got.extend_from_slice(c.run(&[4000, 5000, 6000, 7000]));
        let want: Vec<f32> = (0..14).map(|i| i as f32 * 500.0 / 32768.0).collect();
        assert_eq!(got.len(), want.len());
        assert!(
            got.iter().zip(&want).all(|(g, w)| (g - w).abs() < 1e-6),
            "{got:?}"
        );

        let mut down = Convert::new(2, 96_000, 2, 48_000);
        assert_eq!(
            down.run(&[0, 0, 100, 100, 200, 200, 300, 300]).len(),
            4,
            "2 frames from 4"
        );
    }

    #[test]
    fn the_cable_is_found_by_name_and_the_hint_says_which_mic_to_pick() {
        assert!(is_cable(CABLE.name));
        assert!(is_cable(&format!("{} 2ch", CABLE.name)));
        assert!(!is_cable("MacBook Pro Microphone"));
        assert!(
            !is_cable("CABLE Output"),
            "the microphone side is not an output"
        );
        assert!(
            CABLE.hint.contains(CABLE.device),
            "the error names the device to pick in the call app"
        );
        assert!(CABLE.url.starts_with("https://"));
    }

    #[test]
    fn jitter_primes_underruns_and_skips_ahead() {
        let mut j = Jitter::new(1000, 1); // 80 samples target, 300 max
        let mut out = [1.0f32; 4];
        j.push(&[0.5; 40]);
        j.fill(&mut out, 100);
        assert_eq!(out, [0.0; 4], "silence until primed");
        j.push(&[0.5; 40]);
        j.fill(&mut out, 100);
        assert_eq!(out, [0.5; 4]);
        j.fill(&mut out, 0);
        assert_eq!(out, [0.0; 4], "0% mutes while continuing to drain");
        assert_eq!(j.buf.len(), 72);
        j.push(&[0.25; 400]);
        assert_eq!(j.buf.len(), 80, "too far behind: skip to target");
        assert!(j.buf.iter().all(|&v| v == 0.25));
        let mut big = [1.0f32; 100];
        j.fill(&mut big, 100);
        assert!(big[..80].iter().all(|&v| v == 0.25) && big[80..].iter().all(|&v| v == 0.0));
        assert!(!j.primed);
    }

    #[test]
    fn gain_scales_mutes_and_clamps() {
        assert_eq!(apply_gain(0.8, 0), 0.0, "0% mutes positive samples");
        assert_eq!(apply_gain(-0.8, 0), 0.0, "0% mutes negative samples");
        assert!((apply_gain(0.8, 50) - 0.4).abs() < 1e-6);
        assert!((apply_gain(-0.5, 50) + 0.25).abs() < 1e-6);
        assert_eq!(apply_gain(0.75, 100), 0.75);
        assert_eq!(apply_gain(-1.0, 100), -1.0);
        // volume above 100% is clamped to 100% and samples stay in [-1.0, 1.0]
        assert_eq!(apply_gain(0.75, 200), 0.75);
        assert_eq!(apply_gain(1.5, 100), 1.0);
        assert_eq!(apply_gain(-1.5, 100), -1.0);
        assert_eq!(apply_gain(1.5, 255), 1.0);
    }

    #[test]
    fn mute_tracker_refcounts_multiple_listeners_and_handles_errors() {
        let mut tracker = MuteTracker::new();
        let (mut mutes, mut restores) = (0usize, 0usize);

        // Failed mute leaves count at 0 so a later acquire still tries again.
        assert!(tracker.acquire(|| Err("no endpoint".into())).is_err());
        assert_eq!(tracker.active, 0);

        // First listener mutes; second shares the lease without muting again.
        tracker
            .acquire(|| {
                mutes += 1;
                Ok("saved-state")
            })
            .unwrap();
        tracker
            .acquire(|| {
                mutes += 1;
                Ok("should-not-run")
            })
            .unwrap();
        assert_eq!((tracker.active, mutes, restores), (2, 1, 0));

        // First listener drops: still muted while the second listens.
        tracker
            .release(|_| {
                restores += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!((tracker.active, restores), (1, 0));

        // Last listener drops: restores the saved state once.
        tracker
            .release(|saved| {
                assert_eq!(saved, "saved-state");
                restores += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!((tracker.active, restores), (0, 1));

        // Extra release past zero is a safe no-op.
        tracker
            .release(|_| {
                restores += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(restores, 1);
    }

    #[test]
    fn stop_serving_sound_cancels_matching_peer_or_all() {
        let (_ga, mut rxa) = ServingGuard::register("peer-a".into());
        let (_gb, mut rxb) = ServingGuard::register("peer-b".into());

        stop_serving_sound(Some("peer-a"));
        assert!(rxa.try_recv().is_ok(), "matching peer cancelled");
        assert!(
            matches!(rxb.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
            "other peer keeps streaming"
        );

        stop_serving_sound(None);
        assert!(rxb.try_recv().is_ok(), "stopping sound sharing cancels all");
    }
}

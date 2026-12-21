// Modified for Tenkai (2026).
//! Shared mouse & keyboard. Pushing the cursor into a portal hands input to the paired device behind it;
//! pushing it out of that device's opposite edge (or Ctrl+Alt+Esc) hands it back. Any paired device can
//! drive any other; links are streams of pinned QUIC connections (`network::secure`).
//!
//! Wire: fixed 9-byte frames `tag | payload (8 bytes, LE)`. A Clipboard frame is followed by `len` bytes
//! of UTF-8: the clipboard travels with the cursor (driver → driven on Enter, back on Return); so is a Text
//! frame (driver → driven: type it at the cursor). Pairing frames are followed by 32 bytes: commit, nonce, reveal.

use crate::{
    network::secure::{self, Stream, Tls},
    platform::{
        clipboard_text, edge_point, set_clipboard_text, Captured, Edge, Gesture, Injected,
        InputEvent, KeyText, Portal, Rect, SpatialPlatformEngine, Typed, LOCK_SCAN,
    },
};
use std::{
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, WriteHalf},
    sync::{
        mpsc::{self, unbounded_channel, UnboundedReceiver},
        Notify,
    },
    task::JoinHandle,
    time::timeout,
};

pub const PORT: u16 = 53321;
/// Wire version, announced by discovery: devices with another one can't pair or connect.
pub const PROTOCOL: u32 = 2;
const FRAME: usize = 9;
/// A stalled peer must never keep this machine's input hostage.
const WRITE_TIMEOUT: Duration = Duration::from_secs(1);
/// The driven app sends a frame on every 1 s tick; the driver gives its cursor back after this much silence.
/// QUIC keep-alives are answered by the network task, not by the app, so this is the only sign the app itself
/// is alive. Both computers need this build: an older driven app sends no heartbeat and looks silent.
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(3);

/// `true` when the last frame from the peer is old enough to release capture. Pure, so the timeout can be
/// unit-tested without a socket; `now_ms`/`last_ms` are both milliseconds since the same local instant.
fn peer_silent(now_ms: u64, last_ms: u64) -> bool {
    now_ms.saturating_sub(last_ms) >= HEARTBEAT_TIMEOUT.as_millis() as u64
}

/// Where the cursor lands when control comes back, so it does not immediately re-enter.
const RETURN_INSET: f64 = 12.0;
/// Where the cursor appears on the receiver: far enough inside that hand jitter right after
/// crossing does not bounce control straight back.
const ENTER_INSET: f64 = 8.0;
/// Larger clipboard text stays home (also the receiver's limit).
const MAX_CLIPBOARD: u32 = 1 << 20;
/// Longest Text frame; longer text goes as several.
const MAX_TEXT: u32 = 4096;
/// Sender: clipboard text last exchanged with a Client, so only new copies travel and an
/// unchanged clipboard never overwrites the other side's (e.g. an image there).
static LAST_SHARED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Msg {
    /// Sender's portal edge and position along it; `dwell` = its edge delay in ms (the way back and on wait as long).
    Enter {
        edge: Edge,
        y: f32,
        dwell: u16,
    },
    Input(InputEvent),
    /// Receiver → sender: cursor left through the entry edge at `y` (fraction along that edge).
    Return {
        y: f32,
    },
    Leave,
    /// Ask the other device's user to pair with this one; followed by SHA-256 of the asker's nonce.
    PairRequest,
    /// Answerer → asker, right away: followed by the answerer's nonce.
    PairNonce,
    /// Asker → answerer: followed by the asker's nonce, which must match its commitment.
    PairReveal,
    PairResponse(PairAnswer),
    /// Clipboard text follows: `len` bytes of UTF-8.
    Clipboard {
        len: u32,
    },
    /// Driven → driver: session turned down, so the driver can say why instead of "closed".
    Refuse(Refusal),
    /// Driver → driven: cursor lock on/off; while on, the way back is not watched.
    Lock {
        on: bool,
    },
    /// A file drag crosses with the cursor: its files come as transfer batch `batch` and become a
    /// native drag on the other side. Driver → driven right after Enter; back right before Return.
    Drag {
        batch: u64,
    },
    /// First frame of a connection for one of the device's services; it answers one byte (1 = shared)
    /// and from then on the stream belongs to that service.
    Open(Service),
    /// First and only frame of a layout stream: the sender put this device on its `edge` (`None`: took it
    /// off), so this one puts the sender on the opposite edge; answered with one byte (1 = done, 0 = no room).
    Place(Option<Edge>),
    /// First and only frame of a layout stream: the sender forgot this device, so this one forgets the
    /// sender too (pairing and portal); answered with one byte.
    Unpair,
    /// Driver → driven: type this text at the cursor (`len` bytes of UTF-8 follow), whatever the keyboard
    /// layout; only to peers announcing `text`.
    Text {
        len: u32,
    },
}

/// What a paired device changed about the two of them (`serve`'s `on_place`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    Place(Option<Edge>),
    Unpair,
}

/// What a paired device can open on this one, each only if this one's user shares it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    Shell = 1,
    Files = 2,
    Sound = 3,
    Notifications = 4,
    Mic = 5,
    /// its diagnostics report and log tail, for a support report covering both sides (any paired device)
    Diagnostics = 6,
}

impl Service {
    fn from_u8(b: u8) -> Option<Self> {
        [
            Service::Shell,
            Service::Files,
            Service::Sound,
            Service::Notifications,
            Service::Mic,
            Service::Diagnostics,
        ]
        .into_iter()
        .find(|s| *s as u8 == b)
    }

    fn not_shared(self) -> &'static str {
        match self {
            Service::Shell => "the other computer isn't sharing its terminal",
            Service::Files => "the other computer isn't sharing a folder",
            Service::Sound => "the other computer isn't sharing its sound",
            Service::Notifications => "the other computer isn't sharing its notifications",
            Service::Mic => "the other computer isn't sharing its microphone",
            Service::Diagnostics => "the other device didn't send its report",
        }
    }
}

/// How the asked device answered a pairing request.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PairAnswer {
    Declined = 0,
    Accepted = 1,
    /// its user didn't answer in time
    NoAnswer = 2,
    /// it doesn't see the asking device on the network, so it can't tell who is asking
    Unknown = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    NotPaired = 1,
    NoScreen = 2,
    NoInput = 3,
    /// a lock screen or UAC prompt has the input there: nothing can be injected
    Secure = 4,
    /// Tenkai is paused on the other device: portals and input are off there
    Paused = 5,
}

impl Refusal {
    /// The byte that goes on the wire. 0.9.x decodes only 1–4 and reports an unknown code as
    /// "bad kvm frame", so `Paused` (newer than that wire) goes out as the closest refusal an old
    /// driver already understands. Only the pause-specific wording is lost; the paused device's
    /// own pill still says why it paused.
    fn wire(self) -> u8 {
        match self {
            Self::Paused => Self::NoInput as u8,
            _ => self as u8,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Refusal::NotPaired => "the other device isn't paired with this one, pair them again",
            Refusal::NoScreen => "the other device has no screen to show the cursor on",
            Refusal::NoInput => "the other device doesn't let Tenkai use its mouse and keyboard yet: there, open About → Allow input access (or run `sudo tenkai --allow-input`)",
            Refusal::Secure => "the other device shows its lock screen or an administrator prompt: use its own mouse and keyboard there (its About → Lock screen lets Tenkai type on the lock screen)",
            Refusal::Paused => "the other device has Tenkai paused: resume it there to use its mouse and keyboard",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.text())
    }
}

// carried inside the driver's io::Error, so `explain` can tell refusals apart
impl std::error::Error for Refusal {}

/// What went wrong talking to device `alias` (OS `os`), in words the user can act on; `hint` (from `hint`)
/// = what to do when it was never reached.
pub fn explain(e: &io::Error, alias: &str, os: &str, hint: &str) -> String {
    match e.get_ref().and_then(|i| i.downcast_ref::<Refusal>()) {
        Some(Refusal::NotPaired) => format!("{alias} isn't paired with this device anymore: pair them again"),
        Some(Refusal::NoScreen) => format!("{alias} has no screen to show the cursor on"),
        Some(Refusal::NoInput) => not_controllable(alias, os),
        Some(Refusal::Secure) => format!("{alias} shows its lock screen or an administrator prompt: use its own mouse and keyboard there (its About → Lock screen lets Tenkai type on the lock screen)"),
        Some(Refusal::Paused) => format!("{alias} has Tenkai paused: resume it there to use its mouse and keyboard"),
        None => match e.kind() {
            io::ErrorKind::HostUnreachable => format!("Can't reach {alias}: {hint}"),
            io::ErrorKind::TimedOut => format!("{alias} stopped answering (Wi-Fi dropped, it went to sleep, or Tenkai closed)"),
            _ if e.to_string() == secure::WRONG_DEVICE => format!("{alias} has a new identity (reinstalled?): unpair and pair again"),
            _ => e.to_string(),
        },
    }
}

/// The message the peer sends when its pair code check fails (kept as a constant so `explain_pair` can
/// name it without matching on prose).
pub const PAIR_NONCE_MISMATCH: &str = "pairing nonce doesn't match its commitment";
/// A pairing stream carried a frame in the wrong place (a different protocol, or something else talking).
pub const PAIR_UNEXPECTED_FRAME: &str = "unexpected pairing frame";
/// The peer answered a pair request with a frame that isn't an answer.
pub const PAIR_UNEXPECTED_REPLY: &str = "unexpected reply to pair request";
/// The peer's first frame wasn't a frame this build understands.
pub const PAIR_BAD_FRAME: &str = "bad kvm frame";

/// What went wrong pairing with `alias` (OS `os`), in words the user can act on; `hint` (from `hint`)
/// = what to do when it was never reached. Pairing has its own cases: the other user may not answer,
/// and the code check can fail.
pub fn explain_pair(e: &io::Error, alias: &str, os: &str, hint: &str) -> String {
    if e.get_ref()
        .and_then(|i| i.downcast_ref::<Refusal>())
        .is_some()
    {
        return explain(e, alias, os, hint);
    }
    match e.kind() {
        io::ErrorKind::HostUnreachable => format!("Can't reach {alias}: {hint}"),
        io::ErrorKind::ConnectionRefused => format!(
            "{alias} refused the pairing connection: its firewall or a security app is blocking Tenkai"
        ),
        io::ErrorKind::TimedOut => format!(
            "{alias} stopped answering while pairing: Tenkai may have closed there, Wi-Fi dropped, or a firewall blocked it after the first packets"
        ),
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted => format!(
            "{alias} closed the pairing connection before answering: Tenkai may have quit there, or a firewall or security app ended it. Try again."
        ),
        _ if e.to_string() == secure::WRONG_DEVICE => format!(
            "The device at {alias}'s address isn't the one Tenkai found there: another computer may have taken its address. Check that {alias} is on this network and pair again."
        ),
        _ if e.to_string() == PAIR_NONCE_MISMATCH => format!(
            "Pairing with {alias} failed its security check: the code the two devices computed didn't match. Try again; if it keeps happening, check that nothing on the network is impersonating {alias}."
        ),
        _ if matches!(
            e.to_string().as_str(),
            PAIR_UNEXPECTED_FRAME | PAIR_UNEXPECTED_REPLY | PAIR_BAD_FRAME
        ) =>
        {
            format!("{alias} answered with something this Tenkai doesn't understand: install the same Tenkai version on both computers.")
        }
        _ => format!("Pairing with {alias} failed: {e}"),
    }
}

/// Why device `alias` (OS `os`) can't be driven yet, and what to do there.
pub fn not_controllable(alias: &str, os: &str) -> String {
    match os {
        "android" => format!("{alias} isn't set up to be controlled yet: on the phone, open Tenkai → Set up"),
        "macos" => format!("{alias} doesn't let Tenkai control it yet: on the Mac, open Tenkai → About → Allow Accessibility (needed again after each Tenkai update)"),
        _ => Refusal::NoInput.text().into(),
    }
}

/// The likely reason this device (OS `me`) can't reach `alias` (OS `os`), as one thing to do. `heard`:
/// its discovery announcements still arrive, so Tenkai runs there and something blocks the connection.
pub fn hint(me: &str, os: &str, alias: &str, heard: bool) -> String {
    const MAC: &str = "System Settings → Privacy & Security → Local Network → turn Tenkai on";
    match (me, os, heard) {
        (_, "android", false) => "On the phone: keep Tenkai open and allow it to run in the background (Settings → Battery)".into(),
        ("macos", ..) => format!("On the Mac: {MAC}"),
        (_, "macos", _) => format!("On {alias}: {MAC}"),
        (_, "windows", _) => format!("On {alias}: open Tenkai → About → Allow through Windows Firewall"),
        (_, _, false) => format!("Make sure Tenkai is open on {alias} and both are on the same Wi-Fi"),
        _ => "Both must be on the same network, and the router must let devices reach each other (guest Wi-Fi and AP isolation don't)".into(),
    }
}

fn edge_byte(e: Edge) -> u8 {
    match e {
        Edge::Left => 0,
        Edge::Right => 1,
        Edge::Top => 2,
        Edge::Bottom => 3,
    }
}

fn byte_edge(b: u8) -> Option<Edge> {
    [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom]
        .into_iter()
        .find(|e| edge_byte(*e) == b)
}

impl Msg {
    pub fn encode(&self) -> [u8; FRAME] {
        let mut b = [0u8; FRAME];
        let mut put = |at: usize, bytes: &[u8]| b[at..at + bytes.len()].copy_from_slice(bytes);
        match *self {
            Msg::Enter { edge, y, dwell } => {
                put(0, &[1, edge_byte(edge)]);
                put(2, &y.to_le_bytes());
                put(6, &dwell.to_le_bytes());
            }
            Msg::Input(InputEvent::Move { dx, dy }) => {
                put(0, &[2]);
                put(1, &dx.to_le_bytes());
                put(5, &dy.to_le_bytes());
            }
            Msg::Input(InputEvent::Button { button, down }) => put(0, &[3, button, down as u8]),
            Msg::Input(InputEvent::Wheel { dx, dy }) => {
                put(0, &[4]);
                put(1, &dx.to_le_bytes());
                put(5, &dy.to_le_bytes());
            }
            Msg::Input(InputEvent::Key { scan, down }) => {
                put(0, &[5]);
                put(1, &scan.to_le_bytes());
                put(3, &[down as u8]);
            }
            Msg::Input(InputEvent::Gesture { gesture }) => put(0, &[14, gesture as u8]),
            Msg::Return { y } => {
                put(0, &[6]);
                put(1, &y.to_le_bytes());
            }
            Msg::Leave => put(0, &[7]),
            Msg::PairRequest => put(0, &[8]),
            Msg::PairResponse(a) => put(0, &[9, a as u8]),
            Msg::Clipboard { len } => {
                put(0, &[10]);
                put(1, &len.to_le_bytes());
            }
            Msg::Refuse(r) => put(0, &[11, r.wire()]),
            Msg::Lock { on } => put(0, &[12, on as u8]),
            Msg::Drag { batch } => {
                put(0, &[13]);
                put(1, &batch.to_le_bytes());
            }
            Msg::Open(s) => put(0, &[15, s as u8]),
            Msg::PairNonce => put(0, &[16]),
            Msg::PairReveal => put(0, &[17]),
            Msg::Place(edge) => put(0, &[18, edge.map_or(255, edge_byte)]),
            Msg::Unpair => put(0, &[19]),
            Msg::Text { len } => {
                put(0, &[20]);
                put(1, &len.to_le_bytes());
            }
        }
        b
    }

    pub fn decode(b: &[u8; FRAME]) -> Option<Msg> {
        let i32_at = |at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let f32_at = |at: usize| {
            Some(f32::from_le_bytes(b[at..at + 4].try_into().unwrap()))
                .filter(|v| (0.0..=1.0).contains(v))
        };
        Some(match b[0] {
            // dwell: 0 from drivers before 0.9.6 (the frame's spare bytes)
            1 => Msg::Enter {
                edge: byte_edge(b[1])?,
                y: f32_at(2)?,
                dwell: u16::from_le_bytes([b[6], b[7]]),
            },
            2 => Msg::Input(InputEvent::Move {
                dx: i32_at(1),
                dy: i32_at(5),
            }),
            3 if (1..=5).contains(&b[1]) => Msg::Input(InputEvent::Button {
                button: b[1],
                down: b[2] != 0,
            }),
            4 => Msg::Input(InputEvent::Wheel {
                dx: i32_at(1),
                dy: i32_at(5),
            }),
            5 => Msg::Input(InputEvent::Key {
                scan: u16::from_le_bytes([b[1], b[2]]),
                down: b[3] != 0,
            }),
            6 => Msg::Return { y: f32_at(1)? },
            7 => Msg::Leave,
            8 => Msg::PairRequest,
            9 => Msg::PairResponse(
                [
                    PairAnswer::Declined,
                    PairAnswer::Accepted,
                    PairAnswer::NoAnswer,
                    PairAnswer::Unknown,
                ]
                .into_iter()
                .find(|a| *a as u8 == b[1])?,
            ),
            10 => Msg::Clipboard {
                len: Some(u32::from_le_bytes(b[1..5].try_into().unwrap()))
                    .filter(|l| *l <= MAX_CLIPBOARD)?,
            },
            11 => Msg::Refuse(match b[1] {
                1 => Refusal::NotPaired,
                2 => Refusal::NoScreen,
                3 => Refusal::NoInput,
                4 => Refusal::Secure,
                5 => Refusal::Paused,
                _ => return None,
            }),
            12 => Msg::Lock { on: b[1] != 0 },
            13 => Msg::Drag {
                batch: u64::from_le_bytes(b[1..9].try_into().unwrap()),
            },
            14 => Msg::Input(InputEvent::Gesture {
                gesture: Gesture::from_u8(b[1])?,
            }),
            15 => Msg::Open(Service::from_u8(b[1])?),
            16 => Msg::PairNonce,
            17 => Msg::PairReveal,
            18 if b[1] == 255 => Msg::Place(None),
            18 => Msg::Place(Some(byte_edge(b[1])?)),
            19 => Msg::Unpair,
            20 => Msg::Text {
                len: Some(u32::from_le_bytes(b[1..5].try_into().unwrap()))
                    .filter(|l| *l <= MAX_TEXT)?,
            },
            _ => return None,
        })
    }
}

async fn read_msg(r: &mut (impl AsyncRead + Unpin)) -> io::Result<Msg> {
    let mut b = [0u8; FRAME];
    r.read_exact(&mut b).await?;
    Msg::decode(&b).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, PAIR_BAD_FRAME))
}

/// Frame reader that can sit in a `select!`: a frame half-read when another branch wins stays buffered
/// for the next call (`read` is cancel-safe, `read_exact` is not).
#[derive(Default)]
struct Frames {
    buf: [u8; FRAME],
    filled: usize,
}

impl Frames {
    async fn next(&mut self, r: &mut (impl AsyncRead + Unpin)) -> io::Result<Msg> {
        while self.filled < FRAME {
            match r.read(&mut self.buf[self.filled..]).await? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => self.filled += n,
            }
        }
        self.filled = 0;
        Msg::decode(&self.buf)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad kvm frame"))
    }
}

/// Send `text` as a Clipboard frame; nothing for an empty or oversized clipboard.
async fn write_clipboard(
    w: &mut (impl AsyncWrite + Unpin),
    text: Option<String>,
) -> io::Result<()> {
    let Some(text) = text.filter(|t| t.len() <= MAX_CLIPBOARD as usize) else {
        return Ok(());
    };
    let mut frame = Msg::Clipboard {
        len: text.len() as u32,
    }
    .encode()
    .to_vec();
    frame.extend_from_slice(text.as_bytes());
    w.write_all(&frame).await?;
    w.flush().await
}

/// `text` as Text frames, cut at character boundaries to at most `MAX_TEXT` bytes each.
async fn write_text(w: &mut (impl AsyncWrite + Unpin), text: &str) -> io::Result<()> {
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(MAX_TEXT as usize);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let mut frame = Msg::Text { len: end as u32 }.encode().to_vec();
        frame.extend_from_slice(&rest.as_bytes()[..end]);
        w.write_all(&frame).await?;
        rest = &rest[end..];
    }
    w.flush().await
}

/// The bytes after a Clipboard or Text frame; `None` if they are not UTF-8 (still consumed, so framing holds).
async fn read_clipboard(r: &mut (impl AsyncRead + Unpin), len: u32) -> io::Result<Option<String>> {
    let mut b = vec![0; len as usize];
    r.read_exact(&mut b).await?;
    Ok(String::from_utf8(b).ok())
}

/// No crossing this soon after the last one, either way: the end of a push doesn't bounce straight back.
pub const COOLDOWN: Duration = Duration::from_millis(250);

/// Where the last driven session left this computer's cursor: the driver parks it just inside the edge it
/// entered through, and a driver that leaves with Ctrl+Alt+Esc leaves it wherever it happened to be.
static LEFT_AT: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);

/// A driven session ended with the cursor here (`(x, y)`). On this computer that spot is not a push: the
/// tracker would otherwise read the leftover as its own mouse resting against the portal it mirrors to the
/// driver, cross straight back there, and leave both sides fighting over input. `left_behind` clears it as
/// soon as the cursor moves, i.e. when this computer's own mouse takes over again.
pub fn mark_left(x: f64, y: f64) {
    *LEFT_AT.lock().unwrap() = Some((x, y));
}

/// Still at the spot the last session left? Only the first movement (more than 2 px: DPI/rounding jitter
/// must not count) makes the cursor the local mouse's again, but then it stays ours, even back at that spot.
pub fn left_behind(x: f64, y: f64) -> bool {
    let mut left = LEFT_AT.lock().unwrap();
    match *left {
        Some((lx, ly)) if (x - lx).abs() <= 2.0 && (y - ly).abs() <= 2.0 => true,
        Some(_) => {
            *left = None;
            false
        }
        None => false,
    }
}

/// May a portal at the cursor cross now? Only for a push this computer's own mouse made. The cursor lock
/// stops it; a spot a driven session left behind is not a push until the local mouse moves; and a game that
/// hides or confines the pointer (raw mouse input) must never cross on the position it pins at its edge.
pub fn local_push(at_edge: bool, locked: bool, left_behind: bool, pointer_free: bool) -> bool {
    at_edge && !locked && !left_behind && pointer_free
}

/// May the edge light follow the pointer right now? Only when this computer is neither driving another
/// (the pointer is parked/hidden there) nor being driven (the cursor is the driver's, injected here).
pub fn edge_light_local(driving: bool, driven: bool) -> bool {
    !driving && !driven
}

/// Receiver-side cursor: absolute position on `screens` (all of the receiver's monitors), entered through
/// `edge` of their bounding box.
pub struct Receiver {
    screens: Vec<Rect>,
    /// bounding box of `screens`: its `edge` is the way back
    area: Rect,
    edge: Edge,
    x: f64,
    y: f64,
    buttons: u8,
    keys: Vec<u16>,
    /// cursor lock: the way back is not watched
    locked: bool,
    /// a file drag here is going back to the Main with the cursor (transfer batch)
    drag_out: Option<u64>,
    /// when the cursor last came in (from the driver or back out of a further device): `COOLDOWN` from there
    arrived: Instant,
    /// since when the driver pushes through the way back
    pushing: Option<Instant>,
    /// the driver's edge delay: a push crosses (back, or on to a further device) once it lasted this long
    pub dwell: Duration,
}

#[derive(Debug, PartialEq)]
pub enum Applied {
    Inject(Injected),
    /// Hand control back; fraction along the entry edge.
    Return(f32),
    /// several events (a gesture's shortcut)
    Many(Vec<Injected>),
}

/// Client: a file drag here was handed to the Main (transfer batch id); the next push through the
/// entry edge returns even with the button held. 0 = none.
pub static DRAG_OUT: AtomicU64 = AtomicU64::new(0);

/// Bounding box of `screens`.
pub fn bounds(screens: &[Rect]) -> Rect {
    let x = screens.iter().map(|s| s.x).fold(f64::INFINITY, f64::min);
    let y = screens.iter().map(|s| s.y).fold(f64::INFINITY, f64::min);
    let r = screens
        .iter()
        .map(|s| s.x + s.w)
        .fold(f64::NEG_INFINITY, f64::max);
    let b = screens
        .iter()
        .map(|s| s.y + s.h)
        .fold(f64::NEG_INFINITY, f64::max);
    Rect {
        x,
        y,
        w: r - x,
        h: b - y,
    }
}

/// The pixel on some screen closest to `(x, y)`: the cursor never sits in the gaps between monitors.
pub(crate) fn nearest(screens: &[Rect], x: f64, y: f64) -> (f64, f64) {
    screens
        .iter()
        .map(|s| (x.clamp(s.x, s.x + s.w - 1.0), y.clamp(s.y, s.y + s.h - 1.0)))
        .min_by(|a, b| {
            ((a.0 - x).powi(2) + (a.1 - y).powi(2))
                .total_cmp(&((b.0 - x).powi(2) + (b.1 - y).powi(2)))
        })
        .unwrap_or((x, y))
}

impl Receiver {
    /// The sender's right edge meets our left edge, etc.
    pub fn enter(screens: Vec<Rect>, sender_edge: Edge, y: f32) -> (Self, Injected) {
        let edge = sender_edge.opposite();
        let area = bounds(&screens);
        let (x, y) = edge_point(area, edge, y as f64, ENTER_INSET);
        let (x, y) = nearest(&screens, x, y);
        let me = Self {
            screens,
            area,
            edge,
            x,
            y,
            buttons: 0,
            keys: Vec::new(),
            locked: false,
            drag_out: None,
            arrived: Instant::now(),
            pushing: None,
            dwell: Duration::ZERO,
        };
        (me, Injected::MoveTo { x, y })
    }

    /// The screens changed while this session runs (a monitor was plugged in): follow them live, so the
    /// cursor can move onto the new one and the way back is the new bounding box's entry edge.
    pub fn resize(&mut self, screens: Vec<Rect>) {
        if screens.is_empty() || screens == self.screens {
            return;
        }
        self.screens = screens;
        self.area = bounds(&self.screens);
        let (x, y) = nearest(&self.screens, self.x, self.y);
        (self.x, self.y) = (x, y);
    }

    /// `now`: the event's time (cooldown and dwell).
    pub fn apply(&mut self, e: InputEvent, now: Instant) -> Applied {
        match e {
            InputEvent::Move { dx, dy } => {
                let (nx, ny) = (self.x + dx as f64, self.y + dy as f64);
                let a = self.area;
                let crossed = match self.edge {
                    Edge::Left => nx < a.x,
                    Edge::Right => nx > a.x + a.w - 1.0,
                    Edge::Top => ny < a.y,
                    Edge::Bottom => ny > a.y + a.h - 1.0,
                };
                (self.x, self.y) = nearest(&self.screens, nx, ny);
                // never hand back mid-drag (the button-up would land on the wrong machine) unless the drag
                // itself goes along, and never while locked
                if crossed
                    && (self.buttons == 0 || self.drag_out.is_some())
                    && !self.locked
                    && self.settled(now)
                {
                    let since = *self.pushing.get_or_insert(now);
                    if now.saturating_duration_since(since) >= self.dwell {
                        return Applied::Return(self.along());
                    }
                } else {
                    self.pushing = None;
                }
                Applied::Inject(Injected::MoveTo {
                    x: self.x,
                    y: self.y,
                })
            }
            InputEvent::Button { button, down } => {
                let bit = 1 << (button - 1);
                if down {
                    self.buttons |= bit
                } else {
                    self.buttons &= !bit
                }
                Applied::Inject(Injected::Button { button, down })
            }
            InputEvent::Wheel { dx, dy } => Applied::Inject(Injected::Wheel { dx, dy }),
            InputEvent::Key { scan, down } => {
                self.keys.retain(|k| *k != scan);
                if down {
                    self.keys.push(scan);
                }
                Applied::Inject(Injected::Key { scan, down })
            }
            InputEvent::Gesture { gesture } => {
                Applied::Many(gesture_keys(gesture, cfg!(target_os = "macos")))
            }
        }
    }

    /// Cursor position as a fraction along the entry edge.
    fn along(&self) -> f32 {
        let a = self.area;
        let f = match self.edge {
            Edge::Left | Edge::Right => (self.y - a.y) / a.h,
            Edge::Top | Edge::Bottom => (self.x - a.x) / a.w,
        };
        f.clamp(0.0, 1.0) as f32
    }

    /// Put the cursor at `(x, y)` (back from a device further along the chain).
    fn place(&mut self, x: f64, y: f64) -> Injected {
        (self.x, self.y) = nearest(&self.screens, x, y);
        self.arrived = Instant::now();
        Injected::MoveTo {
            x: self.x,
            y: self.y,
        }
    }

    /// Past the cooldown since the cursor came in.
    fn settled(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.arrived) >= COOLDOWN
    }

    /// Handing back: off the entry edge, where the cursor would sit on our own portal to the driver and cross straight back.
    fn off_edge(&mut self) -> Injected {
        let (x, y) = edge_point(self.area, self.edge, self.along() as f64, ENTER_INSET);
        self.place(x, y)
    }

    /// Key/button ups for everything still held, so nothing sticks when the session ends.
    pub fn release_all(&mut self) -> Vec<Injected> {
        let mut out: Vec<Injected> = self
            .keys
            .drain(..)
            .rev()
            .map(|scan| Injected::Key { scan, down: false })
            .collect();
        for b in 1..=5u8 {
            if self.buttons & (1 << (b - 1)) != 0 {
                out.push(Injected::Button {
                    button: b,
                    down: false,
                });
            }
        }
        self.buttons = 0;
        out
    }
}

/// The shortcut the receiving OS uses for a trackpad gesture.
pub fn gesture_keys(g: Gesture, mac: bool) -> Vec<Injected> {
    const CTRL: u16 = 0x1D;
    const WIN: u16 = 0xE05B; // ⌘ on a Mac
    let chord = |mods: &[u16], key: u16| {
        let mut v: Vec<Injected> = mods
            .iter()
            .map(|&scan| Injected::Key { scan, down: true })
            .collect();
        v.extend([
            Injected::Key {
                scan: key,
                down: true,
            },
            Injected::Key {
                scan: key,
                down: false,
            },
        ]);
        v.extend(
            mods.iter()
                .rev()
                .map(|&scan| Injected::Key { scan, down: false }),
        );
        v
    };
    let ctrl_wheel = |dy| {
        vec![
            Injected::Key {
                scan: CTRL,
                down: true,
            },
            Injected::Wheel { dx: 0, dy },
            Injected::Key {
                scan: CTRL,
                down: false,
            },
        ]
    };
    match (g, mac) {
        (Gesture::SpaceLeft, true) => chord(&[CTRL], 0xE04B),
        (Gesture::SpaceRight, true) => chord(&[CTRL], 0xE04D),
        (Gesture::Overview, true) => chord(&[CTRL], 0xE048),
        (Gesture::AppWindows, true) => chord(&[CTRL], 0xE050),
        (Gesture::ShowDesktop, true) => chord(&[], 0x57), // F11
        (Gesture::ZoomIn, true) => chord(&[WIN], 0x0D),   // ⌘=
        (Gesture::ZoomOut, true) => chord(&[WIN], 0x0C),  // ⌘-
        (Gesture::HistoryBack, true) => chord(&[WIN], 0x1A), // ⌘[
        (Gesture::HistoryForward, true) => chord(&[WIN], 0x1B), // ⌘]
        (Gesture::SpaceLeft, false) => chord(&[WIN, CTRL], 0xE04B),
        (Gesture::SpaceRight, false) => chord(&[WIN, CTRL], 0xE04D),
        (Gesture::Overview | Gesture::AppWindows, false) => chord(&[WIN], 0x0F), // Task View
        (Gesture::ShowDesktop, false) => chord(&[WIN], 0x20),                    // Win+D
        (Gesture::ZoomIn, false) => ctrl_wheel(120),
        (Gesture::ZoomOut, false) => ctrl_wheel(-120),
        // XBUTTON1 / XBUTTON2: browsers map mouse back/forward buttons to history navigation.
        (Gesture::HistoryBack, false) => vec![
            Injected::Button {
                button: 4,
                down: true,
            },
            Injected::Button {
                button: 4,
                down: false,
            },
        ],
        (Gesture::HistoryForward, false) => vec![
            Injected::Button {
                button: 5,
                down: true,
            },
            Injected::Button {
                button: 5,
                down: false,
            },
        ],
    }
}

/// Cursor lock (Scroll Lock / F14): the pointer stays on the device it is on. Set at home by the
/// tracker, while driving by `send_session` from `Tune`; any session end clears it.
pub static LOCKED: AtomicBool = AtomicBool::new(false);
/// Being driven with the driver's cursor lock on: this computer's own mouse doesn't take the cursor back either.
pub static DRIVEN_LOCKED: AtomicBool = AtomicBool::new(false);

/// Sender-side shaping of captured input before it goes out.
pub struct Tune {
    speed: f32,
    /// scroll speed: `Wheel` deltas are scaled by this (both directions)
    scroll_speed: f32,
    swap_ctrl_cmd: bool,
    /// sub-pixel motion left over after scaling, so slow speeds still move
    rest: (f32, f32),
    /// sub-notch scroll left over after scaling, so slow speeds still scroll
    wheel_rest: (f32, f32),
    /// smooth scroll: `send_session` splits whole wheel notches into steps (set by its caller)
    pub smooth: bool,
    locked: bool,
    /// double-tap Ctrl: when the Ctrl now held went down (and nothing else since), when the last clean tap ended
    ctrl_down: Option<(Instant, bool)>,
    tapped: Option<Instant>,
    /// the driver's layout turns key-downs into text (an Android peer only knows the US layout)
    layout: Option<KeyText>,
    /// a Mac's Option types characters; elsewhere plain Alt is for shortcuts
    mac: bool,
    /// keys held now, for the modifiers; Caps Lock as toggled while driving
    held: Vec<u16>,
    caps: bool,
    /// keys whose down went as text: their ups go nowhere
    typed: Vec<u16>,
    /// this computer's edge delay (ms): the driven side waits as long on its way back and on to further devices
    pub dwell: u16,
}

/// Both Ctrl taps of the "come home" double tap within this.
const TAP: Duration = Duration::from_millis(400);

impl Tune {
    /// A session never starts locked: the tracker does not cross while the lock is on.
    pub fn new(speed: f32, scroll_speed: f32, swap_ctrl_cmd: bool) -> Self {
        Self {
            speed: speed.clamp(0.25, 4.0),
            scroll_speed: scroll_speed.clamp(0.25, 4.0),
            swap_ctrl_cmd,
            rest: (0.0, 0.0),
            wheel_rest: (0.0, 0.0),
            smooth: false,
            locked: false,
            ctrl_down: None,
            tapped: None,
            layout: None,
            mac: cfg!(target_os = "macos"),
            held: Vec::new(),
            caps: false,
            typed: Vec::new(),
            dwell: 0,
        }
    }

    /// `text`: the peer takes Text frames; `layout`: then key-downs that type a character on this
    /// keyboard's layout go as text.
    pub fn text(self, text: bool, layout: Option<KeyText>) -> Self {
        Self {
            layout: layout.filter(|_| text),
            ..self
        }
    }

    /// With a `layout`: what key event `e` types. A key-down that is a character on the driver's layout
    /// (AltGr / Option included) goes as `Text` and its up as `Nothing`; shortcuts (Ctrl, Win/⌘, plain Alt
    /// on Windows), modifiers and keys that aren't characters stay `Key`.
    pub fn typed(&mut self, e: &InputEvent) -> Typed {
        const MODIFIERS: [u16; 9] = [0x2A, 0x36, 0x1D, 0xE01D, 0x38, 0xE038, 0xE05B, 0xE05C, 0x3A];
        let (Some(layout), &InputEvent::Key { scan, down }) = (self.layout, e) else {
            return Typed::Key;
        };
        let repeat = down && self.held.contains(&scan);
        self.held.retain(|k| *k != scan);
        let was = self.typed.len();
        self.typed.retain(|k| *k != scan);
        if !down {
            return if self.typed.len() < was {
                Typed::Nothing
            } else {
                Typed::Key
            };
        }
        self.held.push(scan);
        if scan == 0x3A && !repeat {
            self.caps = !self.caps;
        }
        let held = |keys: &[u16]| keys.iter().any(|k| self.held.contains(k));
        let (ctrl, alt, win) = (
            held(&[0x1D, 0xE01D]),
            held(&[0x38, 0xE038]),
            held(&[0xE05B, 0xE05C]),
        );
        // Windows' AltGr arrives as Ctrl+Alt
        let shortcut = win || if self.mac { ctrl } else { ctrl != alt };
        if MODIFIERS.contains(&scan) || scan == LOCK_SCAN || shortcut {
            return Typed::Key; // a repeat that turned into a shortcut: its up goes out too
        }
        let t = layout(scan, held(&[0x2A, 0x36]), alt, self.caps);
        if t != Typed::Key {
            self.typed.push(scan);
        }
        t
    }

    /// `true` when `e` completes a double tap of Ctrl (alone: no other key, click or scroll in between),
    /// which brings the cursor home. Auto-repeat of a held Ctrl is not a tap.
    pub fn home(&mut self, e: &InputEvent, now: Instant) -> bool {
        match *e {
            InputEvent::Move { .. } => {}
            InputEvent::Key {
                scan: 0x1D | 0xE01D,
                down: true,
            } => match self.ctrl_down {
                Some(_) => {} // auto-repeat
                None if self.tapped.is_some_and(|t| now - t < TAP) => {
                    self.tapped = None;
                    return true;
                }
                None => self.ctrl_down = Some((now, true)),
            },
            InputEvent::Key {
                scan: 0x1D | 0xE01D,
                down: false,
            } => {
                self.tapped = self
                    .ctrl_down
                    .take()
                    .filter(|(at, clean)| *clean && now - *at < TAP)
                    .map(|_| now);
            }
            _ => {
                self.tapped = None;
                if let Some((_, clean)) = &mut self.ctrl_down {
                    *clean = false;
                }
            }
        }
        false
    }

    /// The frame for `e`, if any: moves scaled, Ctrl↔⌘ swapped, the lock key toggling the lock.
    pub fn shape(&mut self, e: InputEvent) -> Option<Msg> {
        Some(match e {
            InputEvent::Move { dx, dy } => {
                let (fx, fy) = (
                    dx as f32 * self.speed + self.rest.0,
                    dy as f32 * self.speed + self.rest.1,
                );
                let (mx, my) = (fx.trunc(), fy.trunc());
                self.rest = (fx - mx, fy - my);
                if mx == 0.0 && my == 0.0 {
                    return None;
                }
                Msg::Input(InputEvent::Move {
                    dx: mx as i32,
                    dy: my as i32,
                })
            }
            InputEvent::Wheel { dx, dy } => {
                let (fx, fy) = (
                    dx as f32 * self.scroll_speed + self.wheel_rest.0,
                    dy as f32 * self.scroll_speed + self.wheel_rest.1,
                );
                let (wx, wy) = (fx.trunc(), fy.trunc());
                self.wheel_rest = (fx - wx, fy - wy);
                if wx == 0.0 && wy == 0.0 {
                    return None;
                }
                Msg::Input(InputEvent::Wheel {
                    dx: wx as i32,
                    dy: wy as i32,
                })
            }
            InputEvent::Key {
                scan: LOCK_SCAN,
                down,
            } => {
                if !down {
                    return None;
                }
                self.locked = !self.locked;
                Msg::Lock { on: self.locked }
            }
            InputEvent::Key { scan, down } if self.swap_ctrl_cmd => {
                // Ctrl sits where ⌘ does in every shortcut; the Win key (⌘'s spot) takes Ctrl's place
                let scan = match scan {
                    0x1D => 0xE05B,
                    0xE01D => 0xE05C,
                    0xE05B => 0x1D,
                    0xE05C => 0xE01D,
                    s => s,
                };
                Msg::Input(InputEvent::Key { scan, down })
            }
            e => Msg::Input(e),
        })
    }
}

/// Smooth scrolling: a whole wheel notch from a real wheel goes out as small steps over ~90 ms, so the
/// other side scrolls in pixels instead of jumping a line. New notches join what is pending, so a fast
/// spin never queues up lag. Trackpad deltas are already fine and pass through unchanged.
/// `ponytail:` fixed 6 steps / 90 ms; tune on real hardware if it feels stepped.
struct Smooth {
    /// what is still to send, in 1/120-notch units
    pending: (i32, i32),
    /// when the burst started, while one is running
    at: Option<Instant>,
    /// steps sent in this burst
    sent: u32,
}

const SMOOTH_STEPS: u32 = 6;
const SMOOTH_MS: u64 = 90;
const SMOOTH_STEP: Duration = Duration::from_millis(SMOOTH_MS / SMOOTH_STEPS as u64);

impl Smooth {
    fn new() -> Self {
        Self {
            pending: (0, 0),
            at: None,
            sent: 0,
        }
    }

    /// The notch in `(dx, dy)`, if it is one: a real wheel steps by whole 120s on one axis.
    fn notch(dx: i32, dy: i32) -> Option<(i32, i32)> {
        let whole = |d: i32| d != 0 && d % 120 == 0;
        match (dx, dy) {
            (0, dy) if whole(dy) => Some((0, dy)),
            (dx, 0) if whole(dx) => Some((dx, 0)),
            _ => None,
        }
    }

    /// Adds a notch, starting a burst if none is running.
    fn push(&mut self, (dx, dy): (i32, i32), now: Instant) {
        self.pending = (self.pending.0 + dx, self.pending.1 + dy);
        if self.at.is_none() {
            self.at = Some(now);
            self.sent = 0;
        }
    }

    fn active(&self) -> bool {
        self.at.is_some()
    }

    /// When the next step is due.
    fn due(&self) -> Option<Instant> {
        self.at.map(|t| t + SMOOTH_STEP * (self.sent + 1))
    }

    /// The next frame: an even share of what is pending, the rest on the last step, so the sum is exact.
    fn step(&mut self) -> Option<(i32, i32)> {
        let (px, py) = self.pending;
        let left = SMOOTH_STEPS - self.sent;
        let (dx, dy) = if left <= 1 {
            (px, py)
        } else {
            (px / left as i32, py / left as i32)
        };
        self.pending = (px - dx, py - dy);
        self.sent += 1;
        if self.sent >= SMOOTH_STEPS || self.pending == (0, 0) {
            self.at = None;
        }
        (dx != 0 || dy != 0).then_some((dx, dy))
    }
}

/// Sender side: capture local input and stream it until the peer returns control, Ctrl+Alt+Esc, or an error.
/// Local input is always restored before returning. `drag`: a file drag crossing along (its transfer batch).
/// Returns the batch of a file drag the peer sent back with the cursor, if any.
#[allow(clippy::too_many_arguments)] // one call per session; the fields are the wire message
pub async fn send_session(
    tls: &Tls,
    engine: Arc<dyn SpatialPlatformEngine>,
    to: SocketAddr,
    expect: &str,
    portal: Portal,
    y: f32,
    mut tune: Tune,
    drag: Option<u64>,
) -> io::Result<Option<u64>> {
    let (s, _) = tls.connect(to, Some(expect)).await?;
    let (mut rd, mut wr) = tokio::io::split(s);
    let (tx, mut rx) = unbounded_channel();
    let m = portal.monitor;
    crate::platform::feed();
    // before Enter: when capture fails (a Mac without Accessibility), the peer's cursor must not jump to its edge
    engine
        .start_capture((m.x + m.w / 2.0, m.y + m.h / 2.0), tx)
        .map_err(io::Error::other)?;
    let mut alive = tokio::time::interval(Duration::from_millis(500));
    // The driven app answers with a frame on every 1 s tick. Anything else it sends counts too; the reader
    // records when the last one arrived so a hung app (while QUIC keep-alives still work) is noticed.
    let started = Instant::now();
    let heard = Arc::new(AtomicU64::new(0));
    let heard_read = heard.clone();
    // whole wheel notches waiting to go out as smooth steps
    let mut smooth = Smooth::new();

    // reading in its own task keeps frames intact when the select below picks the other branch
    // shortcut: the Client's clipboard only comes back on an edge return, not on Ctrl+Alt+Esc; add a Leave ack if needed.
    // a silently dead peer (QUIC idle timeout) stays TimedOut, so the user is told it stopped answering
    let closed = |e: io::Error| {
        if e.kind() == io::ErrorKind::TimedOut {
            e
        } else {
            io::Error::new(io::ErrorKind::ConnectionAborted, "peer closed the session")
        }
    };
    let mut returned = tokio::spawn(async move {
        let mut drag = None;
        loop {
            match read_msg(&mut rd).await {
                Ok(m) => {
                    heard_read.store(started.elapsed().as_millis() as u64, Ordering::SeqCst);
                    match m {
                        Msg::Return { y } => return Ok((y, drag)),
                        Msg::Drag { batch } => drag = Some(batch),
                        Msg::Refuse(r) => {
                            return Err(io::Error::new(io::ErrorKind::PermissionDenied, r))
                        }
                        Msg::Clipboard { len } => match read_clipboard(&mut rd, len).await {
                            Ok(Some(text)) => {
                                set_clipboard_text(&text);
                                *LAST_SHARED.lock().unwrap() = Some(text);
                            }
                            Ok(None) => {}
                            Err(e) => return Err(closed(e)),
                        },
                        _ => {}
                    }
                }
                Err(e) => return Err(closed(e)),
            }
        }
    });
    let (mut back_y, mut back_drag) = (y, None);
    let ended = END.notified();
    tokio::pin!(ended);
    ended.as_mut().enable();
    let result: io::Result<()> = async {
        timeout(WRITE_TIMEOUT, send(&mut wr, Msg::Enter { edge: portal.edge, y, dwell: tune.dwell })).await??;
        if let Some(batch) = drag {
            timeout(WRITE_TIMEOUT, send(&mut wr, Msg::Drag { batch })).await??;
        }
        // after capture is on: reading the clipboard (it may wait for a picture being read) never holds the cursor at the edge
        let fresh = clipboard_text().filter(|t| LAST_SHARED.lock().unwrap().as_ref() != Some(t));
        timeout(WRITE_TIMEOUT, write_clipboard(&mut wr, fresh.clone())).await??;
        if fresh.is_some() {
            *LAST_SHARED.lock().unwrap() = fresh;
        }
        // the peer only starts its loop after Enter: its heartbeat clock starts here, not at connect, so a slow
        // capture/clipboard setup on this side can never be mistaken for a silent peer
        heard.fetch_max(started.elapsed().as_millis() as u64, Ordering::SeqCst);
        // an event read past a run of moves, handled next turn
        let mut held: Option<Captured> = None;
        loop {
            let c = match held.take() {
                Some(c) => Some(c),
                None => tokio::select! {
                    c = rx.recv() => c,
                    r = &mut returned => {
                        (back_y, back_drag) = r.unwrap_or_else(|e| Err(closed(io::Error::other(e))))?;
                        return Ok(());
                    }
                    _ = &mut ended => Some(Captured::Escape),
                    _ = alive.tick() => {
                        crate::platform::feed();
                        if peer_silent(started.elapsed().as_millis() as u64, heard.load(Ordering::SeqCst)) {
                            // the peer app stopped ticking: give this computer's cursor and input back now, even
                            // though QUIC keep-alives still answer (it is the app that hung, not the network)
                            let _ = timeout(WRITE_TIMEOUT, send(&mut wr, Msg::Leave)).await;
                            return Err(io::Error::new(io::ErrorKind::TimedOut, "the other computer's app stopped answering"));
                        }
                        continue;
                    }
                    _ = tokio::time::sleep_until(smooth.due().unwrap_or_else(|| Instant::now() + Duration::from_secs(60)).into()), if smooth.active() => {
                        if let Some((dx, dy)) = smooth.step() {
                            if let Some(msg) = tune.shape(InputEvent::Wheel { dx, dy }) {
                                timeout(WRITE_TIMEOUT, send(&mut wr, msg)).await??;
                            }
                        }
                        continue;
                    }
                },
            };
            let e = match c {
                Some(Captured::Input(InputEvent::Move { mut dx, mut dy })) => {
                    // moves that piled up while a write was slow go as one: the pointer never replays old motion
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Captured::Input(InputEvent::Move { dx: x, dy: y }) => (dx, dy) = (dx.saturating_add(x), dy.saturating_add(y)),
                            other => {
                                held = Some(other);
                                break;
                            }
                        }
                    }
                    InputEvent::Move { dx, dy }
                }
                Some(Captured::Input(e)) => e,
                Some(Captured::Escape) | None => {
                    let _ = timeout(WRITE_TIMEOUT, send(&mut wr, Msg::Leave)).await;
                    return Ok(());
                }
            };
            if tune.home(&e, Instant::now()) {
                let _ = timeout(WRITE_TIMEOUT, send(&mut wr, Msg::Leave)).await;
                return Ok(());
            }
            match tune.typed(&e) {
                Typed::Key => {}
                Typed::Nothing => continue,
                Typed::Text(text) => {
                    timeout(WRITE_TIMEOUT, write_text(&mut wr, &text)).await??;
                    continue;
                }
            }
            if tune.smooth {
                if let InputEvent::Wheel { dx, dy } = e {
                    if let Some(d) = Smooth::notch(dx, dy) {
                        smooth.push(d, Instant::now());
                        continue;
                    }
                }
            }
            if let Some(msg) = tune.shape(e) {
                if let Msg::Lock { on } = msg {
                    LOCKED.store(on, Ordering::SeqCst);
                }
                timeout(WRITE_TIMEOUT, send(&mut wr, msg)).await??;
            }
        }
    }
    .await;
    LOCKED.store(false, Ordering::SeqCst);
    returned.abort();
    engine.stop_capture(portal.point(back_y, RETURN_INSET));
    result.map(|()| back_drag)
}

/// Where received input goes: the real OS, or the simulator window.
pub trait Sink: Send {
    /// Every monitor of this device, global physical px.
    fn screens(&self) -> Vec<Rect>;
    fn inject(&mut self, e: Injected);
    /// The cursor entered this device through its entry edge at `y` (fraction along it).
    fn entered(&mut self, _y: f32) {}
    /// Clipboard text to hand back with control; the simulator has none of its own.
    fn clipboard(&self) -> Option<String> {
        None
    }
    fn set_clipboard(&mut self, _text: String) {}
    /// A file drag came along with the cursor; its files arrive as transfer batch `batch`.
    fn drag(&mut self, _batch: u64) {}
    /// One of this device's own portals the cursor is pushing against at `(x, y)`: the way on to a third
    /// device (a chain). Never back to the device driving this one.
    fn hop(&self, _x: f64, _y: f64) -> Option<Hop> {
        None
    }
}

/// The next device of a chain: where it is, the portal (and fraction along it) the cursor leaves through,
/// and whether it takes Text frames.
pub struct Hop {
    pub to: SocketAddr,
    pub fp: String,
    pub portal: Portal,
    pub y: f32,
    pub text: bool,
}

/// Running sessions end on this: driving ones like Ctrl+Alt+Esc, driven ones by handing the cursor back.
static END: Notify = Notify::const_new();

pub fn end_sessions() {
    END.notify_waiters();
}

/// A driven session is running right now. A Windows virtual drag started during one cancels once this goes
/// false, so a stuck OLE loop cannot outlive the session.
static DRIVEN: AtomicBool = AtomicBool::new(false);
/// Bumped at both ends of every driven session; a drag records it so even a quick takeover by another driver
/// counts as "the session this drag belonged to is gone".
static SESSION_EPOCH: AtomicU64 = AtomicU64::new(0);

/// `true` while another device is driving this one (the app-level session loop is running).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn driven() -> bool {
    DRIVEN.load(Ordering::SeqCst)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn session_epoch() -> u64 {
    SESSION_EPOCH.load(Ordering::SeqCst)
}

fn session_edges(in_session: bool) {
    DRIVEN.store(in_session, Ordering::SeqCst);
    SESSION_EPOCH.fetch_add(1, Ordering::SeqCst);
}

/// When the driven session's loop last ran, in ms since `EPOCH`; it ticks every second, so a much older
/// beat means the loop is stuck (the watchdog then clears the session).
static BEAT: AtomicU64 = AtomicU64::new(0);
static EPOCH: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);

fn beat() {
    BEAT.store(EPOCH.elapsed().as_millis() as u64, Ordering::SeqCst);
}

/// How long ago the driven session's loop last ran.
pub fn beat_age() -> Duration {
    EPOCH
        .elapsed()
        .saturating_sub(Duration::from_millis(BEAT.load(Ordering::SeqCst)))
}

/// One frame, pushed out now.
async fn send(w: &mut (impl AsyncWrite + Unpin), m: Msg) -> io::Result<()> {
    w.write_all(&m.encode()).await?;
    w.flush().await
}

/// A pairing frame and the 32 bytes that follow it.
async fn send_pairing(
    w: &mut (impl AsyncWrite + Unpin),
    m: Msg,
    bytes: &[u8; 32],
) -> io::Result<()> {
    let mut b = m.encode().to_vec();
    b.extend_from_slice(bytes);
    w.write_all(&b).await?;
    w.flush().await
}

/// The 32 bytes after a `want` frame.
async fn read_pairing(r: &mut (impl AsyncRead + Unpin), want: Msg) -> io::Result<[u8; 32]> {
    if read_msg(r).await? != want {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            PAIR_UNEXPECTED_FRAME,
        ));
    }
    let mut b = [0; 32];
    r.read_exact(&mut b).await?;
    Ok(b)
}

/// Ask the device at `to` (which must be `expect`, its discovered fingerprint) to pair; `on_code` gets
/// the code both screens show as soon as it is known. Resolves once its user answers (or the request
/// times out).
pub async fn request_pair(
    tls: &Tls,
    to: SocketAddr,
    expect: &str,
    on_code: impl FnOnce(String),
) -> io::Result<PairAnswer> {
    let (mut s, _) = tls.connect(to, Some(expect)).await?;
    let mine = secure::nonce();
    send_pairing(&mut s, Msg::PairRequest, &secure::commit(&mine)).await?;
    let theirs = timeout(Duration::from_secs(5), read_pairing(&mut s, Msg::PairNonce)).await??;
    send_pairing(&mut s, Msg::PairReveal, &mine).await?;
    on_code(secure::pairing_code(&tls.me, expect, &mine, &theirs));
    match timeout(PAIR_TIMEOUT + Duration::from_secs(5), read_msg(&mut s)).await? {
        Ok(Msg::PairResponse(answer)) => Ok(answer),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            PAIR_UNEXPECTED_REPLY,
        )),
        Err(e) => Err(e),
    }
}

/// Answering side, after the PairRequest frame from `asker`: the code to show, once the asker revealed
/// the nonce it committed to before seeing ours.
async fn answer_pair(s: &mut Stream, asker: &str, me: &str) -> io::Result<String> {
    let mut committed = [0; 32];
    s.read_exact(&mut committed).await?;
    let mine = secure::nonce();
    send_pairing(s, Msg::PairNonce, &mine).await?;
    let theirs = read_pairing(s, Msg::PairReveal).await?;
    if secure::commit(&theirs) != committed {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            PAIR_NONCE_MISMATCH,
        ));
    }
    Ok(secure::pairing_code(asker, me, &theirs, &mine))
}

/// How long the other device's user has to accept a pairing request.
pub const PAIR_TIMEOUT: Duration = Duration::from_secs(30);

/// A stream to paired device `expect`'s `service`, once it answered that it shares it.
pub async fn open(tls: &Tls, to: SocketAddr, expect: &str, service: Service) -> io::Result<Stream> {
    let (mut s, _) = tls.connect(to, Some(expect)).await?;
    send(&mut s, Msg::Open(service)).await?;
    match timeout(Duration::from_secs(5), s.read_u8()).await?? {
        1 => Ok(s),
        _ => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            service.not_shared(),
        )),
    }
}

/// Tell paired device `expect` it now sits on this device's `edge` (`None`: off its screens), so it puts
/// this one on its opposite edge. `false`: it has no room left there.
pub async fn place(
    tls: &Tls,
    to: SocketAddr,
    expect: &str,
    edge: Option<Edge>,
) -> io::Result<bool> {
    layout(tls, to, expect, Msg::Place(edge)).await
}

/// Tell paired device `expect` this one forgot it, so it forgets this one too.
pub async fn unpair(tls: &Tls, to: SocketAddr, expect: &str) -> io::Result<bool> {
    layout(tls, to, expect, Msg::Unpair).await
}

async fn layout(tls: &Tls, to: SocketAddr, expect: &str, m: Msg) -> io::Result<bool> {
    let (mut s, _) = tls.connect(to, Some(expect)).await?;
    send(&mut s, m).await?;
    Ok(timeout(Duration::from_secs(5), s.read_u8()).await?? == 1)
}

/// A driver's connection waiting for the screen: stream, its fingerprint, entry edge and position, edge delay (ms).
type Incoming = (Stream, String, Edge, f32, u16);

/// Receiving side. Every stream is handled on its own: a pairing request (answered by `ask_pair` with
/// the address and fingerprint of the asking device and the code to show), a service (`allow_service`,
/// then `on_service` owns the stream), a layout change (`on_place`: placed, taken off or unpaired; its answer goes back), or an
/// input session, which only devices passing `allow_session` (paired fingerprints) may start. One
/// session at a time: a new driver takes over, handing the cursor back to the current one.
/// `make_sink` gets the driving device's fingerprint and the edge the cursor enters (and leaves) through.
#[allow(clippy::too_many_arguments)]
pub async fn serve<S: Sink, F: Future<Output = PairAnswer> + Send + 'static>(
    tls: Arc<Tls>,
    port: u16,
    allow_session: impl Fn(&str) -> Result<(), Refusal> + Send + Sync + 'static,
    ask_pair: impl Fn(IpAddr, String, String) -> F + Send + Sync + 'static,
    allow_service: impl Fn(Service, &str) -> bool + Send + Sync + 'static,
    on_service: impl Fn(Service, String, Stream) + Send + Sync + 'static,
    on_place: impl Fn(&str, Layout) -> bool + Send + Sync + 'static,
    mut make_sink: impl FnMut(&str, Edge) -> Option<S>,
) -> io::Result<()> {
    let mut listener = tls.listen_when_free(port).await?;
    let (tx, mut rx) = mpsc::channel::<Incoming>(1);
    let host = Arc::new((allow_session, ask_pair, allow_service, on_service, on_place));
    let listener_host = host.clone();
    let t = tls.clone();
    tokio::spawn(async move {
        while let Ok((mut s, who, from)) = listener.accept().await {
            let (t, tx, host) = (t.clone(), tx.clone(), listener_host.clone());
            tokio::spawn(async move {
                let (allow_session, ask_pair, allow_service, on_service, on_place) = &*host;
                let Ok(Ok(first)) = timeout(Duration::from_secs(5), read_msg(&mut s)).await else {
                    return;
                };
                match first {
                    Msg::PairRequest => {
                        // a wrong reveal (or none) drops the request without a prompt
                        let code =
                            match timeout(Duration::from_secs(5), answer_pair(&mut s, &who, &t.me))
                                .await
                            {
                                Ok(Ok(code)) => code,
                                Ok(Err(e)) => {
                                    journal!(
                                        "pairing request from {}… ({}) dropped: {e}",
                                        &who[..who.len().min(12)],
                                        from.ip()
                                    );
                                    return;
                                }
                                Err(_) => return,
                            };
                        let answer = ask_pair(from.ip(), who, code).await;
                        let _ = send(&mut s, Msg::PairResponse(answer)).await;
                    }
                    Msg::Enter { edge, y, dwell } => match allow_session(&who) {
                        Ok(()) => {
                            let _ = tx.send((s, who, edge, y, dwell)).await;
                        }
                        Err(r) => {
                            journal!(
                                "kvm: refused a session from {}… ({r:?})",
                                &who[..who.len().min(12)]
                            );
                            refuse(s, r).await
                        }
                    },
                    Msg::Open(service) => {
                        let ok = allow_service(service, &who);
                        if s.write_all(&[ok as u8]).await.is_ok() && s.flush().await.is_ok() && ok {
                            on_service(service, who, s);
                        }
                    }
                    m @ (Msg::Place(_) | Msg::Unpair) => {
                        let ok = on_place(
                            &who,
                            if let Msg::Place(edge) = m {
                                Layout::Place(edge)
                            } else {
                                Layout::Unpair
                            },
                        );
                        let _ = timeout(WRITE_TIMEOUT, async {
                            s.write_all(&[ok as u8]).await?;
                            s.shutdown().await
                        })
                        .await;
                    }
                    _ => {}
                }
            });
        }
    });
    let mut next = None;
    loop {
        let (s, who, edge, y, dwell) = match next.take() {
            Some(i) => i,
            None => rx
                .recv()
                .await
                .ok_or_else(|| io::Error::other("kvm listener stopped"))?,
        };
        // Pairing, input permission, the lock screen or a pause may have changed while this waited
        // for the previous session to end: ask again right before the session starts.
        if let Err(r) = (host.0)(&who) {
            tokio::spawn(refuse(s, r));
            continue;
        }
        let Some(mut sink) = make_sink(&who, edge.opposite()) else {
            tokio::spawn(refuse(s, Refusal::NoScreen));
            continue;
        };
        match session(s, &mut sink, edge, y, dwell, &tls, &mut rx).await {
            Ok(Some(taken)) => {
                journal!(
                    "kvm: driven session handed over to {}…",
                    &taken.1[..taken.1.len().min(12)]
                );
                next = Some(taken)
            }
            Ok(None) => journal!("kvm: driven session ended"),
            Err(e) => journal!("kvm: driven session ended: {e}"),
        }
    }
}

/// Turn a session down; `shutdown` waits until the driver has the Refuse.
async fn refuse(mut s: Stream, r: Refusal) {
    let _ = timeout(WRITE_TIMEOUT, async {
        send(&mut s, Msg::Refuse(r)).await?;
        s.shutdown().await
    })
    .await;
}

/// The driver's input forwarded on to the next device of a chain until that one hands the cursor back.
struct Relay {
    wr: WriteHalf<Stream>,
    back: UnboundedReceiver<Back>,
    reader: JoinHandle<()>,
    portal: Portal,
    y: f32,
    /// the next device takes Text frames
    text: bool,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

enum Back {
    Clipboard(String),
    Return(f32),
    Gone,
}

async fn start_relay(
    tls: &Tls,
    hop: Hop,
    clipboard: Option<String>,
    dwell: Duration,
) -> io::Result<Relay> {
    let (c, _) = tls.connect(hop.to, Some(&hop.fp)).await?;
    let (mut rd, mut wr) = tokio::io::split(c);
    timeout(WRITE_TIMEOUT, async {
        send(
            &mut wr,
            Msg::Enter {
                edge: hop.portal.edge,
                y: hop.y,
                dwell: dwell.as_millis() as u16,
            },
        )
        .await?;
        write_clipboard(&mut wr, clipboard).await
    })
    .await??;
    let (tx, back) = unbounded_channel();
    let reader = tokio::spawn(async move {
        loop {
            let b = match read_msg(&mut rd).await {
                Ok(Msg::Return { y }) => Back::Return(y),
                Ok(Msg::Clipboard { len }) => match read_clipboard(&mut rd, len).await {
                    Ok(Some(text)) => Back::Clipboard(text),
                    Ok(None) => continue,
                    Err(_) => Back::Gone,
                },
                Ok(Msg::Refuse(_)) | Err(_) => Back::Gone,
                Ok(_) => continue,
            };
            let last = !matches!(b, Back::Clipboard(_));
            if tx.send(b).is_err() || last {
                return;
            }
        }
    });
    Ok(Relay {
        wr,
        back,
        reader,
        portal: hop.portal,
        y: hop.y,
        text: hop.text,
    })
}

/// Give the cursor back to the driver at `y` along the entry edge: changed clipboard first (it stops
/// reading once it sees Return), then a drag going along, then Return.
async fn hand_back(
    s: &mut (impl AsyncWrite + Unpin),
    sink: &impl Sink,
    seen: &Option<String>,
    drag: Option<u64>,
    y: f32,
) -> io::Result<()> {
    let now = sink.clipboard();
    if now != *seen {
        write_clipboard(s, now).await?;
    }
    if let Some(batch) = drag {
        DRAG_OUT.store(0, Ordering::SeqCst);
        send(s, Msg::Drag { batch }).await?;
    }
    send(s, Msg::Return { y }).await
}

/// One driven session. Ends with `Some` when another driver took over (its connection, to start next).
async fn session(
    mut s: impl AsyncRead + AsyncWrite + Unpin,
    sink: &mut impl Sink,
    edge: Edge,
    y: f32,
    dwell: u16,
    tls: &Tls,
    waiting: &mut mpsc::Receiver<Incoming>,
) -> io::Result<Option<Incoming>> {
    enum Ev {
        Frame(io::Result<Msg>),
        Back(Back),
        Waiting(Option<Incoming>),
        End,
        Beat,
    }
    beat();
    session_edges(true);
    let mut ticks = tokio::time::interval(Duration::from_secs(1));
    let (mut rcv, first) = Receiver::enter(sink.screens(), edge, y);
    rcv.dwell = Duration::from_millis(dwell.into());
    // since when the cursor pushes into one of our own portals (on to a further device)
    let mut hop_since = None::<Instant>;
    sink.inject(first);
    sink.entered(y);
    DRAG_OUT.store(0, Ordering::SeqCst);
    // hand the clipboard back only if it changed here, so the driver's own (maybe an image) survives
    let mut seen = sink.clipboard();
    let (mut frames, mut relay, mut retry_at) = (Frames::default(), None::<Relay>, Instant::now());
    let ended = END.notified();
    tokio::pin!(ended);
    ended.as_mut().enable();
    let result = loop {
        let ev = tokio::select! {
            m = frames.next(&mut s) => Ev::Frame(m),
            b = async {
                match relay.as_mut() {
                    Some(r) => r.back.recv().await.unwrap_or(Back::Gone),
                    None => std::future::pending().await,
                }
            } => Ev::Back(b),
            i = waiting.recv() => Ev::Waiting(i),
            _ = &mut ended => Ev::End,
            _ = ticks.tick() => Ev::Beat,
        };
        let m = match ev {
            Ev::Frame(Ok(m)) => m,
            Ev::Frame(Err(e)) => break Err(e),
            Ev::Waiting(None) => break Err(io::Error::other("kvm listener stopped")),
            // another device takes over, or the user ended it here: the cursor goes back to its driver
            Ev::Waiting(Some(i)) => {
                break hand_back(&mut s, sink, &seen, None, rcv.along())
                    .await
                    .map(|()| Some(i))
            }
            // a lock screen or UAC prompt here: the driver gets its cursor back and is told why
            Ev::End if crate::platform::secure_desktop() => {
                break send(&mut s, Msg::Refuse(Refusal::Secure))
                    .await
                    .map(|()| None)
            }
            Ev::End => {
                break hand_back(&mut s, sink, &seen, None, rcv.along())
                    .await
                    .map(|()| None)
            }
            Ev::Beat => {
                beat();
                // screens may have changed during a long session (P2 hot-plug)
                rcv.resize(sink.screens());
                // App-level heartbeat: the driver releases its cursor after 3 s without one, even when QUIC
                // keep-alives still answer. Reusing Lock{off} keeps the wire format: drivers ignore it.
                match timeout(WRITE_TIMEOUT, send(&mut s, Msg::Lock { on: false })).await {
                    Ok(Ok(())) => continue,
                    Ok(Err(e)) => break Err(e),
                    Err(_) => {
                        break Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the driver stopped reading the session",
                        ))
                    }
                }
            }
            Ev::Back(Back::Clipboard(text)) => {
                sink.set_clipboard(text);
                continue;
            }
            Ev::Back(b) => {
                let r = relay.take().expect("Back only while relaying");
                let (x, y) = r
                    .portal
                    .point(if let Back::Return(y) = b { y } else { r.y }, RETURN_INSET);
                sink.inject(rcv.place(x, y));
                continue;
            }
        };
        if let Some(r) = relay.as_mut() {
            let sent = match m {
                Msg::Input(_) | Msg::Lock { .. } => {
                    if let Msg::Lock { on } = m {
                        rcv.locked = on;
                        DRIVEN_LOCKED.store(on, Ordering::SeqCst);
                    }
                    matches!(timeout(WRITE_TIMEOUT, send(&mut r.wr, m)).await, Ok(Ok(())))
                }
                Msg::Clipboard { len } => match read_clipboard(&mut s, len).await {
                    Ok(Some(text)) => {
                        sink.set_clipboard(text.clone());
                        seen = Some(text.clone());
                        matches!(
                            timeout(WRITE_TIMEOUT, write_clipboard(&mut r.wr, Some(text))).await,
                            Ok(Ok(()))
                        )
                    }
                    Ok(None) => true,
                    Err(e) => break Err(e),
                },
                Msg::Text { len } => match read_clipboard(&mut s, len).await {
                    // a device further on that doesn't know Text frames would end the session on one
                    Ok(Some(text)) if r.text => matches!(
                        timeout(WRITE_TIMEOUT, write_text(&mut r.wr, &text)).await,
                        Ok(Ok(()))
                    ),
                    Ok(_) => true,
                    Err(e) => break Err(e),
                },
                Msg::Leave => {
                    let _ = timeout(WRITE_TIMEOUT, send(&mut r.wr, Msg::Leave)).await;
                    break Ok(None);
                }
                _ => true,
            };
            if !sent {
                // the next device stopped answering: the cursor comes back out of its portal here
                let r = relay.take().expect("relaying");
                let (x, y) = r.portal.point(r.y, RETURN_INSET);
                sink.inject(rcv.place(x, y));
            }
            continue;
        }
        match m {
            Msg::Input(e) => {
                let out = DRAG_OUT.load(Ordering::SeqCst);
                if out != 0 {
                    rcv.drag_out = Some(out);
                }
                match rcv.apply(e, Instant::now()) {
                    Applied::Inject(i) => {
                        let at = if let Injected::MoveTo { x, y } = i {
                            Some((x, y))
                        } else {
                            None
                        };
                        sink.inject(i);
                        let Some((x, y)) = at else { continue };
                        if rcv.buttons != 0
                            || rcv.locked
                            || Instant::now() < retry_at
                            || !rcv.settled(Instant::now())
                        {
                            hop_since = None;
                            continue;
                        }
                        let Some(hop) = sink.hop(x, y) else {
                            hop_since = None;
                            continue;
                        };
                        if hop_since.get_or_insert_with(Instant::now).elapsed() >= rcv.dwell {
                            hop_since = None;
                            match start_relay(tls, hop, sink.clipboard(), rcv.dwell).await {
                                Ok(r) => relay = Some(r),
                                Err(e) => {
                                    journal!("kvm chain: {e}");
                                    retry_at = Instant::now() + Duration::from_secs(1);
                                    // no reconnect storm at that edge
                                }
                            }
                        }
                    }
                    Applied::Many(all) => all.into_iter().for_each(|i| sink.inject(i)),
                    Applied::Return(y) => {
                        sink.inject(rcv.off_edge());
                        break hand_back(&mut s, sink, &seen, rcv.drag_out, y)
                            .await
                            .map(|()| None);
                    }
                }
            }
            Msg::Clipboard { len } => match read_clipboard(&mut s, len).await {
                Ok(Some(text)) => {
                    sink.set_clipboard(text.clone());
                    seen = Some(text);
                }
                Ok(None) => {}
                Err(e) => break Err(e),
            },
            Msg::Text { len } => match read_clipboard(&mut s, len).await {
                Ok(Some(text)) => sink.inject(Injected::Text { text }),
                Ok(None) => {}
                Err(e) => break Err(e),
            },
            Msg::Leave => break Ok(None),
            Msg::Lock { on } => {
                rcv.locked = on;
                DRIVEN_LOCKED.store(on, Ordering::SeqCst);
            }
            Msg::Drag { batch } => {
                rcv.buttons |= 1; // the driver's button is still held: no return until it's released
                sink.drag(batch);
            }
            _ => {}
        }
    };
    DRIVEN_LOCKED.store(false, Ordering::SeqCst);
    for i in rcv.release_all() {
        sink.inject(i);
    }
    session_edges(false);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 500.0,
    };

    #[test]
    fn frames_round_trip_and_reject_garbage() {
        let all = [
            Msg::Enter {
                edge: Edge::Bottom,
                y: 0.25,
                dwell: 150,
            },
            Msg::Input(InputEvent::Move { dx: -7, dy: 300 }),
            Msg::Input(InputEvent::Button {
                button: 5,
                down: true,
            }),
            Msg::Input(InputEvent::Wheel { dx: 0, dy: -240 }),
            Msg::Input(InputEvent::Key {
                scan: 0xE05B,
                down: false,
            }),
            Msg::Return { y: 1.0 },
            Msg::Leave,
            Msg::Refuse(Refusal::NoInput),
            Msg::Lock { on: true },
            Msg::Drag {
                batch: u64::MAX - 1,
            },
            Msg::PairRequest,
            Msg::PairResponse(PairAnswer::NoAnswer),
            Msg::PairNonce,
            Msg::PairReveal,
            Msg::Clipboard { len: MAX_CLIPBOARD },
            Msg::Place(Some(Edge::Top)),
            Msg::Place(None),
            Msg::Unpair,
            Msg::Text { len: MAX_TEXT },
        ];
        for m in all {
            assert_eq!(Msg::decode(&m.encode()), Some(m));
        }
        let mut bad = Msg::Return { y: 0.5 }.encode();
        bad[1..5].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(Msg::decode(&bad), None);
        assert_eq!(Msg::decode(&[3, 9, 1, 0, 0, 0, 0, 0, 0]), None); // button 9
        assert_eq!(Msg::decode(&[0; FRAME]), None);
        assert_eq!(
            Msg::decode(
                &Msg::Clipboard {
                    len: MAX_CLIPBOARD + 1
                }
                .encode()
            ),
            None
        );
        assert_eq!(Msg::decode(&Msg::Text { len: MAX_TEXT + 1 }.encode()), None);
    }

    #[test]
    fn a_pause_refusal_reaches_0_9_peers_as_no_input() {
        // 0.9.x decodes refusal bytes 1–4 only; an unknown 5 aborts its read with
        // "bad kvm frame" and the user sees that instead of a refusal. Send the closest known
        // code, which keeps the driver home with a clean message.
        let frame = Msg::Refuse(Refusal::Paused).encode();
        assert_eq!(frame[0], 11);
        assert_eq!(frame[1], Refusal::NoInput as u8);
        assert_eq!(Msg::decode(&frame), Some(Msg::Refuse(Refusal::NoInput)));
        // the other refusals keep their own byte
        for refusal in [
            Refusal::NotPaired,
            Refusal::NoScreen,
            Refusal::NoInput,
            Refusal::Secure,
        ] {
            assert_eq!(Msg::Refuse(refusal).encode()[1], refusal as u8);
        }
    }

    #[test]
    fn a_peer_that_says_nothing_is_released_after_three_seconds() {
        // a heartbeat arrives: keep capture
        assert!(!peer_silent(1_000, 0));
        assert!(!peer_silent(2_999, 0));
        // nothing for 3 s: the driver gives the cursor back (the select branch does the release)
        assert!(peer_silent(3_000, 0));
        assert!(peer_silent(3_500, 0));
        // a fresh heartbeat resets the clock
        assert!(!peer_silent(6_499, 3_500));
        assert!(peer_silent(6_500, 3_500));
        // a clock that goes backwards (saturating) is not silence
        assert!(!peer_silent(0, 10_000));
    }

    /// A peer accepts the session and then its app says nothing at all (no 1 s heartbeat): the driver must
    /// give the cursor and input back on its own, even though the QUIC link is still fine.
    #[tokio::test]
    async fn a_peer_that_accepts_then_stays_silent_releases_capture_within_three_seconds() {
        let (them, me) = devices();
        let them_fp = them.me.clone();
        let port = 53400; // not used by any other test (53376-53399 are)
        let mut listener = them.listen(port).unwrap();
        tokio::spawn(async move {
            if let Ok((mut s, _, _)) = listener.accept().await {
                let _ = read_msg(&mut s).await; // Enter; then the app is "hung": no heartbeat, no Return
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        let engine = Arc::new(Captor::default());
        let portal = Portal {
            edge: Edge::Right,
            monitor: AREA,
            start: 0.0,
            end: 1.0,
            reach: 100.0,
        };
        let started = Instant::now();
        let e = send_session(
            &me,
            engine.clone(),
            ([127, 0, 0, 1], port).into(),
            &them_fp,
            portal,
            0.5,
            Tune::new(1.0, 1.0, false),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(
            e.kind(),
            io::ErrorKind::TimedOut,
            "the app, not the network, stopped answering: {e}"
        );
        let took = started.elapsed();
        assert!(took >= HEARTBEAT_TIMEOUT, "gave up too early: {took:?}");
        assert!(
            took < HEARTBEAT_TIMEOUT + Duration::from_secs(2),
            "took too long: {took:?}"
        );
        assert!(
            engine.warped.lock().unwrap().is_some(),
            "local input was given back"
        );
    }

    #[tokio::test]
    async fn long_text_goes_as_frames_cut_between_characters() {
        let text = "é".repeat(MAX_TEXT as usize); // 2 bytes each: never cut in half
        let mut wire = Vec::new();
        write_text(&mut wire, &text).await.unwrap();
        let (mut r, mut back) = (&wire[..], String::new());
        while !r.is_empty() {
            let Msg::Text { len } = read_msg(&mut r).await.unwrap() else {
                panic!("not a Text frame")
            };
            assert!(len <= MAX_TEXT);
            back += &read_clipboard(&mut r, len)
                .await
                .unwrap()
                .expect("whole characters");
        }
        assert_eq!(back, text);
    }

    #[test]
    fn pairing_errors_name_the_cause_and_the_next_step() {
        let said = |e: io::Error| explain_pair(&e, "HAONBOOK", "windows", "HINT");
        assert_eq!(
            said(io::Error::new(io::ErrorKind::HostUnreachable, "x")),
            "Can't reach HAONBOOK: HINT"
        );
        assert!(said(io::Error::new(io::ErrorKind::ConnectionRefused, "x"))
            .contains("firewall or a security app"));
        assert!(said(io::Error::new(io::ErrorKind::TimedOut, "x"))
            .starts_with("HAONBOOK stopped answering while pairing"));
        for kind in [
            io::ErrorKind::UnexpectedEof,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionAborted,
        ] {
            assert!(
                said(io::Error::new(kind, "x"))
                    .starts_with("HAONBOOK closed the pairing connection before answering"),
                "{kind:?} gets the closed-connection reason, not a raw io message"
            );
        }
        assert!(said(io::Error::new(
            io::ErrorKind::PermissionDenied,
            secure::WRONG_DEVICE
        ))
        .contains("isn't the one Tenkai found"));
        assert!(said(io::Error::new(
            io::ErrorKind::InvalidData,
            PAIR_NONCE_MISMATCH
        ))
        .contains("failed its security check"));
        assert!(said(io::Error::new(
            io::ErrorKind::InvalidData,
            PAIR_UNEXPECTED_REPLY
        ))
        .contains("same Tenkai version"));
        assert!(
            said(io::Error::new(io::ErrorKind::InvalidData, PAIR_BAD_FRAME))
                .contains("same Tenkai version")
        );
        // an error with no special meaning still names the device and keeps the raw cause
        assert_eq!(
            said(io::Error::other("no async runtime found")),
            "Pairing with HAONBOOK failed: no async runtime found"
        );
    }

    #[test]
    fn errors_say_what_happened_and_what_to_do() {
        let said = |e: io::Error, os: &str| explain(&e, "Phone", os, "HINT");
        let refused = |r: Refusal| io::Error::new(io::ErrorKind::PermissionDenied, r);
        assert_eq!(
            said(
                io::Error::new(io::ErrorKind::HostUnreachable, "timed out"),
                "android"
            ),
            "Can't reach Phone: HINT"
        );
        assert!(said(
            io::Error::new(io::ErrorKind::TimedOut, "timed out"),
            "android"
        )
        .starts_with("Phone stopped answering"));
        assert!(
            said(refused(Refusal::NoInput), "android").contains("open Tenkai → Set up"),
            "a phone without the injector"
        );
        assert_eq!(
            said(refused(Refusal::NoInput), "linux"),
            Refusal::NoInput.text()
        );
        assert!(said(refused(Refusal::NotPaired), "linux").contains("pair them again"));
        assert!(said(
            io::Error::new(io::ErrorKind::PermissionDenied, secure::WRONG_DEVICE),
            "macos"
        )
        .contains("new identity"));
        let other = io::Error::new(io::ErrorKind::PermissionDenied, Service::Files.not_shared());
        assert_eq!(
            said(other, "macos"),
            Service::Files.not_shared(),
            "other reasons pass through verbatim"
        );

        assert!(
            hint("macos", "android", "Phone", false).starts_with("On the phone"),
            "a phone that went quiet is likely asleep"
        );
        assert!(
            hint("macos", "android", "Phone", true).starts_with("On the Mac"),
            "it announces, so this Mac blocks it"
        );
        assert!(hint("windows", "macos", "Mac", true).starts_with("On Mac: System Settings"));
        assert!(hint("macos", "windows", "PC", true).starts_with("On the Mac"));
        assert!(hint("linux", "windows", "PC", true).contains("Windows Firewall"));
        assert!(hint("windows", "linux", "Box", false).contains("Tenkai is open on Box"));
        assert!(hint("windows", "linux", "Box", true).contains("same network"));
    }

    #[test]
    fn a_session_leftover_or_a_games_pinned_cursor_never_crosses() {
        // a driven session leaves the cursor just inside the edge it entered through
        let (mut r, _) = Receiver::enter(vec![AREA], Edge::Right, 0.5);
        let (x, y) = match r.off_edge() {
            Injected::MoveTo { x, y } => (x, y),
            other => panic!("not a move: {other:?}"),
        };
        assert_eq!((x, y), (8.0, 250.0));
        mark_left(x, y);
        assert!(left_behind(x, y), "the leftover spot is not a local push");
        assert!(
            left_behind(x + 1.0, y - 1.0),
            "a pixel of jitter is still the leftover"
        );
        assert!(
            !local_push(true, false, left_behind(x, y), true),
            "a returning driver's arrow must not cross back on its own"
        );
        // the local mouse moved: the cursor is this user's again, even back where it was left
        assert!(!left_behind(x + 40.0, y));
        assert!(local_push(true, false, left_behind(x, y), true));
        // a game hides the pointer or confines it to its window (raw mouse input): its pinned position at
        // the edge is not a push either, even though the local mouse "moved" it there
        assert!(
            !local_push(true, false, false, false),
            "raw game input must never cross"
        );
        // the existing gates still hold
        assert!(!local_push(false, false, false, true), "not at the edge");
        assert!(!local_push(true, true, false, true), "cursor lock is on");
    }

    #[test]
    fn the_edge_light_ignores_a_parked_or_forwarded_pointer() {
        // only this computer's own, live pointer lights an edge
        assert!(edge_light_local(false, false));
        assert!(
            !edge_light_local(true, false),
            "driving another computer: its own pointer is parked/hidden"
        );
        assert!(
            !edge_light_local(false, true),
            "being driven: the cursor is the driver's, forwarded here"
        );
        assert!(!edge_light_local(true, true), "never both");
    }

    #[test]
    fn enters_on_opposite_edge_and_returns_through_it() {
        // sender's portal is its right edge → we enter on our left edge
        let (mut r, first) = Receiver::enter(vec![AREA], Edge::Right, 0.5);
        let t = Instant::now() + COOLDOWN;
        assert_eq!(first, Injected::MoveTo { x: 8.0, y: 250.0 });
        // jitter back toward the edge right after entering must not hand control back
        assert_eq!(
            r.apply(InputEvent::Move { dx: -3, dy: 0 }, t),
            Applied::Inject(Injected::MoveTo { x: 5.0, y: 250.0 })
        );
        assert_eq!(
            r.apply(InputEvent::Move { dx: 95, dy: -50 }, t),
            Applied::Inject(Injected::MoveTo { x: 100.0, y: 200.0 })
        );
        // pushing past the right edge just clamps
        assert_eq!(
            r.apply(InputEvent::Move { dx: 5000, dy: 0 }, t),
            Applied::Inject(Injected::MoveTo { x: 999.0, y: 200.0 })
        );
        assert_eq!(
            r.apply(InputEvent::Move { dx: -5000, dy: 0 }, t),
            Applied::Return(0.4)
        );
    }

    #[test]
    fn the_way_back_waits_for_the_cooldown_and_the_drivers_dwell() {
        let (mut r, _) = Receiver::enter(vec![AREA], Edge::Right, 0.5);
        r.dwell = Duration::from_millis(150);
        let t = Instant::now();
        let push = InputEvent::Move { dx: -50, dy: 0 };
        assert_eq!(
            r.apply(push, t),
            Applied::Inject(Injected::MoveTo { x: 0.0, y: 250.0 }),
            "the end of the flick that brought it in"
        );
        let t = t + COOLDOWN;
        assert!(
            matches!(
                r.apply(push, t + Duration::from_millis(100)),
                Applied::Inject(_)
            ),
            "a push during the cooldown doesn't count: this one starts it"
        );
        // a move off the edge starts the push over
        r.apply(
            InputEvent::Move { dx: 5, dy: 0 },
            t + Duration::from_millis(110),
        );
        assert!(matches!(
            r.apply(push, t + Duration::from_millis(200)),
            Applied::Inject(_)
        ));
        assert!(
            matches!(
                r.apply(push, t + Duration::from_millis(300)),
                Applied::Inject(_)
            ),
            "100 ms of push"
        );
        assert_eq!(
            r.apply(push, t + Duration::from_millis(350)),
            Applied::Return(0.5)
        );
    }

    #[test]
    fn receiver_spans_every_monitor_but_never_their_gaps() {
        // a wide screen and a taller one to its right; the sender sits to our right
        let screens = vec![
            AREA,
            Rect {
                x: 1000.0,
                y: 0.0,
                w: 800.0,
                h: 1000.0,
            },
        ];
        let (mut r, first) = Receiver::enter(screens, Edge::Left, 0.75);
        let t = Instant::now() + COOLDOWN;
        assert_eq!(
            first,
            Injected::MoveTo {
                x: 1791.0,
                y: 750.0
            }
        );
        // moving left below the short screen stops at the tall one's edge, not in the empty corner
        assert_eq!(
            r.apply(InputEvent::Move { dx: -900, dy: 0 }, t),
            Applied::Inject(Injected::MoveTo {
                x: 1000.0,
                y: 750.0
            })
        );
        assert_eq!(
            r.apply(InputEvent::Move { dx: -500, dy: -600 }, t),
            Applied::Inject(Injected::MoveTo { x: 500.0, y: 150.0 })
        );
        // the way back is the right edge of the whole desk
        assert_eq!(
            r.apply(InputEvent::Move { dx: 2000, dy: 0 }, t),
            Applied::Return(0.15)
        );
    }

    #[test]
    fn no_return_while_dragging_and_release_all_unsticks() {
        let (mut r, _) = Receiver::enter(vec![AREA], Edge::Right, 0.5);
        let t = Instant::now() + COOLDOWN;
        r.apply(
            InputEvent::Key {
                scan: 0x1D,
                down: true,
            },
            t,
        );
        r.apply(
            InputEvent::Key {
                scan: 0x2E,
                down: true,
            },
            t,
        );
        r.apply(
            InputEvent::Button {
                button: 1,
                down: true,
            },
            t,
        );
        assert_eq!(
            r.apply(InputEvent::Move { dx: -10, dy: 0 }, t),
            Applied::Inject(Injected::MoveTo { x: 0.0, y: 250.0 })
        );
        assert_eq!(
            r.release_all(),
            vec![
                Injected::Key {
                    scan: 0x2E,
                    down: false
                },
                Injected::Key {
                    scan: 0x1D,
                    down: false
                },
                Injected::Button {
                    button: 1,
                    down: false
                },
            ]
        );
    }

    #[test]
    fn locked_receiver_keeps_the_cursor_until_unlocked() {
        let (mut r, _) = Receiver::enter(vec![AREA], Edge::Right, 0.5);
        let t = Instant::now() + COOLDOWN;
        r.locked = true;
        assert_eq!(
            r.apply(InputEvent::Move { dx: -50, dy: 0 }, t),
            Applied::Inject(Injected::MoveTo { x: 0.0, y: 250.0 })
        );
        r.locked = false;
        assert_eq!(
            r.apply(InputEvent::Move { dx: -1, dy: 0 }, t),
            Applied::Return(0.5)
        );
        assert_eq!(
            r.off_edge(),
            Injected::MoveTo { x: 8.0, y: 250.0 },
            "handed back off the edge, not on our portal to the driver"
        );
    }

    #[test]
    fn tune_scales_without_losing_slow_motion() {
        let mut t = Tune::new(0.5, 1.0, false);
        assert_eq!(
            t.shape(InputEvent::Move { dx: 1, dy: -1 }),
            None,
            "half a pixel is kept, not sent"
        );
        assert_eq!(
            t.shape(InputEvent::Move { dx: 1, dy: -1 }),
            Some(Msg::Input(InputEvent::Move { dx: 1, dy: -1 }))
        );
        let mut fast = Tune::new(1.5, 1.0, false);
        assert_eq!(
            fast.shape(InputEvent::Move { dx: 3, dy: 0 }),
            Some(Msg::Input(InputEvent::Move { dx: 4, dy: 0 }))
        );
        assert_eq!(
            fast.shape(InputEvent::Move { dx: 1, dy: 0 }),
            Some(Msg::Input(InputEvent::Move { dx: 2, dy: 0 }))
        );
    }

    #[test]
    fn tune_scales_scroll_without_losing_partial_notches() {
        let wheel = |dx, dy| Msg::Input(InputEvent::Wheel { dx, dy });
        // half speed of two full notches is one notch's worth in two equal parts
        let mut half = Tune::new(1.0, 0.5, false);
        assert_eq!(
            half.shape(InputEvent::Wheel { dx: 0, dy: -120 }),
            Some(wheel(0, -60))
        );
        assert_eq!(
            half.shape(InputEvent::Wheel { dx: 0, dy: -120 }),
            Some(wheel(0, -60))
        );
        // 0.75× of 3-unit steps: 2 + 2 + 2 + 3 = 9, the fraction carries across events
        let mut carry = Tune::new(1.0, 0.75, false);
        let got: Vec<i32> = (0..4)
            .filter_map(|_| match carry.shape(InputEvent::Wheel { dx: 0, dy: 3 }) {
                Some(Msg::Input(InputEvent::Wheel { dy, .. })) => Some(dy),
                _ => None,
            })
            .collect();
        assert_eq!(got, vec![2, 2, 2, 3], "fractions are kept, never dropped");
    }

    #[test]
    fn smooth_splitter_sums_to_the_notch_and_finishes_within_the_burst() {
        // a whole notch goes out as bounded steps that add up exactly, over at most one burst (~90 ms)
        let t0 = Instant::now();
        let mut s = Smooth::new();
        s.push(Smooth::notch(0, -240).unwrap(), t0);
        let (mut frames, mut at) = (Vec::new(), t0);
        while s.active() {
            at = s.due().unwrap();
            if let Some(d) = s.step() {
                frames.push(d);
            }
        }
        assert_eq!(
            frames.iter().map(|d| d.1).sum::<i32>(),
            -240,
            "the steps add up to the notch"
        );
        assert!(
            frames.len() <= SMOOTH_STEPS as usize,
            "{} frames",
            frames.len()
        );
        assert!(at - t0 <= Duration::from_millis(SMOOTH_MS), "{:?}", at - t0);

        // a notch arriving mid-burst joins it instead of starting a second one
        let mut s = Smooth::new();
        s.push(Smooth::notch(0, 120).unwrap(), t0);
        let mut sum = s.step().unwrap().1 + s.step().unwrap().1;
        let mut n = 2;
        s.push(Smooth::notch(0, 120).unwrap(), t0 + SMOOTH_STEP * 2);
        while s.active() {
            sum += s.step().unwrap().1;
            n += 1;
        }
        assert_eq!(sum, 240, "both notches still add up");
        assert!(n <= SMOOTH_STEPS as usize, "{n} frames");

        // a trackpad's fine deltas are not notches: they pass through unsplit
        assert_eq!(Smooth::notch(0, 60), None);
        assert_eq!(Smooth::notch(0, 3), None);
        assert_eq!(Smooth::notch(120, 120), None, "one axis at a time");
        assert_eq!(Smooth::notch(0, 120), Some((0, 120)));
    }

    #[test]
    fn tune_swaps_ctrl_and_cmd_and_toggles_the_lock() {
        let key = |scan, down| InputEvent::Key { scan, down };
        let mut t = Tune::new(1.0, 1.0, true);
        assert_eq!(
            t.shape(key(0x1D, true)),
            Some(Msg::Input(key(0xE05B, true))),
            "Ctrl+C on the PC is ⌘C on the Mac"
        );
        assert_eq!(
            t.shape(key(0xE05C, false)),
            Some(Msg::Input(key(0xE01D, false)))
        );
        assert_eq!(t.shape(key(0x2E, true)), Some(Msg::Input(key(0x2E, true))));
        assert_eq!(t.shape(key(LOCK_SCAN, true)), Some(Msg::Lock { on: true }));
        assert_eq!(
            t.shape(key(LOCK_SCAN, false)),
            None,
            "the lock key itself never reaches the other device"
        );
        assert_eq!(t.shape(key(LOCK_SCAN, true)), Some(Msg::Lock { on: false }));
        assert_eq!(
            Tune::new(1.0, 1.0, false).shape(key(0x1D, true)),
            Some(Msg::Input(key(0x1D, true)))
        );
    }

    struct Recorder(Arc<Mutex<Vec<Injected>>>);
    impl Sink for Recorder {
        fn screens(&self) -> Vec<Rect> {
            vec![AREA]
        }
        fn inject(&mut self, e: Injected) {
            self.0.lock().unwrap().push(e);
        }
    }

    /// The device listening (behind `serve`) and the one connecting to it.
    fn devices() -> (Arc<Tls>, Tls) {
        use crate::network::secure::Identity;
        (
            Arc::new(Tls::new(&Identity::generate())),
            Tls::new(&Identity::generate()),
        )
    }

    async fn dial(t: &Tls, port: u16) -> Stream {
        t.connect(([127, 0, 0, 1], port).into(), None)
            .await
            .unwrap()
            .0
    }

    #[tokio::test]
    async fn leave_releases_held_keys_on_receiver() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let port = 53398;
        let (them, me) = devices();
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Recorder(g.clone())),
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut s = dial(&me, port).await;
        send(
            &mut s,
            Msg::Enter {
                edge: Edge::Left,
                y: 0.0,
                dwell: 0,
            },
        )
        .await
        .unwrap();
        send(
            &mut s,
            Msg::Input(InputEvent::Key {
                scan: 0x1D,
                down: true,
            }),
        )
        .await
        .unwrap();
        write_text(&mut s, "ça").await.unwrap();
        send(&mut s, Msg::Leave).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(
            *got.lock().unwrap(),
            vec![
                Injected::MoveTo { x: 991.0, y: 0.0 },
                Injected::Key {
                    scan: 0x1D,
                    down: true
                },
                Injected::Text { text: "ça".into() },
                Injected::Key {
                    scan: 0x1D,
                    down: false
                },
            ]
        );
    }

    #[tokio::test]
    async fn unpaired_device_is_refused_until_the_user_accepts_pairing() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let paired = Arc::new(Mutex::new(None::<String>));
        let (g, p1, p2) = (got.clone(), paired.clone(), paired.clone());
        let port = 53397;
        let (them, me) = devices();
        let them_fp = them.me.clone();
        let allow = move |fp: &str| {
            if p1.lock().unwrap().as_deref() == Some(fp) {
                Ok(())
            } else {
                Err(Refusal::NotPaired)
            }
        };
        let ask = move |_, fp: String, _| {
            let p = p2.clone();
            async move {
                *p.lock().unwrap() = Some(fp); // user taps "Pair": remembers who asked, by certificate
                PairAnswer::Accepted
            }
        };
        tokio::spawn(serve(
            them,
            port,
            allow,
            ask,
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Recorder(g.clone())),
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let to: SocketAddr = ([127, 0, 0, 1], port).into();
        let enter = Msg::Enter {
            edge: Edge::Left,
            y: 0.0,
            dwell: 0,
        };

        let mut s = dial(&me, port).await;
        send(&mut s, enter).await.unwrap();
        assert_eq!(
            read_msg(&mut s).await.unwrap(),
            Msg::Refuse(Refusal::NotPaired),
            "the driver is told why"
        );
        assert!(
            got.lock().unwrap().is_empty(),
            "session before pairing must be dropped"
        );

        assert_eq!(
            request_pair(&me, to, &them_fp, |_| {}).await.unwrap(),
            PairAnswer::Accepted
        );
        assert_eq!(paired.lock().unwrap().as_deref(), Some(me.me.as_str()));
        let mut s = dial(&me, port).await;
        send(&mut s, enter).await.unwrap();
        send(&mut s, Msg::Leave).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            *got.lock().unwrap(),
            vec![Injected::MoveTo { x: 991.0, y: 0.0 }]
        );
        // a third device with its own certificate is still a stranger
        let (_, other) = devices();
        let mut s = dial(&other, port).await;
        send(&mut s, enter).await.unwrap();
        assert_eq!(
            read_msg(&mut s).await.unwrap(),
            Msg::Refuse(Refusal::NotPaired)
        );
    }

    /// Main-side engine: capture "works" (holds the input channel open, like a real hook) and
    /// records where the cursor is warped back to.
    #[derive(Default)]
    struct Captor {
        out: Mutex<Option<tokio::sync::mpsc::UnboundedSender<Captured>>>,
        warped: Mutex<Option<(f64, f64)>>,
    }
    impl SpatialPlatformEngine for Captor {
        fn prepare_overlay(&self, _: &dyn crate::platform::OverlayWindow) -> Result<(), String> {
            Ok(())
        }
        fn cursor(&self) -> Option<crate::platform::CursorSample> {
            None
        }
        fn start_capture(
            &self,
            _: (f64, f64),
            out: tokio::sync::mpsc::UnboundedSender<Captured>,
        ) -> Result<(), String> {
            *self.out.lock().unwrap() = Some(out);
            Ok(())
        }
        fn stop_capture(&self, warp_to: (f64, f64)) {
            *self.warped.lock().unwrap() = Some(warp_to);
        }
    }

    #[tokio::test]
    async fn refused_session_says_why_and_gives_input_back() {
        let port = 53394;
        let (them, me) = devices();
        let them_fp = them.me.clone();
        tokio::spawn(serve(
            them,
            port,
            |_| Err(Refusal::NotPaired),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            |_, _| None::<Recorder>,
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let engine = Arc::new(Captor::default());
        let portal = Portal {
            edge: Edge::Right,
            monitor: AREA,
            start: 0.0,
            end: 1.0,
            reach: 100.0,
        };
        let e = send_session(
            &me,
            engine.clone(),
            ([127, 0, 0, 1], port).into(),
            &them_fp,
            portal,
            0.5,
            Tune::new(1.0, 1.0, false),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(e.to_string(), Refusal::NotPaired.text());
        assert_eq!(
            *engine.warped.lock().unwrap(),
            Some(portal.point(0.5, RETURN_INSET))
        );
    }

    #[tokio::test]
    async fn a_layout_change_reaches_the_other_device_and_its_answer_comes_back() {
        let port = 53377;
        let (them, me) = devices();
        let (them_fp, me_fp) = (them.me.clone(), me.me.clone());
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        // room on every edge but the bottom
        let on_place = move |who: &str, l: Layout| {
            g.lock().unwrap().push((who.to_string(), l));
            l != Layout::Place(Some(Edge::Bottom))
        };
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            on_place,
            |_, _| None::<Recorder>,
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let to = ([127, 0, 0, 1], port).into();
        assert!(place(&me, to, &them_fp, Some(Edge::Right)).await.unwrap());
        assert!(!place(&me, to, &them_fp, Some(Edge::Bottom)).await.unwrap());
        assert!(place(&me, to, &them_fp, None).await.unwrap());
        assert!(unpair(&me, to, &them_fp).await.unwrap());
        let want = [
            Layout::Place(Some(Edge::Right)),
            Layout::Place(Some(Edge::Bottom)),
            Layout::Place(None),
            Layout::Unpair,
        ];
        assert_eq!(
            *got.lock().unwrap(),
            want.map(|l| (me_fp.clone(), l)).to_vec(),
            "every change arrives, tagged with who sent it"
        );
    }

    /// A Mac without Accessibility: the hook can't be installed.
    struct NoCapture;
    impl SpatialPlatformEngine for NoCapture {
        fn prepare_overlay(&self, _: &dyn crate::platform::OverlayWindow) -> Result<(), String> {
            Ok(())
        }
        fn cursor(&self) -> Option<crate::platform::CursorSample> {
            None
        }
        fn start_capture(
            &self,
            _: (f64, f64),
            _: tokio::sync::mpsc::UnboundedSender<Captured>,
        ) -> Result<(), String> {
            Err("no Accessibility".into())
        }
    }

    #[tokio::test]
    async fn failed_capture_never_enters_the_peer() {
        let port = 53378;
        let (them, me) = devices();
        let them_fp = them.me.clone();
        let entered = Arc::new(AtomicBool::new(false));
        let seen = entered.clone();
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| {
                seen.store(true, Ordering::SeqCst);
                None::<Recorder>
            },
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let portal = Portal {
            edge: Edge::Right,
            monitor: AREA,
            start: 0.0,
            end: 1.0,
            reach: 100.0,
        };
        let e = send_session(
            &me,
            Arc::new(NoCapture),
            ([127, 0, 0, 1], port).into(),
            &them_fp,
            portal,
            0.5,
            Tune::new(1.0, 1.0, false),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(e.to_string(), "no Accessibility");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            !entered.load(Ordering::SeqCst),
            "the peer's cursor jumped to its edge for a session that never ran"
        );
    }

    struct Drags(Arc<Mutex<Vec<u64>>>);
    impl Sink for Drags {
        fn screens(&self) -> Vec<Rect> {
            vec![AREA]
        }
        fn inject(&mut self, _: Injected) {}
        fn drag(&mut self, batch: u64) {
            self.0.lock().unwrap().push(batch);
        }
    }

    #[tokio::test]
    async fn file_drags_cross_with_the_cursor_both_ways() {
        let port = 53392;
        let drags = Arc::new(Mutex::new(Vec::new()));
        let d = drags.clone();
        let (them, me) = devices();
        let them_fp = them.me.clone();
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Drags(d.clone())),
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let engine = Arc::new(Captor::default());
        let portal = Portal {
            edge: Edge::Right,
            monitor: AREA,
            start: 0.0,
            end: 1.0,
            reach: 100.0,
        };
        let to: SocketAddr = ([127, 0, 0, 1], port).into();
        let e = engine.clone();
        let main = tokio::spawn(async move {
            send_session(
                &me,
                e,
                to,
                &them_fp,
                portal,
                0.5,
                Tune::new(1.0, 1.0, false),
                Some(5),
            )
            .await
        });
        // other sessions in this test binary reset DRAG_OUT when they start; let them settle first
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(
            *drags.lock().unwrap(),
            vec![5],
            "the Client was told a drag came along"
        );
        let push = |dx| {
            engine
                .out
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .send(Captured::Input(InputEvent::Move { dx, dy: 0 }))
                .unwrap()
        };
        push(-50);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            !main.is_finished(),
            "the dragged button is still held: no way back yet"
        );
        DRAG_OUT.store(9, Ordering::SeqCst); // the Client hands its own drag back
        push(-50);
        assert_eq!(
            timeout(Duration::from_secs(2), main)
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
            Some(9)
        );
    }

    /// Receiver's clipboard; records what the Main sent.
    struct Clip {
        own: Arc<Mutex<Option<String>>>,
    }
    impl Sink for Clip {
        fn screens(&self) -> Vec<Rect> {
            vec![AREA]
        }
        fn inject(&mut self, _: Injected) {}
        fn clipboard(&self) -> Option<String> {
            self.own.lock().unwrap().clone()
        }
        fn set_clipboard(&mut self, text: String) {
            *self.own.lock().unwrap() = Some(text);
        }
    }

    async fn crossing(
        port: u16,
        own: Arc<Mutex<Option<String>>>,
        text: Option<&str>,
        copy_on_client: Option<&str>,
    ) -> Option<String> {
        let o = own.clone();
        let (them, me) = devices();
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Clip { own: o.clone() }),
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut s = dial(&me, port).await;
        send(
            &mut s,
            Msg::Enter {
                edge: Edge::Left,
                y: 0.5,
                dwell: 0,
            },
        )
        .await
        .unwrap();
        write_clipboard(&mut s, text.map(String::from))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await; // past the receiver's cooldown
        if let Some(c) = copy_on_client {
            *own.lock().unwrap() = Some(c.into()); // user copies something on the Client
        }
        // entered on the receiver's right edge; pushing right crosses back
        send(&mut s, Msg::Input(InputEvent::Move { dx: 5000, dy: 0 }))
            .await
            .unwrap();
        let mut back = None;
        loop {
            match read_msg(&mut s).await.unwrap() {
                Msg::Clipboard { len } => back = read_clipboard(&mut s, len).await.unwrap(),
                Msg::Return { .. } => return back,
                Msg::Lock { .. } => {} // the app heartbeat (drivers ignore it)
                m => panic!("unexpected {m:?}"),
            }
        }
    }

    #[tokio::test]
    async fn clipboard_travels_with_the_cursor_and_only_when_changed() {
        // Main's text lands on the Client; the Client's new copy comes back before Return
        let own = Arc::new(Mutex::new(Some("old client text".into())));
        let back = crossing(53396, own.clone(), Some("from main"), Some("from client")).await;
        assert_eq!(back.as_deref(), Some("from client"));

        // nothing copied on the Client: nothing is sent back, so the Main's clipboard (maybe an image) survives
        let own = Arc::new(Mutex::new(Some("client text".into())));
        let back = crossing(53395, own.clone(), Some("from main"), None).await;
        assert_eq!(back, None);
        assert_eq!(own.lock().unwrap().as_deref(), Some("from main"));
    }

    #[test]
    fn double_tap_ctrl_comes_home_but_not_shortcuts_or_repeats() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let key = |scan, down| InputEvent::Key { scan, down };
        let mut t = Tune::new(1.0, 1.0, false);
        assert!(!t.home(&key(0x1D, true), at(0)));
        assert!(!t.home(&key(0x1D, false), at(80)));
        assert!(
            !t.home(&InputEvent::Move { dx: 3, dy: 0 }, at(100)),
            "the hand on the mouse doesn't break it"
        );
        assert!(
            t.home(&key(0xE01D, true), at(200)),
            "second tap, either Ctrl"
        );
        // Ctrl+C then Ctrl+V is not a double tap
        let mut t = Tune::new(1.0, 1.0, false);
        for (e, ms) in [
            (key(0x1D, true), 0),
            (key(0x2E, true), 50),
            (key(0x2E, false), 90),
            (key(0x1D, false), 120),
        ] {
            assert!(!t.home(&e, at(ms)));
        }
        assert!(!t.home(&key(0x1D, true), at(200)));
        // auto-repeat of a held Ctrl, Ctrl+click, and a slow second tap
        let mut t = Tune::new(1.0, 1.0, false);
        assert!(!t.home(&key(0x1D, true), at(0)));
        assert!(!t.home(&key(0x1D, true), at(300)));
        let mut t = Tune::new(1.0, 1.0, false);
        t.home(&key(0x1D, true), at(0));
        t.home(
            &InputEvent::Button {
                button: 1,
                down: true,
            },
            at(20),
        );
        t.home(&key(0x1D, false), at(60));
        assert!(!t.home(&key(0x1D, true), at(120)));
        let mut t = Tune::new(1.0, 1.0, false);
        t.home(&key(0x1D, true), at(0));
        t.home(&key(0x1D, false), at(50));
        assert!(!t.home(&key(0x1D, true), at(900)));
    }

    #[test]
    fn layout_turns_characters_into_text_but_not_shortcuts() {
        // a German layout: Y and Z swapped, AltGr+Q = @, ^ is a dead key
        fn german(scan: u16, shift: bool, alt: bool, caps: bool) -> Typed {
            match (scan, alt) {
                (0x15, false) => Typed::Text(if shift != caps { "Z" } else { "z" }.into()),
                (0x10, true) => Typed::Text("@".into()),
                (0x29, false) => Typed::Nothing,
                (0x12, false) => Typed::Text("ê".into()),
                _ => Typed::Key,
            }
        }
        let key = |scan, down| InputEvent::Key { scan, down };
        let mut t = Tune::new(1.0, 1.0, false).text(true, Some(german));
        t.mac = false;
        assert_eq!(t.typed(&key(0x15, true)), Typed::Text("z".into()));
        assert_eq!(
            t.typed(&key(0x15, false)),
            Typed::Nothing,
            "its up went as text with it"
        );
        assert_eq!(
            t.typed(&key(0x2A, true)),
            Typed::Key,
            "Shift itself still goes"
        );
        assert_eq!(t.typed(&key(0x15, true)), Typed::Text("Z".into()));
        assert_eq!(t.typed(&key(0x15, false)), Typed::Nothing);
        assert_eq!(t.typed(&key(0x2A, false)), Typed::Key);
        // AltGr = Ctrl + right Alt on Windows
        for e in [key(0x1D, true), key(0xE038, true)] {
            assert_eq!(t.typed(&e), Typed::Key);
        }
        assert_eq!(t.typed(&key(0x10, true)), Typed::Text("@".into()));
        for e in [key(0x10, false), key(0xE038, false)] {
            t.typed(&e);
        }
        assert_eq!(
            t.typed(&key(0x2E, true)),
            Typed::Key,
            "Ctrl+C stays a shortcut"
        );
        assert_eq!(t.typed(&key(0x2E, false)), Typed::Key);
        t.typed(&key(0x1D, false));
        assert_eq!(
            t.typed(&key(0x29, true)),
            Typed::Nothing,
            "a dead key waits for the next one"
        );
        assert_eq!(t.typed(&key(0x29, false)), Typed::Nothing);
        assert_eq!(t.typed(&key(0x12, true)), Typed::Text("ê".into()));
        assert_eq!(
            t.typed(&key(0x1C, true)),
            Typed::Key,
            "Enter isn't a character"
        );
        assert_eq!(t.typed(&key(0x3A, true)), Typed::Key);
        assert_eq!(
            t.typed(&key(0x15, true)),
            Typed::Text("Z".into()),
            "Caps Lock toggled while driving"
        );
        // plain Alt and Win are shortcuts on Windows; a Mac's Option types characters, its Ctrl doesn't
        assert_eq!(t.typed(&key(0x38, true)), Typed::Key);
        assert_eq!(t.typed(&key(0x10, true)), Typed::Key);
        t.mac = true;
        assert_eq!(t.typed(&key(0x10, true)), Typed::Text("@".into()));
        // no layout (desktop peers) or a peer without Text frames: everything stays positional
        assert_eq!(
            Tune::new(1.0, 1.0, false)
                .text(true, None)
                .typed(&key(0x15, true)),
            Typed::Key
        );
        assert_eq!(
            Tune::new(1.0, 1.0, false)
                .text(false, Some(german))
                .typed(&key(0x15, true)),
            Typed::Key
        );
    }

    /// Device B: forwards to C once its cursor reaches x = 999 (its right edge).
    struct Hopper {
        rec: Arc<Mutex<Vec<Injected>>>,
        next: (SocketAddr, String),
    }
    const RIGHT: Portal = Portal {
        edge: Edge::Right,
        monitor: AREA,
        start: 0.0,
        end: 1.0,
        reach: 120.0,
    };
    impl Sink for Hopper {
        fn screens(&self) -> Vec<Rect> {
            vec![AREA]
        }
        fn inject(&mut self, e: Injected) {
            self.rec.lock().unwrap().push(e);
        }
        fn hop(&self, x: f64, y: f64) -> Option<Hop> {
            (x >= 999.0).then(|| Hop {
                to: self.next.0,
                fp: self.next.1.clone(),
                portal: RIGHT,
                y: (y / 500.0) as f32,
                text: true,
            })
        }
    }

    #[tokio::test]
    async fn cursor_travels_on_through_a_chain_and_back() {
        let (b_rec, c_rec) = (
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
        );
        let (b, me) = devices();
        let c = Arc::new(Tls::new(&crate::network::secure::Identity::generate()));
        let (c_port, b_port) = (53391, 53390);
        let cr = c_rec.clone();
        tokio::spawn(serve(
            c.clone(),
            c_port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Recorder(cr.clone())),
        ));
        let (br, next) = (
            b_rec.clone(),
            (SocketAddr::from(([127, 0, 0, 1], c_port)), c.me.clone()),
        );
        tokio::spawn(serve(
            b,
            b_port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| {
                Some(Hopper {
                    rec: br.clone(),
                    next: next.clone(),
                })
            },
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut s = dial(&me, b_port).await;
        let step = |ms| tokio::time::sleep(Duration::from_millis(ms));
        send(
            &mut s,
            Msg::Enter {
                edge: Edge::Right,
                y: 0.5,
                dwell: 0,
            },
        )
        .await
        .unwrap(); // A's right edge → B's left
        step(300).await; // past B's cooldown
        send(&mut s, Msg::Input(InputEvent::Move { dx: 5000, dy: 0 }))
            .await
            .unwrap(); // across B into C
        step(300).await;
        send(
            &mut s,
            Msg::Input(InputEvent::Key {
                scan: 0x1E,
                down: true,
            }),
        )
        .await
        .unwrap();
        send(
            &mut s,
            Msg::Input(InputEvent::Key {
                scan: 0x1E,
                down: false,
            }),
        )
        .await
        .unwrap();
        send(&mut s, Msg::Input(InputEvent::Move { dx: -5000, dy: 0 }))
            .await
            .unwrap(); // out of C's entry edge
        step(300).await;
        send(
            &mut s,
            Msg::Input(InputEvent::Key {
                scan: 0x30,
                down: true,
            }),
        )
        .await
        .unwrap(); // typed on B again
        step(200).await;
        let c_got = c_rec.lock().unwrap().clone();
        assert_eq!(
            c_got[0],
            Injected::MoveTo { x: 8.0, y: 250.0 },
            "C entered on its left edge, level with B's cursor"
        );
        assert!(
            c_got.contains(&Injected::Key {
                scan: 0x1E,
                down: true
            }) && !c_got.contains(&Injected::Key {
                scan: 0x30,
                down: true
            })
        );
        let b_got = b_rec.lock().unwrap().clone();
        assert!(
            !b_got.contains(&Injected::Key {
                scan: 0x1E,
                down: true
            }),
            "keys typed on C never reach B"
        );
        let back = b_got
            .iter()
            .position(|e| *e == Injected::MoveTo { x: 987.0, y: 250.0 })
            .expect("cursor back out of B's portal");
        assert_eq!(
            b_got[back + 1],
            Injected::Key {
                scan: 0x30,
                down: true
            }
        );
    }

    #[tokio::test]
    async fn a_new_driver_takes_over_and_the_old_one_gets_its_cursor_back() {
        let rec = Arc::new(Mutex::new(Vec::new()));
        let (b, first) = devices();
        let second = Tls::new(&crate::network::secure::Identity::generate());
        let port = 53379; // UDP 53389 is held by a Windows service on some machines
        let r = rec.clone();
        tokio::spawn(serve(
            b,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Recorder(r.clone())),
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut one = dial(&first, port).await;
        send(
            &mut one,
            Msg::Enter {
                edge: Edge::Right,
                y: 0.5,
                dwell: 0,
            },
        )
        .await
        .unwrap();
        send(
            &mut one,
            Msg::Input(InputEvent::Key {
                scan: 0x2A,
                down: true,
            }),
        )
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut two = dial(&second, port).await;
        send(
            &mut two,
            Msg::Enter {
                edge: Edge::Bottom,
                y: 0.25,
                dwell: 0,
            },
        )
        .await
        .unwrap();
        let back = timeout(Duration::from_secs(2), async {
            loop {
                match read_msg(&mut one).await.unwrap() {
                    Msg::Return { y } => return Msg::Return { y },
                    Msg::Lock { .. } => {} // the app heartbeat (drivers ignore it)
                    m => panic!("unexpected {m:?}"),
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(back, Msg::Return { y: 0.5 });
        tokio::time::sleep(Duration::from_millis(100)).await;
        let got = rec.lock().unwrap().clone();
        // the first driver's held Shift is let go before the second one's cursor appears at our top edge
        let up = got
            .iter()
            .position(|e| {
                *e == Injected::Key {
                    scan: 0x2A,
                    down: false,
                }
            })
            .unwrap();
        assert_eq!(got[up + 1], Injected::MoveTo { x: 250.0, y: 8.0 });
    }

    #[tokio::test]
    async fn pairing_codes_match_answers_say_why_and_a_wrong_reveal_gets_no_prompt() {
        let port = 53386;
        let (them, me) = devices();
        let them_fp = them.me.clone();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let sh = shown.clone();
        // the first request is accepted; the user never answers the second
        let ask = move |_, _, code: String| {
            let mut sh = sh.lock().unwrap();
            sh.push(code);
            let answer = if sh.len() == 1 {
                PairAnswer::Accepted
            } else {
                PairAnswer::NoAnswer
            };
            async move { answer }
        };
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            ask,
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            |_, _| None::<Recorder>,
        ));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let to: SocketAddr = ([127, 0, 0, 1], port).into();
        let mut mine = None;
        assert_eq!(
            request_pair(&me, to, &them_fp, |c| mine = Some(c))
                .await
                .unwrap(),
            PairAnswer::Accepted
        );
        assert_eq!(
            *shown.lock().unwrap(),
            vec![mine.unwrap()],
            "both screens show the same code"
        );
        assert_eq!(
            request_pair(&me, to, &them_fp, |_| {}).await.unwrap(),
            PairAnswer::NoAnswer
        );
        assert_eq!(
            Msg::decode(&[9, 4, 0, 0, 0, 0, 0, 0, 0]),
            None,
            "unknown answer"
        );

        // revealing another nonce than the one committed to: dropped before any prompt
        let mut s = dial(&me, port).await;
        send_pairing(&mut s, Msg::PairRequest, &secure::commit(&secure::nonce()))
            .await
            .unwrap();
        read_pairing(&mut s, Msg::PairNonce).await.unwrap();
        send_pairing(&mut s, Msg::PairReveal, &secure::nonce())
            .await
            .unwrap();
        assert!(
            timeout(Duration::from_secs(2), read_msg(&mut s))
                .await
                .unwrap()
                .is_err(),
            "no answer"
        );
        assert_eq!(shown.lock().unwrap().len(), 2, "no prompt");
    }

    /// Forwards UDP between a client and `to` until `cut`, then drops everything both ways.
    async fn black_hole(listen: u16, to: u16, cut: Arc<AtomicBool>) {
        let front = tokio::net::UdpSocket::bind(("127.0.0.1", listen))
            .await
            .unwrap();
        let back = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        back.connect(("127.0.0.1", to)).await.unwrap();
        let (mut a, mut b, mut client) = ([0u8; 65536], [0u8; 65536], None);
        loop {
            tokio::select! {
                Ok((n, from)) = front.recv_from(&mut a) => {
                    client = Some(from);
                    if !cut.load(Ordering::SeqCst) {
                        let _ = back.send(&a[..n]).await;
                    }
                }
                Ok(n) = back.recv(&mut b) => {
                    if let (Some(c), false) = (client, cut.load(Ordering::SeqCst)) {
                        let _ = front.send_to(&b[..n], c).await;
                    }
                }
                else => {}
            }
        }
    }

    #[test]
    fn history_gestures_round_trip_and_map_to_browser_navigation() {
        use crate::platform::Gesture::*;
        for g in [HistoryBack, HistoryForward] {
            let msg = Msg::Input(InputEvent::Gesture { gesture: g });
            assert_eq!(Msg::decode(&msg.encode()), Some(msg));
            assert_eq!(Gesture::from_u8(g as u8), Some(g));
        }
        // Windows: mouse XBUTTON1 / XBUTTON2 (buttons 4 / 5), which browsers use for back/forward.
        assert_eq!(
            gesture_keys(HistoryBack, false),
            vec![
                Injected::Button {
                    button: 4,
                    down: true
                },
                Injected::Button {
                    button: 4,
                    down: false
                },
            ]
        );
        assert_eq!(
            gesture_keys(HistoryForward, false),
            vec![
                Injected::Button {
                    button: 5,
                    down: true
                },
                Injected::Button {
                    button: 5,
                    down: false
                },
            ]
        );
        // macOS: ⌘[ / ⌘] (with ⌘ = extended Win scan 0xE05B).
        let cmd_down = Injected::Key {
            scan: 0xE05B,
            down: true,
        };
        let cmd_up = Injected::Key {
            scan: 0xE05B,
            down: false,
        };
        assert_eq!(
            gesture_keys(HistoryBack, true),
            vec![
                cmd_down.clone(),
                Injected::Key {
                    scan: 0x1A,
                    down: true
                },
                Injected::Key {
                    scan: 0x1A,
                    down: false
                },
                cmd_up.clone(),
            ]
        );
        assert_eq!(
            gesture_keys(HistoryForward, true),
            vec![
                cmd_down,
                Injected::Key {
                    scan: 0x1B,
                    down: true
                },
                Injected::Key {
                    scan: 0x1B,
                    down: false
                },
                cmd_up,
            ]
        );
        // existing desktop-switch mapping stays untouched (Win+Ctrl+Left/Right)
        assert_eq!(gesture_keys(SpaceLeft, false).len(), 6);
        assert_eq!(gesture_keys(SpaceRight, false).len(), 6);
    }

    #[tokio::test]
    async fn a_silently_dead_link_releases_held_keys_and_ends_both_sides() {
        let (port, proxy) = (53385, 53384);
        let rec = Arc::new(Mutex::new(Vec::new()));
        let (them, me) = devices();
        let them_fp = them.me.clone();
        let r = rec.clone();
        tokio::spawn(serve(
            them,
            port,
            |_| Ok(()),
            |_, _, _| async { PairAnswer::Declined },
            |_, _| false,
            |_, _, _| {},
            |_, _| false,
            move |_, _| Some(Recorder(r.clone())),
        ));
        let cut = Arc::new(AtomicBool::new(false));
        tokio::spawn(black_hole(proxy, port, cut.clone()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let engine = Arc::new(Captor::default());
        let portal = Portal {
            edge: Edge::Right,
            monitor: AREA,
            start: 0.0,
            end: 1.0,
            reach: 100.0,
        };
        let e = engine.clone();
        let driver = tokio::spawn(async move {
            send_session(
                &me,
                e,
                ([127, 0, 0, 1], proxy).into(),
                &them_fp,
                portal,
                0.5,
                Tune::new(1.0, 1.0, false),
                None,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
        let down = Injected::Key {
            scan: 0x1E,
            down: true,
        };
        engine
            .out
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .send(Captured::Input(InputEvent::Key {
                scan: 0x1E,
                down: true,
            }))
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(rec.lock().unwrap().contains(&down));

        cut.store(true, Ordering::SeqCst); // Wi-Fi gone, peer asleep: nothing more arrives either way
        let e = timeout(Duration::from_secs(5), driver)
            .await
            .expect("driver gave up in time")
            .unwrap()
            .unwrap_err();
        assert_eq!(
            e.kind(),
            io::ErrorKind::TimedOut,
            "the driver is told the other side stopped answering: {e}"
        );
        assert!(
            engine.warped.lock().unwrap().is_some(),
            "local input given back"
        );
        let up = Injected::Key {
            scan: 0x1E,
            down: false,
        };
        for _ in 0..20 {
            if rec.lock().unwrap().contains(&up) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the held key was never released on the driven side");
    }
}

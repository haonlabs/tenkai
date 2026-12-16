// Modified for Tenkai (2026).
//! Per-install state that must survive restarts: paired devices, their portals, preferences.
//! The device's identity is its TLS certificate (`network::secure::Identity`), stored next to this file.

use crate::platform::Portal;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::IpAddr,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairedDevice {
    /// certificate fingerprint
    pub fingerprint: String,
    pub alias: String,
}

/// How this computer's mouse and keyboard behave on the devices it drives.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct CursorPrefs {
    /// pointer speed on the other device, × this computer's own
    pub speed: f32,
    /// scroll speed on the other device, × this computer's own (clamped 0.25–4 in `Tune`)
    pub scroll_speed: f32,
    /// send whole wheel notches as small steps, so the other side scrolls smoothly instead of jumping
    pub smooth_scroll: bool,
    /// how long the cursor must rest against the portal before it crosses (0 = at once)
    pub edge_delay_ms: u32,
    /// Ctrl here acts as ⌘ on a Mac (and ⌘ as Ctrl on a PC), so shortcuts keep working
    pub swap_ctrl_cmd: bool,
}

impl Default for CursorPrefs {
    fn default() -> Self {
        // a short dwell: the end of a flick, or a cursor thrown at an edge to click something, doesn't cross
        Self {
            speed: 1.0,
            scroll_speed: 1.0,
            smooth_scroll: true,
            edge_delay_ms: 150,
            swap_ctrl_cmd: true,
        }
    }
}

/// The portal glow and the UI accent (was `localStorage` "tenkai.look" in the WebView UI).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Look {
    /// `#rrggbb`; the six readable swatches live in the app's theme
    pub color: LookColor,
    pub motion: Motion,
    /// 0.1–1, how strongly the glow shows over other apps
    pub opacity: f32,
    /// line thickness, ×0.5–2
    pub width: f32,
    /// invisible until the cursor nears the portal (or crosses, drops, transfers)
    pub auto_hide: bool,
}

impl Default for Look {
    fn default() -> Self {
        // the readable amber, which was the WebView UI's default accent; the edge stays dark until
        // the cursor comes near, so a glow is only drawn when it can be used
        Self {
            color: LookColor::Amber,
            motion: Motion::Ripple,
            opacity: 1.0,
            width: 1.0,
            auto_hide: true,
        }
    }
}

/// The accent choices; stored by name so a theme change cannot break old settings.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum LookColor {
    Cyan,
    Mint,
    Lime,
    Amber,
    Pink,
    Violet,
}

impl LookColor {
    pub const ALL: [LookColor; 6] = [
        LookColor::Cyan,
        LookColor::Mint,
        LookColor::Lime,
        LookColor::Amber,
        LookColor::Pink,
        LookColor::Violet,
    ];

    /// `#rrggbb`, all ≥ 7:1 on the raised surface so the accent stays readable as text.
    pub fn hex(self) -> &'static str {
        match self {
            Self::Cyan => "#4cc9ff",
            Self::Mint => "#5ef0b0",
            Self::Lime => "#c3f24a",
            Self::Amber => "#ffb23e",
            Self::Pink => "#ff6fae",
            Self::Violet => "#a98bff",
        }
    }
}

/// How the portal glow moves: a liquid bulge with waves, a swelling glow, or a steady line.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Ripple,
    Pulse,
    Calm,
}

/// Default shared sound volume for a paired device (0–100%).
pub const DEFAULT_VOLUME: u8 = 100;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Pairings made before devices had certificates have UUID fingerprints that never match: re-pair.
    pub paired: Vec<PairedDevice>,
    /// The device map: which stretch of which monitor edge leads to which paired device.
    pub portals: HashMap<String, Portal>,
    /// Addresses added by hand, for networks that drop discovery multicast.
    pub hosts: Vec<IpAddr>,
    pub cursor: CursorPrefs,
    /// What paired devices may open on this one (all off until the user turns them on).
    pub sharing: Sharing,
    /// Where received files go; `None` = Downloads/Tenkai.
    pub received: Option<PathBuf>,
    /// Paired devices' hardware addresses as they announced them, to wake them up (Wake-on-LAN).
    pub macs: HashMap<String, String>,
    /// Per-device shared sound volume (0–100%, default 100), keyed by device fingerprint.
    pub volumes: HashMap<String, u8>,
    /// The user turned "Start with computer" off (desktop; on by default).
    pub manual_start: bool,
    /// The user paused Tenkai with the header switch or tray; kept across restarts. The automatic
    /// game pause is session-only and never touches this.
    pub paused: bool,
    /// Pause Tenkai while a full-screen game runs (part 2 watches for one); on by default.
    pub auto_pause_for_games: bool,
    /// Pause Tenkai while no paired device is reachable on the network; on by default.
    pub auto_pause_without_device: bool,
    /// Portal glow and accent (was the WebView UI's `localStorage`).
    pub look: Look,
    /// the UI click tick; on by default (was the WebView UI's `localStorage`)
    pub sound: bool,
    /// The Tauri WebViews' leftover folders were removed (0.10.0 switch-over); runs once.
    pub webview_cleanup_done: bool,
    /// Version + build (`CFBundleVersion`) of the last launch that dealt with the macOS
    /// Accessibility grant. A new identity with access not working means the entry is stale.
    pub permission_version: Option<String>,
    #[serde(skip)]
    path: PathBuf,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            paired: Vec::new(),
            portals: HashMap::new(),
            hosts: Vec::new(),
            cursor: CursorPrefs::default(),
            sharing: Sharing::default(),
            received: None,
            macs: HashMap::new(),
            volumes: HashMap::new(),
            manual_start: false,
            paused: false,
            auto_pause_for_games: true,
            auto_pause_without_device: true,
            look: Look::default(),
            sound: true,
            webview_cleanup_done: false,
            permission_version: None,
            path: PathBuf::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Sharing {
    pub terminal: bool,
    /// the folder paired devices can open as a network drive
    pub folder: Option<PathBuf>,
    pub sound: bool,
    pub notifications: bool,
    pub mic: bool,
}

impl Settings {
    /// Missing or corrupt file → nothing paired.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let mut s: Settings = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        s.path = path;
        s.save();
        s
    }

    pub fn save(&self) {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))?;
            std::fs::write(&self.path, serde_json::to_vec_pretty(self)?)
        };
        if let Err(e) = write() {
            journal!("saving settings failed: {e}");
        }
    }

    pub fn is_paired(&self, fingerprint: &str) -> bool {
        self.paired.iter().any(|p| p.fingerprint == fingerprint)
    }

    /// This launch should clear Tenkai's old macOS Accessibility entry: the binary changed since
    /// the last launch and access is not working (after an update the entry belongs to the
    /// previous ad-hoc signature, though the switch still shows on). Never while access works, and
    /// only once per version: the caller records `permission_version` after resetting.
    pub fn stale_permission_after_update(&self, version: &str, trusted: bool) -> bool {
        !trusted && self.permission_version.as_deref() != Some(version)
    }

    pub fn pair(&mut self, device: PairedDevice) {
        self.paired.retain(|p| p.fingerprint != device.fingerprint);
        self.paired.push(device);
        self.save();
    }

    /// After an explicit pairing, forget a record for the same computer under an older identity.
    ///
    /// Discovery's MAC is self-reported and unauthenticated, so the match is deliberately narrow: only
    /// an accepted pairing reaches this, the old record must carry the same name, and `mac_live_elsewhere`
    /// (another peer heard on that address right now) blocks it. Anything else keeps both records; the
    /// user can forget the old one. A link that quietly changes identity is refused elsewhere. Returns
    /// the forgotten fingerprint.
    pub fn replace_old_identity(
        &mut self,
        fingerprint: &str,
        alias: &str,
        mac: Option<&str>,
        mac_live_elsewhere: bool,
    ) -> Option<String> {
        if mac_live_elsewhere {
            return None;
        }
        let mac = mac?;
        let old = self
            .paired
            .iter()
            .find(|d| {
                d.fingerprint != fingerprint
                    && d.alias == alias
                    && self.macs.get(&d.fingerprint).is_some_and(|m| m == mac)
            })
            .map(|d| d.fingerprint.clone())?;
        self.unpair(&old);
        Some(old)
    }

    /// Shared sound volume for `fingerprint` (0–100%, defaults to 100).
    pub fn device_volume(&self, fingerprint: &str) -> u8 {
        self.volumes
            .get(fingerprint)
            .copied()
            .unwrap_or(DEFAULT_VOLUME)
            .min(100)
    }

    /// Sets and persists the shared sound volume (0–100%) for `fingerprint`.
    pub fn set_device_volume(&mut self, fingerprint: &str, volume: u8) {
        let volume = volume.min(100);
        if volume == DEFAULT_VOLUME {
            self.volumes.remove(fingerprint);
        } else {
            self.volumes.insert(fingerprint.to_string(), volume);
        }
        self.save();
    }

    /// Forgets the device and its portal.
    pub fn unpair(&mut self, fingerprint: &str) {
        self.paired.retain(|p| p.fingerprint != fingerprint);
        self.portals.remove(fingerprint);
        self.macs.remove(fingerprint);
        self.volumes.remove(fingerprint);
        self.save();
    }
}

/// The app identifier Tenkai used before 0.9.10. Its data folder is copied once into the new id's folder.
const LEGACY_APP_ID: &str = "dev.tenkai.app";

/// Tenkai's bundle id, also the name of the WebView folders the Tauri builds left behind.
const APP_ID: &str = "id.haonlabs.tenkai";

/// Where the Tauri WebViews kept their cache and local storage, by OS:
/// `~/Library/WebKit/id.haonlabs.tenkai`, `~/Library/Caches/id.haonlabs.tenkai`,
/// `%LOCALAPPDATA%\id.haonlabs.tenkai\EBWebView`. None of it holds the device identity.
pub fn webview_leftovers(new_dir: &Path) -> Vec<PathBuf> {
    let Some(base) = new_dir.parent() else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(library) = base.parent() {
        dirs.push(library.join("WebKit").join(APP_ID));
        dirs.push(library.join("Caches").join(APP_ID));
    }
    #[cfg(target_os = "windows")]
    if base
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Roaming"))
    {
        if let Some(local) = base.parent() {
            dirs.push(local.join("Local").join(APP_ID).join("EBWebView"));
        }
    }
    dirs
}

/// One-time removal of the old WebView folders. Best effort; the settings/data folder is never
/// touched (a path that overlaps it is skipped). The caller records `Settings::webview_cleanup_done`.
pub fn cleanup_webview_leftovers(new_dir: &Path) -> Vec<String> {
    let mut log = Vec::new();
    for dir in webview_leftovers(new_dir) {
        // Never delete the data folder itself or anything above it, whatever the OS returns.
        if dir.starts_with(new_dir) || new_dir.starts_with(&dir) || same_path(&dir, new_dir) {
            continue;
        }
        if dir.exists() {
            remove_dir(&dir, &mut log);
        }
    }
    log
}

/// Where the old bundle id kept its data: a sibling of the new `app_data_dir`.
pub fn legacy_data_dir(new_dir: &Path) -> PathBuf {
    new_dir
        .parent()
        .map(|p| p.join(LEGACY_APP_ID))
        .unwrap_or_else(|| PathBuf::from(LEGACY_APP_ID))
}

/// Disposable old folders: caches and WebView2 data. Nothing here holds the device identity, so
/// they may be deleted even after a failed migration let the new folder create a fresh identity.
fn legacy_cache_dirs(new_dir: &Path) -> Vec<PathBuf> {
    let Some(base) = new_dir.parent() else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(library) = base.parent() {
        dirs.push(library.join("Caches").join(LEGACY_APP_ID));
        dirs.push(library.join("WebKit").join(LEGACY_APP_ID));
    }
    #[cfg(target_os = "windows")]
    if base
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Roaming"))
    {
        if let Some(local) = base.parent() {
            // includes the EBWebView (WebView2) data under it
            dirs.push(local.join("Local").join(LEGACY_APP_ID));
        }
    }
    dirs
}

/// One-time, atomic copy of the old identifier's data folder when the new one does not exist yet.
/// The folder is copied into `<new>.migrating` (a stale one is dropped) and
/// then renamed into place, so an interrupted copy never leaves a half-filled new folder. The old
/// folders are deleted on a later launch, never in the run that just migrated: if the copy was
/// only half-read, this run's fresh identity must not make the old (only) identity disposable.
/// Best effort and never panics; the returned lines go to the app journal once it is open.
pub fn migrate_data_dir(new_dir: &Path) -> Vec<String> {
    let mut log = Vec::new();
    let old = legacy_data_dir(new_dir);
    if new_dir.exists() {
        // 0.9.10+ install, or a later launch after a migration: settle the old folders now.
        cleanup_legacy(new_dir, &mut log);
        return log;
    }
    if !old.is_dir() {
        return log;
    }

    let staging = staging_dir(new_dir);
    if staging.exists() {
        if let Err(e) = std::fs::remove_dir_all(&staging) {
            log.push(format!(
                "migrating {}: stale {} could not be removed: {e}",
                old.display(),
                staging.display()
            ));
            return log;
        }
    }
    if let Err(e) = copy_dir(&old, &staging) {
        log.push(format!(
            "migrating {}: could not copy to {}: {e}",
            old.display(),
            staging.display()
        ));
        let _ = std::fs::remove_dir_all(&staging);
        return log;
    }
    if let Err(e) = std::fs::rename(&staging, new_dir) {
        log.push(format!(
            "migrating {}: could not rename {} to {}: {e}",
            old.display(),
            staging.display(),
            new_dir.display()
        ));
        let _ = std::fs::remove_dir_all(&staging);
        return log;
    }
    log.push(format!(
        "copied old data from {} to {}",
        old.display(),
        new_dir.display()
    ));
    log
}

/// `<new>.migrating`, on the same filesystem as `new` so the final rename is atomic.
fn staging_dir(new_dir: &Path) -> PathBuf {
    let mut name = new_dir
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".migrating");
    new_dir.with_file_name(name)
}

/// Deletes what the old identifier left behind, but only on a launch where the new folder already
/// exists (never the run that just copied). The primary folder holds the pairing identity: delete it
/// only when it has no identity, or its `identity.key` bytes equal the new folder's. Cache folders
/// carry no identity and may always go.
fn cleanup_legacy(new_dir: &Path, log: &mut Vec<String>) {
    let old = legacy_data_dir(new_dir);
    let new_identity = new_dir.join("identity.key");
    if old.exists() {
        if same_path(&old, new_dir) {
            log.push(format!(
                "kept old data {}: it is the new data folder",
                old.display()
            ));
        } else if identity_is_disposable(&old, &new_identity) {
            remove_dir(&old, log);
        } else {
            log.push(format!(
                "kept old data {}: its identity.key differs from {}",
                old.display(),
                new_identity.display()
            ));
        }
    }
    for dir in legacy_cache_dirs(new_dir) {
        if dir.exists() && !same_path(&dir, new_dir) {
            remove_dir(&dir, log);
        }
    }
}

/// True when the old primary folder has no identity, or the same identity bytes as the new folder.
fn identity_is_disposable(old_dir: &Path, new_identity: &Path) -> bool {
    let old_identity = old_dir.join("identity.key");
    if !old_identity.is_file() {
        return true;
    }
    match (std::fs::read(&old_identity), std::fs::read(new_identity)) {
        (Ok(old), Ok(new)) => old == new,
        _ => false, // unreadable or missing new identity: the old folder may be the only copy
    }
}

/// A path that resolves to the new folder (e.g. via a symlink) is never deleted.
fn same_path(path: &Path, new_dir: &Path) -> bool {
    match (path.canonicalize(), new_dir.canonicalize()) {
        (Ok(path), Ok(new)) => path == new,
        _ => false,
    }
}

fn remove_dir(dir: &Path, log: &mut Vec<String>) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => log.push(format!("removed old data folder {}", dir.display())),
        Err(e) => log.push(format!(
            "could not remove old data folder {}: {e}",
            dir.display()
        )),
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{Edge, Rect};

    #[test]
    fn pairings_and_portals_survive_reload_and_go_together() {
        let dir = std::env::temp_dir().join(format!("tenkai-settings-{}", uuid::Uuid::new_v4()));
        let mut s = Settings::load(&dir);
        s.pair(PairedDevice {
            fingerprint: "a".into(),
            alias: "Laptop".into(),
        });
        s.pair(PairedDevice {
            fingerprint: "a".into(),
            alias: "Laptop renamed".into(),
        });
        let portal = Portal {
            edge: Edge::Left,
            monitor: Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            },
            start: 0.1,
            end: 0.5,
            reach: 120.0,
        };
        s.portals.insert("a".into(), portal);
        s.save();

        let mut r = Settings::load(&dir);
        assert_eq!(
            r.paired,
            vec![PairedDevice {
                fingerprint: "a".into(),
                alias: "Laptop renamed".into()
            }]
        );
        assert_eq!(r.portals.get("a"), Some(&portal));
        r.unpair("a");
        assert!(
            Settings::load(&dir).portals.is_empty(),
            "unpairing removes the door too"
        );

        std::fs::write(dir.join("settings.json"), b"{broken").unwrap();
        assert!(Settings::load(&dir).paired.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_accessibility_entry_is_reset_once_after_an_update() {
        let mut s = Settings::default();
        // first run of this build with access missing: the entry may belong to the previous one
        assert!(s.stale_permission_after_update("0.10.3 (42)", false));
        // the caller records the version after trying; relaunching the same build must not reset again
        s.permission_version = Some("0.10.3 (42)".into());
        assert!(!s.stale_permission_after_update("0.10.3 (42)", false));
        // a new build while access still fails: one more reset
        assert!(s.stale_permission_after_update("0.10.4 (43)", false));
        // never touch a working grant, even when the binary changed
        assert!(!s.stale_permission_after_update("0.10.4 (43)", true));
    }

    #[test]
    fn a_new_identity_replaces_the_old_record_only_when_the_machine_matches() {
        let dir = std::env::temp_dir().join(format!("tenkai-settings-{}", uuid::Uuid::new_v4()));
        let mut s = Settings::load(&dir);
        let old_mac = "aa:bb:cc:dd:ee:ff";
        let other_mac = "11:22:33:44:55:66";
        s.pair(PairedDevice {
            fingerprint: "old".into(),
            alias: "MacBook".into(),
        });
        s.macs.insert("old".into(), old_mac.into());
        s.pair(PairedDevice {
            fingerprint: "other".into(),
            alias: "Other".into(),
        });
        s.macs.insert("other".into(), other_mac.into());

        // the same machine after a wipe: same certificate-replacing name and hardware address
        assert_eq!(
            s.replace_old_identity("new", "MacBook", Some(old_mac), false),
            Some("old".into())
        );
        assert!(!s.is_paired("old"));
        assert!(s.is_paired("other"), "a different computer stays paired");
        assert_eq!(s.macs.get("old"), None, "its wake address goes too");

        // the guards: same MAC under another name, a live peer on that MAC, no/other MAC, and re-pair
        s.pair(PairedDevice {
            fingerprint: "old".into(),
            alias: "MacBook".into(),
        });
        s.macs.insert("old".into(), old_mac.into());
        assert_eq!(
            s.replace_old_identity("new", "Renamed MacBook", Some(old_mac), false),
            None,
            "a renamed device is not assumed to be the same one"
        );
        assert_eq!(
            s.replace_old_identity("new", "MacBook", Some(old_mac), true),
            None,
            "the address is still live on another peer"
        );
        assert_eq!(
            s.replace_old_identity("new", "MacBook", Some(other_mac), false),
            None,
            "a different computer's address never drops a record"
        );
        assert_eq!(s.replace_old_identity("new", "MacBook", None, false), None);
        assert_eq!(
            s.replace_old_identity("other", "Other", Some(other_mac), false),
            None,
            "re-pairing a device never drops its own record"
        );
        assert!(s.is_paired("old") && s.is_paired("other"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pause_defaults_and_persists() {
        let dir = std::env::temp_dir().join(format!("tenkai-settings-{}", uuid::Uuid::new_v4()));
        let mut s = Settings::load(&dir);
        assert!(!s.paused, "a fresh install starts unpaused");
        assert!(
            s.auto_pause_for_games,
            "pausing during full-screen games is on until turned off"
        );
        assert!(
            s.auto_pause_without_device,
            "pausing without a paired device nearby is on until turned off"
        );

        s.paused = true;
        s.auto_pause_for_games = false;
        s.auto_pause_without_device = false;
        s.save();
        let r = Settings::load(&dir);
        assert!(r.paused, "a manual pause survives a restart");
        assert!(!r.auto_pause_for_games);
        assert!(!r.auto_pause_without_device);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn look_and_sound_default_then_persist() {
        let dir = std::env::temp_dir().join(format!("tenkai-settings-{}", uuid::Uuid::new_v4()));
        let mut s = Settings::load(&dir);
        assert_eq!(s.look, Look::default());
        assert_eq!(s.look.color.hex(), "#ffb23e");
        assert_eq!(s.look.motion, Motion::Ripple);
        assert_eq!((s.look.opacity, s.look.width), (1.0, 1.0));
        assert!(
            s.look.auto_hide,
            "the edge glow stays dark until the cursor nears it"
        );
        assert!(s.sound, "the click tick is on until turned off");

        s.look = Look {
            color: LookColor::Mint,
            motion: Motion::Calm,
            opacity: 0.6,
            width: 1.5,
            // an explicit "Always" must survive a reload, not fall back to the new default
            auto_hide: false,
        };
        s.sound = false;
        s.save();
        let r = Settings::load(&dir);
        assert_eq!(r.look, s.look);
        assert!(!r.sound);

        // a settings file from before these keys gets the defaults, not a parse failure
        std::fs::write(dir.join("settings.json"), br#"{"hosts":[]}"#).unwrap();
        let old = Settings::load(&dir);
        assert_eq!(old.look, Look::default());
        assert!(old.sound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_prefs_without_scroll_speed_still_load() {
        // settings written before P3: no scrollSpeed key
        let prefs: CursorPrefs =
            serde_json::from_str(r#"{"speed":2.0,"edgeDelayMs":0,"swapCtrlCmd":false}"#).unwrap();
        assert_eq!(prefs.speed, 2.0);
        assert_eq!(
            prefs.scroll_speed, 1.0,
            "old settings get the default scroll speed"
        );
        assert!(prefs.smooth_scroll, "old settings get smooth scrolling on");
        assert_eq!(prefs.edge_delay_ms, 0);
        assert!(!prefs.swap_ctrl_cmd);
        let off: CursorPrefs = serde_json::from_str(r#"{"smoothScroll":false}"#).unwrap();
        assert!(!off.smooth_scroll, "turning it off is remembered");
    }

    #[test]
    fn the_old_data_folder_is_a_sibling_of_the_new_one() {
        assert_eq!(
            legacy_data_dir(Path::new("/home/me/.local/share/id.haonlabs.tenkai")),
            PathBuf::from("/home/me/.local/share/dev.tenkai.app")
        );
        assert_eq!(
            legacy_data_dir(Path::new("id.haonlabs.tenkai")),
            PathBuf::from("dev.tenkai.app")
        );
    }

    #[test]
    fn webview_leftovers_are_removed_once_and_the_data_folder_is_kept() {
        let (root, new) = sandbox();
        std::fs::create_dir_all(new.join("logs")).unwrap();
        std::fs::write(new.join("settings.json"), b"{}").unwrap();
        std::fs::write(new.join("identity.key"), b"key").unwrap();

        // Ask the cleanup where the folders are, so this covers whatever the OS layout is.
        let leftovers = webview_leftovers(&new);
        assert!(
            !leftovers.is_empty(),
            "both shipped OSes have WebView folders to clear"
        );
        for dir in &leftovers {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("Local Storage"), b"junk").unwrap();
        }

        let log = cleanup_webview_leftovers(&new);
        for dir in &leftovers {
            assert!(!dir.exists(), "{} should be gone: {log:?}", dir.display());
        }
        assert!(
            new.join("settings.json").is_file(),
            "the data folder itself is never touched"
        );
        assert!(
            new.join("identity.key").is_file(),
            "the identity is never touched"
        );
        assert!(new.join("logs").is_dir());

        // A second call finds nothing left: the settings flag also stops the cleanup running twice.
        assert!(cleanup_webview_leftovers(&new).is_empty());

        std::fs::remove_dir_all(&root).ok();
    }

    /// A new app-data folder inside a throwaway profile, never the real one.
    fn sandbox() -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("tenkai-migrate-{}", uuid::Uuid::new_v4()));
        #[cfg(target_os = "macos")]
        let new = root
            .join("Library/Application Support")
            .join("id.haonlabs.tenkai");
        // Windows keeps the data folder under %APPDATA%\Roaming, with the WebView2 leftovers in
        // a sibling Local folder; the sandbox has to mirror that or the cleanup finds nothing.
        #[cfg(not(target_os = "macos"))]
        let new = root.join("Roaming").join("id.haonlabs.tenkai");
        (root, new)
    }

    #[test]
    fn migration_copies_settings_and_identity_once_then_removes_the_old_folder() {
        let (root, new) = sandbox();
        let old = legacy_data_dir(&new);
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::write(old.join("settings.json"), b"old").unwrap();
        std::fs::write(old.join("logs/tenkai.log"), b"log").unwrap();
        std::fs::write(old.join("identity.key"), b"key").unwrap();
        #[cfg(target_os = "macos")]
        {
            let library = new.parent().unwrap().parent().unwrap();
            std::fs::create_dir_all(library.join("Caches").join(LEGACY_APP_ID)).unwrap();
            std::fs::create_dir_all(library.join("WebKit").join(LEGACY_APP_ID)).unwrap();
        }

        let log = migrate_data_dir(&new);
        assert_eq!(std::fs::read(new.join("settings.json")).unwrap(), b"old");
        assert_eq!(std::fs::read(new.join("identity.key")).unwrap(), b"key");
        assert!(
            new.join("logs/tenkai.log").exists(),
            "subfolders come along"
        );
        assert!(
            old.exists(),
            "the run that migrated never deletes the old folder: {log:?}"
        );

        // A second start never overwrites what the new install has written, and now the old
        // folders (same identity bytes) can go.
        std::fs::write(new.join("settings.json"), b"new").unwrap();
        let log = migrate_data_dir(&new);
        assert_eq!(std::fs::read(new.join("settings.json")).unwrap(), b"new");
        assert!(
            !old.exists(),
            "the old folder goes on a later launch: {log:?}"
        );
        #[cfg(target_os = "macos")]
        {
            let library = new.parent().unwrap().parent().unwrap();
            assert!(
                !library.join("Caches").join(LEGACY_APP_ID).exists(),
                "old caches go"
            );
            assert!(
                !library.join("WebKit").join(LEGACY_APP_ID).exists(),
                "old WebKit data goes"
            );
        }

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn old_data_is_kept_when_the_new_folder_lacks_the_identity() {
        let (root, new) = sandbox();
        let old = legacy_data_dir(&new);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("identity.key"), b"key").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("settings.json"), b"new").unwrap(); // no identity.key

        let log = migrate_data_dir(&new);
        assert!(
            old.join("identity.key").exists(),
            "never delete the only identity: {log:?}"
        );
        assert_eq!(std::fs::read(new.join("settings.json")).unwrap(), b"new");

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_different_identity_keeps_the_old_folder_but_not_its_caches() {
        let (root, new) = sandbox();
        let old = legacy_data_dir(&new);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("identity.key"), b"only-copy").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("identity.key"), b"fresh-identity").unwrap();
        #[cfg(target_os = "macos")]
        {
            let library = new.parent().unwrap().parent().unwrap();
            std::fs::create_dir_all(library.join("Caches").join(LEGACY_APP_ID)).unwrap();
            std::fs::create_dir_all(library.join("WebKit").join(LEGACY_APP_ID)).unwrap();
        }

        let log = migrate_data_dir(&new);
        assert_eq!(
            std::fs::read(old.join("identity.key")).unwrap(),
            b"only-copy",
            "the old identity is the only copy: {log:?}"
        );
        assert!(
            log.iter().any(|l| l.contains("identity.key differs")),
            "the reason is logged: {log:?}"
        );
        #[cfg(target_os = "macos")]
        {
            let library = new.parent().unwrap().parent().unwrap();
            assert!(
                !library.join("Caches").join(LEGACY_APP_ID).exists(),
                "caches hold no identity"
            );
            assert!(
                !library.join("WebKit").join(LEGACY_APP_ID).exists(),
                "WebKit data holds no identity"
            );
        }

        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn an_old_path_that_resolves_to_the_new_folder_is_never_deleted() {
        let (root, new) = sandbox();
        let old = legacy_data_dir(&new);
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("identity.key"), b"key").unwrap();
        std::os::unix::fs::symlink(&new, &old).unwrap();

        let log = migrate_data_dir(&new);
        assert!(
            old.exists() && new.exists(),
            "a path resolving to the new folder is skipped: {log:?}"
        );
        assert!(
            log.iter().any(|l| l.contains("it is the new data folder")),
            "the skip is logged: {log:?}"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_copy_leaves_no_new_folder() {
        let (root, new) = sandbox();
        let old = legacy_data_dir(&new);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("settings.json"), b"old").unwrap();
        // A dangling symlink makes copy_dir fail after settings.json was already copied.
        std::os::unix::fs::symlink(root.join("missing"), old.join("dangling")).unwrap();

        let log = migrate_data_dir(&new);
        assert!(!new.exists(), "a partial copy is never renamed into place");
        assert!(
            !staging_dir(&new).exists(),
            "the staging folder is cleaned up: {log:?}"
        );
        assert!(old.join("settings.json").exists(), "the old data stays");
        assert!(
            log.iter().any(|l| l.contains("could not copy")),
            "the failure is logged: {log:?}"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn device_volumes_default_persist_clamp_and_clear_on_unpair() {
        let dir = std::env::temp_dir().join(format!("tenkai-settings-{}", uuid::Uuid::new_v4()));
        let mut s = Settings::load(&dir);
        s.pair(PairedDevice {
            fingerprint: "dev-a".into(),
            alias: "MacBook".into(),
        });
        assert_eq!(s.device_volume("dev-a"), DEFAULT_VOLUME);

        s.set_device_volume("dev-a", 40);
        assert_eq!(Settings::load(&dir).device_volume("dev-a"), 40);

        s.set_device_volume("dev-a", 0);
        assert_eq!(Settings::load(&dir).device_volume("dev-a"), 0);

        // Values above 100 clamp to 100 and clear the non-default override.
        s.set_device_volume("dev-a", 150);
        let reloaded = Settings::load(&dir);
        assert_eq!(reloaded.device_volume("dev-a"), 100);
        assert!(reloaded.volumes.is_empty());

        // Hand-edited out-of-range value in JSON still clamps on read.
        std::fs::write(dir.join("settings.json"), br#"{"volumes":{"dev-a":220}}"#).unwrap();
        assert_eq!(Settings::load(&dir).device_volume("dev-a"), 100);

        // Existing settings files without a `volumes` key load cleanly with default 100%.
        std::fs::write(
            dir.join("settings.json"),
            br#"{"paired":[{"fingerprint":"dev-a","alias":"MacBook"}]}"#,
        )
        .unwrap();
        let mut old = Settings::load(&dir);
        assert_eq!(old.device_volume("dev-a"), 100);

        old.set_device_volume("dev-a", 65);
        old.unpair("dev-a");
        assert!(Settings::load(&dir).volumes.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

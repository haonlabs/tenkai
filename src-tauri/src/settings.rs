// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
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
        Self { speed: 1.0, scroll_speed: 1.0, smooth_scroll: true, edge_delay_ms: 150, swap_ctrl_cmd: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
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
    /// The user turned "Start with computer" off (desktop; on by default).
    pub manual_start: bool,
    #[serde(skip)]
    path: PathBuf,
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
        let mut s: Settings = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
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

    pub fn pair(&mut self, device: PairedDevice) {
        self.paired.retain(|p| p.fingerprint != device.fingerprint);
        self.paired.push(device);
        self.save();
    }

    /// Forgets the device and its portal.
    pub fn unpair(&mut self, fingerprint: &str) {
        self.paired.retain(|p| p.fingerprint != fingerprint);
        self.portals.remove(fingerprint);
        self.save();
    }
}

/// The app identifier Tenkai used before 0.9.10. Its data folder is copied once into the new id's folder.
const LEGACY_APP_ID: &str = "dev.tenkai.app";

/// Where the old bundle id kept its data: a sibling of the new `app_data_dir`.
pub fn legacy_data_dir(new_dir: &Path) -> PathBuf {
    new_dir.parent().map(|p| p.join(LEGACY_APP_ID)).unwrap_or_else(|| PathBuf::from(LEGACY_APP_ID))
}

/// One-time copy of the old identifier's data folder when the new one does not exist yet (desktop and
/// headless). Best effort: a failure only means a fresh setup. The old folder is kept for a rollback.
pub fn migrate_data_dir(new_dir: &Path) {
    let old = legacy_data_dir(new_dir);
    if new_dir.exists() || !old.is_dir() {
        return;
    }
    if let Err(e) = copy_dir(&old, new_dir) {
        eprintln!("tenkai: could not copy {} to {}: {e}", old.display(), new_dir.display());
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
        s.pair(PairedDevice { fingerprint: "a".into(), alias: "Laptop".into() });
        s.pair(PairedDevice { fingerprint: "a".into(), alias: "Laptop renamed".into() });
        let portal = Portal { edge: Edge::Left, monitor: Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 }, start: 0.1, end: 0.5, reach: 120.0 };
        s.portals.insert("a".into(), portal);
        s.save();

        let mut r = Settings::load(&dir);
        assert_eq!(r.paired, vec![PairedDevice { fingerprint: "a".into(), alias: "Laptop renamed".into() }]);
        assert_eq!(r.portals.get("a"), Some(&portal));
        r.unpair("a");
        assert!(Settings::load(&dir).portals.is_empty(), "unpairing removes the door too");

        std::fs::write(dir.join("settings.json"), b"{broken").unwrap();
        assert!(Settings::load(&dir).paired.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_prefs_without_scroll_speed_still_load() {
        // settings written before P3: no scrollSpeed key
        let prefs: CursorPrefs = serde_json::from_str(r#"{"speed":2.0,"edgeDelayMs":0,"swapCtrlCmd":false}"#).unwrap();
        assert_eq!(prefs.speed, 2.0);
        assert_eq!(prefs.scroll_speed, 1.0, "old settings get the default scroll speed");
        assert!(prefs.smooth_scroll, "old settings get smooth scrolling on");
        assert_eq!(prefs.edge_delay_ms, 0);
        assert!(!prefs.swap_ctrl_cmd);
        let off: CursorPrefs = serde_json::from_str(r#"{"smoothScroll":false}"#).unwrap();
        assert!(!off.smooth_scroll, "turning it off is remembered");
    }

    #[test]
    fn the_old_data_folder_is_a_sibling_of_the_new_one() {
        assert_eq!(legacy_data_dir(Path::new("/home/me/.local/share/id.haonlabs.tenkai")), PathBuf::from("/home/me/.local/share/dev.tenkai.app"));
        assert_eq!(legacy_data_dir(Path::new("id.haonlabs.tenkai")), PathBuf::from("dev.tenkai.app"));
    }

    #[test]
    fn migration_copies_settings_and_identity_once_and_keeps_the_old_folder() {
        let root = std::env::temp_dir().join(format!("tenkai-migrate-{}", uuid::Uuid::new_v4()));
        let new = root.join("id.haonlabs.tenkai");
        let old = root.join("dev.tenkai.app");
        std::fs::create_dir_all(old.join("logs")).unwrap();
        std::fs::write(old.join("settings.json"), b"old").unwrap();
        std::fs::write(old.join("logs/tenkai.log"), b"log").unwrap();
        std::fs::write(old.join("identity.key"), b"key").unwrap();

        migrate_data_dir(&new);
        assert_eq!(std::fs::read(new.join("settings.json")).unwrap(), b"old");
        assert_eq!(std::fs::read(new.join("identity.key")).unwrap(), b"key");
        assert!(new.join("logs/tenkai.log").exists(), "subfolders come along");
        assert!(old.join("settings.json").exists(), "the old folder is kept");

        // A second start never overwrites what the new install has written.
        std::fs::write(new.join("settings.json"), b"new").unwrap();
        std::fs::write(old.join("settings.json"), b"changed").unwrap();
        migrate_data_dir(&new);
        assert_eq!(std::fs::read(new.join("settings.json")).unwrap(), b"new");

        std::fs::remove_dir_all(&root).ok();
    }
}

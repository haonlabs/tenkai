//! Installing the virtual audio cable the microphone-sharing switch needs: BlackHole on macOS,
//! VB-CABLE on Windows.
//!
//! Nothing runs until the user asks for it from the dialog. The download comes from the vendor's
//! own HTTPS address and is checked against the SHA-256 pinned here (and, on macOS, against the
//! vendor's installer signature) before the system installer is opened. The installer itself needs
//! an administrator's password / UAC, so the OS shows its own prompt; Tenkai only waits for it and
//! then looks for the new audio device.

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use ring::digest::{Context, SHA256};
use tenkai_core::audio::CABLE;

/// The installer Tenkai downloads, from the vendor's own site.
struct Artifact {
    url: &'static str,
    sha256: &'static str,
}

#[cfg(target_os = "macos")]
const ARTIFACT: Artifact = Artifact {
    url: "https://existential.audio/downloads/BlackHole2ch-0.7.1.pkg",
    sha256: "57b540f27a3e29c37e310e01bee0fdfab76733087e47f997ef9dccf851400dcf",
};
#[cfg(target_os = "windows")]
const ARTIFACT: Artifact = Artifact {
    url: "https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip",
    sha256: "bc44e8974191a5a2427d6c979e2dab08dbb09925f3f435dfa2f0ba3e45b6eb90",
};

/// The vendor's signing name, checked on the downloaded package (macOS `pkgutil`).
#[cfg(target_os = "macos")]
const PUBLISHER: &str = "Existential Audio";

/// A cable installer is a few megabytes; refuse anything absurd before allocating or writing it.
const MAX_DOWNLOAD: u64 = 32 * 1024 * 1024;

/// Automatic install exists on the two desktops that have a supported vendor installer.
pub fn supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Where the install the dialog is watching is, for the progress UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CableStage {
    /// the cable is missing; the dialog offers to install it
    #[default]
    Offer,
    Downloading,
    Verifying,
    Installing,
    /// installed, but this computer needs a restart before call apps see the cable
    NeedsRestart,
    Failed,
}

/// The dialog's state: which step it is on and why it stopped, if it did.
#[derive(Clone, Debug, Default)]
pub struct CableSetup {
    pub stage: CableStage,
    pub done: u64,
    pub total: Option<u64>,
    pub error: Option<String>,
}

impl CableSetup {
    pub fn busy(stage: CableStage) -> Self {
        Self {
            stage,
            ..Self::default()
        }
    }

    pub fn needs_restart() -> Self {
        Self::busy(CableStage::NeedsRestart)
    }

    pub fn failed(error: String) -> Self {
        Self {
            stage: CableStage::Failed,
            error: Some(error),
            ..Self::default()
        }
    }

    /// The dialog to show when a microphone attempt found the cable missing. If the user was
    /// already told to restart after installing it, keep saying that instead of offering the
    /// install a second time.
    pub fn missing_after(previous: Option<&CableSetup>) -> Self {
        match previous {
            Some(p) if p.stage == CableStage::NeedsRestart => Self::needs_restart(),
            _ => Self::default(),
        }
    }

    /// Download progress, when the server gave a length.
    pub fn percent(&self) -> Option<f32> {
        self.total
            .filter(|total| *total > 0)
            .map(|total| (self.done as f32 / total as f32).clamp(0.0, 1.0))
    }

    pub fn is_busy(&self) -> bool {
        matches!(
            self.stage,
            CableStage::Downloading | CableStage::Verifying | CableStage::Installing
        )
    }
}

/// What the worker thread reports back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// the user canceled the download or declined the administrator prompt
    Canceled,
    Message(String),
}

/// `ready` is false when the installer ran but the cable is not visible yet (a restart is needed).
#[derive(Clone, Debug)]
pub struct Outcome {
    pub ready: bool,
}

/// The running install's cancel flag (there is only ever one dialog).
static CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn lock_cancel() -> std::sync::MutexGuard<'static, Option<Arc<AtomicBool>>> {
    CANCEL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ask the running install to stop downloading, if it is still downloading.
pub fn cancel() {
    if let Some(flag) = lock_cancel().as_ref() {
        flag.store(true, Ordering::Relaxed);
    }
}

/// Download, verify, and run the vendor's installer. Blocking: call it on a worker thread.
/// `progress` is called with the stage, bytes done and total (when known).
pub fn install(progress: &mut dyn FnMut(CableStage, u64, Option<u64>)) -> Result<Outcome, Failure> {
    let dir = work_dir()?;
    let flag = Arc::new(AtomicBool::new(false));
    *lock_cancel() = Some(flag.clone());
    let result = install_in(&dir, progress, &flag);
    *lock_cancel() = None;
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn work_dir() -> Result<PathBuf, Failure> {
    let dir = std::env::temp_dir().join(format!("tenkai-cable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| Failure::Message(format!("couldn't make a temporary folder: {e}")))?;
    Ok(dir)
}

fn download(
    path: &Path,
    progress: &mut dyn FnMut(CableStage, u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<String, Failure> {
    let mut response = ureq::get(ARTIFACT.url)
        .call()
        .map_err(|e| Failure::Message(format!("couldn't reach {}: {e}", ARTIFACT.url)))?;
    let total = response.body().content_length();
    if total.is_some_and(|total| total > MAX_DOWNLOAD) {
        return Err(Failure::Message(
            "the download is larger than Tenkai expects".into(),
        ));
    }
    let mut reader = response.body_mut().with_config().reader();
    let mut file = std::fs::File::create(path)
        .map_err(|e| Failure::Message(format!("couldn't save the download: {e}")))?;
    let mut hasher = Context::new(&SHA256);
    let mut chunk = [0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Canceled);
        }
        let read = reader
            .read(&mut chunk)
            .map_err(|e| Failure::Message(format!("the download stopped: {e}")))?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > MAX_DOWNLOAD {
            return Err(Failure::Message(
                "the download is larger than Tenkai expects".into(),
            ));
        }
        hasher.update(&chunk[..read]);
        file.write_all(&chunk[..read])
            .map_err(|e| Failure::Message(format!("couldn't save the download: {e}")))?;
        progress(CableStage::Downloading, done, total);
    }
    file.flush()
        .map_err(|e| Failure::Message(format!("couldn't save the download: {e}")))?;
    Ok(hex(hasher.finish().as_ref()))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

fn mismatch() -> Failure {
    Failure::Message(format!(
        "the downloaded installer didn't match the copy Tenkai expects for {}, so it was not opened. You can still download it from {}.",
        CABLE.name, CABLE.url
    ))
}

/// Look for the cable for a few seconds: the audio system can take a moment to notice a new
/// device.
fn wait_for_cable() -> bool {
    for _ in 0..15 {
        if tenkai_core::audio::cable_installed().unwrap_or(false) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    false
}

#[cfg(target_os = "macos")]
fn install_in(
    dir: &Path,
    progress: &mut dyn FnMut(CableStage, u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<Outcome, Failure> {
    use std::process::Command;

    let pkg = dir.join("BlackHole2ch.pkg");
    let digest = download(&pkg, progress, cancel)?;
    progress(CableStage::Verifying, 0, None);
    if !digest.eq_ignore_ascii_case(ARTIFACT.sha256) {
        return Err(mismatch());
    }
    let check = Command::new("/usr/sbin/pkgutil")
        .arg("--check-signature")
        .arg(&pkg)
        .output()
        .map_err(|e| Failure::Message(format!("couldn't check the installer's signature: {e}")))?;
    let signature = String::from_utf8_lossy(&check.stdout);
    if !check.status.success() || !signature.contains(PUBLISHER) {
        return Err(Failure::Message(format!(
            "the downloaded installer isn't signed by {PUBLISHER}, so it was not opened."
        )));
    }
    progress(CableStage::Installing, 0, None);
    // `installer -pkg` needs root; osascript shows the macOS administrator prompt for it and
    // returns the installer's exit status. The package itself does not restart coreaudiod, so do
    // that in the same elevated script: without it the new cable only appears after a restart.
    const SCRIPT: &str = "on run argv\n\
        do shell script \"set -e; /usr/sbin/installer -pkg \" & quoted form of (item 1 of argv) & \" -target /; /usr/bin/killall coreaudiod || true\" with administrator privileges\n\
        end run";
    let out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(SCRIPT)
        .arg(&pkg)
        .output()
        .map_err(|e| Failure::Message(format!("couldn't start the macOS installer: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.contains("User canceled") || stderr.contains("(-128)") {
            return Err(Failure::Canceled);
        }
        return Err(Failure::Message(if stderr.is_empty() {
            format!("the installer exited with {}", out.status)
        } else {
            format!("the installer failed: {stderr}")
        }));
    }
    Ok(Outcome {
        ready: wait_for_cable(),
    })
}

#[cfg(target_os = "windows")]
fn install_in(
    dir: &Path,
    progress: &mut dyn FnMut(CableStage, u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<Outcome, Failure> {
    let zip = dir.join("VBCABLE_Driver_Pack.zip");
    let digest = download(&zip, progress, cancel)?;
    progress(CableStage::Verifying, 0, None);
    if !digest.eq_ignore_ascii_case(ARTIFACT.sha256) {
        return Err(mismatch());
    }
    let unpacked = dir.join("setup");
    powershell(&format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        ps_quote(&zip),
        ps_quote(&unpacked)
    ))?;
    let exe = find_setup(&unpacked).ok_or_else(|| {
        Failure::Message("the downloaded archive didn't contain the 64-bit setup program.".into())
    })?;
    progress(CableStage::Installing, 0, None);
    // UAC prompt; the VB-CABLE setup window itself is interactive (it asks the user to press
    // Install Driver), so wait for it to close before looking for the device.
    powershell(&format!(
        "Start-Process -FilePath '{}' -Verb RunAs -Wait",
        ps_quote(&exe)
    ))?;
    Ok(Outcome {
        ready: wait_for_cable(),
    })
}

#[cfg(target_os = "windows")]
fn ps_quote(path: &Path) -> String {
    path.display().to_string().replace('\'', "''")
}

#[cfg(target_os = "windows")]
fn find_setup(dir: &Path) -> Option<PathBuf> {
    let wanted = "vbcable_setup_x64.exe";
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(wanted))
            {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn powershell(script: &str) -> Result<(), Failure> {
    use std::{os::windows::process::CommandExt, process::Command};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| Failure::Message(format!("couldn't start PowerShell: {e}")))?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if stderr.to_lowercase().contains("canceled")
        || stderr.to_lowercase().contains("cancelled")
        || stderr.contains("1223")
    {
        return Err(Failure::Canceled);
    }
    Err(Failure::Message(if stderr.is_empty() {
        format!("the installer exited with {}", out.status)
    } else {
        format!("the installer failed: {stderr}")
    }))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn install_in(
    _dir: &Path,
    _progress: &mut dyn FnMut(CableStage, u64, Option<u64>),
    _cancel: &AtomicBool,
) -> Result<Outcome, Failure> {
    Err(Failure::Message(
        "Automatic install is only available on macOS and Windows.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn the_installer_is_https_and_sha256_pinned() {
        assert!(ARTIFACT.url.starts_with("https://"));
        assert_eq!(ARTIFACT.sha256.len(), 64);
        assert!(
            ARTIFACT
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "lowercase hex"
        );
    }

    #[test]
    fn hex_formats_lowercase_pairs() {
        assert_eq!(hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
    }

    #[test]
    fn progress_clamps_and_waits_for_a_length() {
        let mut setup = CableSetup::busy(CableStage::Downloading);
        assert_eq!(setup.percent(), None);
        setup.done = 50;
        setup.total = Some(100);
        assert_eq!(setup.percent(), Some(0.5));
        setup.done = 150;
        assert_eq!(setup.percent(), Some(1.0));
        setup.total = Some(0);
        assert_eq!(setup.percent(), None);
    }

    #[test]
    fn a_restart_wait_is_not_replaced_by_the_offer_again() {
        let restart = CableSetup::needs_restart();
        assert_eq!(
            CableSetup::missing_after(Some(&restart)).stage,
            CableStage::NeedsRestart
        );
        assert_eq!(CableSetup::missing_after(None).stage, CableStage::Offer);
        assert_eq!(
            CableSetup::missing_after(Some(&CableSetup::failed("x".into()))).stage,
            CableStage::Offer
        );
        assert!(CableSetup::busy(CableStage::Installing).is_busy());
        assert!(!restart.is_busy());
    }
}

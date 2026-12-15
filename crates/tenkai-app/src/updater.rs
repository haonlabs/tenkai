//! In-app updates for the GPUI app.
//!
//! Tenkai keeps the feed it has used since 0.9.10: `latest.json` (Tauri's static
//! manifest shape) listing one signed artifact per updater target. The artifact
//! is signed with the same minisign key as the Tauri builds, so an installed
//! 0.9.x app can move to the GPUI release through the same file. Nothing here
//! trusts a download until its signature verifies against that key.

use std::collections::HashMap;
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use std::path::PathBuf;

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

/// The release feed.
pub const DEFAULT_ENDPOINT: &str =
    "https://github.com/haonlabs/tenkai/releases/latest/download/latest.json";

/// `TENKAI_UPDATE_URL` and `TENKAI_UPDATE_PUBKEY` exist only so a debug build
/// can run a local update test. A release build must never let its environment
/// choose the feed or the trust root: anything that can set the app's
/// environment could otherwise point it at a malicious update.
const ENV_OVERRIDES: bool = cfg!(debug_assertions);

/// The Tenkai updater public key from the 0.9.x Tauri build's `tauri.conf.json`
/// (base64 of a whole `minisign.pub`; unchanged, so installed 0.9.x apps
/// verify the 0.10.0 update).
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEM5MDFERUExNzQ3OEI1NzEKUldSeHRYaDBvZDRCeWR2Vms4a29JTnNpSUQrSTFyeHRpNEdNZnBlSDlKUHd1cjNBcWYyUlAyQ1cK";

/// Downloading an update keeps the whole artifact in memory (a `.app.tar.gz`
/// is tens of megabytes), so refuse anything absurd before allocating.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Available {
    pub version: String,
    pub notes: Option<String>,
    url: String,
    signature: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    platforms: HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

/// `darwin-aarch64` or `windows-x86_64`, the keys Tauri's feed already uses.
fn target_key() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("darwin-aarch64"),
        ("windows", "x86_64") => Some("windows-x86_64"),
        _ => None,
    }
}

fn endpoint() -> String {
    endpoint_with(|name| std::env::var(name).ok(), ENV_OVERRIDES)
}

fn endpoint_with(env: impl Fn(&str) -> Option<String>, enabled: bool) -> String {
    if enabled && let Some(url) = env("TENKAI_UPDATE_URL") {
        return url;
    }
    DEFAULT_ENDPOINT.to_string()
}

fn public_key() -> Result<PublicKey, String> {
    PublicKey::decode(&public_key_text(
        |name| std::env::var(name).ok(),
        ENV_OVERRIDES,
    )?)
    .map_err(|e| format!("unreadable update key: {e}"))
}

fn public_key_text(env: impl Fn(&str) -> Option<String>, enabled: bool) -> Result<String, String> {
    if enabled && let Some(text) = env("TENKAI_UPDATE_PUBKEY") {
        return Ok(text);
    }
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(PUBLIC_KEY)
        .map_err(|e| format!("bundled update key is not base64: {e}"))?;
    String::from_utf8(decoded).map_err(|e| format!("bundled update key is not text: {e}"))
}

/// Concurrent callers (About, the prompt and the automatic watcher) would otherwise hit GitHub
/// at the same moment, e.g. at launch. One result this fresh is handed to all of them; a manual
/// "Check again" after it still reaches the network.
const CHECK_TTL: Duration = Duration::from_secs(5);

type Check = Result<Option<Available>, String>;

static LAST_CHECK: Mutex<Option<(Instant, Check)>> = Mutex::new(None);

/// Fetch the feed and return the release when it is newer than this build.
pub fn check() -> Check {
    let mut last = LAST_CHECK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, result)) = last.as_ref()
        && at.elapsed() < CHECK_TTL
    {
        return result.clone();
    }
    let result = fetch();
    *last = Some((Instant::now(), result.clone()));
    result
}

fn fetch() -> Result<Option<Available>, String> {
    let Some(target) = target_key() else {
        return Err(format!(
            "updates are not published for {}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    };

    let url = endpoint();
    let mut response = ureq::get(&url)
        .call()
        .map_err(|e| format!("could not fetch {url}: {e}"))?;
    let body = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("could not read the update feed: {e}"))?;
    let manifest: Manifest =
        serde_json::from_str(&body).map_err(|e| format!("malformed update feed: {e}"))?;

    let current = semver::Version::parse(env!("CARGO_PKG_VERSION"))
        .map_err(|e| format!("this build has an unreadable version: {e}"))?;
    let next = semver::Version::parse(&manifest.version)
        .map_err(|e| format!("the feed has an unreadable version: {e}"))?;
    if next <= current {
        return Ok(None);
    }

    let Some(platform) = manifest.platforms.get(target) else {
        return Ok(None);
    };
    tenkai_core::journal!(
        "update: {} is available (this build is {})",
        manifest.version,
        current
    );
    Ok(Some(Available {
        version: manifest.version,
        notes: manifest.notes,
        url: platform.url.clone(),
        signature: platform.signature.clone(),
    }))
}

/// What an automatic check has to say to the user: a version when one is available, nothing for
/// "up to date" and nothing for an error (an auto check must never pop an error by itself).
pub fn available_version(result: Check) -> Option<String> {
    match result {
        Ok(Some(update)) => Some(update.version),
        Ok(None) | Err(_) => None,
    }
}

/// The automatic check's memory for this run. Clicking "Later" on a version keeps that version
/// quiet while Tenkai stays open; a newer release may ask again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoUpdate {
    /// the version the user answered "Later" on
    dismissed: Option<String>,
}

impl AutoUpdate {
    /// The user clicked "Later" on `version`.
    pub fn dismiss(&mut self, version: &str) {
        self.dismissed = Some(version.to_string());
    }

    /// Whether a check that found `found` may open the prompt by itself. `busy` is an open sheet,
    /// a pairing prompt or an input session: the check skips rather than take the window over.
    pub fn should_prompt(&self, found: Option<&str>, busy: bool) -> bool {
        let Some(version) = found else {
            return false;
        };
        !busy && self.dismissed.as_deref() != Some(version)
    }
}

/// Check, download, verify, install and relaunch. Returns `Ok(None)` when this
/// build is already current; otherwise it never returns because the process is
/// replaced by the new one (macOS) or exits for the installer (Windows).
///
/// `progress` is called with bytes downloaded and the total when the server
/// supplies one (`Content-Length`).
pub fn check_and_install(
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<Option<String>, String> {
    let result = install_update(&mut progress);
    if let Err(e) = &result {
        tenkai_core::journal!("update: failed: {e}");
    }
    result
}

fn install_update(progress: &mut impl FnMut(u64, Option<u64>)) -> Result<Option<String>, String> {
    let Some(update) = check()? else {
        return Ok(None);
    };
    tenkai_core::journal!("update: downloading {}", update.url);
    let bytes = download(&update, progress)?;
    verify(&bytes, &update.signature)?;
    tenkai_core::journal!("update: downloaded and verified {} bytes", bytes.len());
    install(&bytes)?;
    finish();
}

fn download(
    update: &Available,
    progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, String> {
    let mut response = ureq::get(&update.url)
        .call()
        .map_err(|e| format!("could not download {}: {e}", update.url))?;
    let total = response.body().content_length();
    if total.is_some_and(|total| total > MAX_DOWNLOAD) {
        return Err(format!(
            "the update is {} bytes, larger than the {} byte limit",
            total.unwrap_or_default(),
            MAX_DOWNLOAD
        ));
    }

    let mut reader = response.body_mut().with_config().reader();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0).min(MAX_DOWNLOAD) as usize);
    let mut chunk = [0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|e| format!("the update download stopped: {e}"))?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > MAX_DOWNLOAD {
            return Err(format!("the update is larger than {MAX_DOWNLOAD} bytes"));
        }
        bytes.extend_from_slice(&chunk[..read]);
        progress(done, total);
    }
    Ok(bytes)
}

fn verify(bytes: &[u8], signature: &str) -> Result<(), String> {
    let signature = Signature::decode(&signature_text(signature))
        .map_err(|e| format!("unreadable update signature: {e}"))?;
    public_key()?
        .verify(bytes, &signature, false)
        .map_err(|e| format!("the update is not signed by Tenkai: {e}"))
}

/// The release feed keeps Tauri's format: `signature` is the base64 text of the
/// artifact's `.sig` file (a minisign signature file). A `.minisig` file on disk
/// is that signature as plain text. Accept both, so one `latest.json` is valid
/// for both the 0.9.x Tauri updater and this one.
fn signature_text(signature: &str) -> String {
    let signature = signature.trim();
    if signature.starts_with("untrusted comment:") {
        return signature.to_string();
    }
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(signature)
        .ok()
        .and_then(|decoded| String::from_utf8(decoded).ok())
        .unwrap_or_else(|| signature.to_string())
}

#[cfg(target_os = "macos")]
fn install(bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let target = macos_bundle()?;
    let parent = target
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", target.display()))?;

    // The swap is two renames, so the temporary bundle must sit on the same
    // volume as the installed app.
    let temp = tempfile::Builder::new()
        .prefix("tenkai-update-")
        .tempdir_in(parent)
        .map_err(|e| format!("could not make room next to {}: {e}", target.display()))?;
    let staged = temp.path().join("Tenkai.app");
    std::fs::create_dir_all(&staged)
        .map_err(|e| format!("could not create {}: {e}", staged.display()))?;

    let decoder = flate2::read::GzDecoder::new(bytes);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|e| format!("unreadable update archive: {e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("unreadable update archive: {e}"))?;
        // The tarball holds `Tenkai.app/...`; strip the bundle name because the
        // temporary directory itself becomes the new bundle.
        let relative: PathBuf = entry
            .path()
            .map_err(|e| format!("bad path in update archive: {e}"))?
            .iter()
            .skip(1)
            .collect();
        if relative.as_os_str().is_empty() {
            continue;
        }
        let out = staged.join(&relative);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
        }
        entry
            .unpack(&out)
            .map_err(|e| format!("could not unpack {}: {e}", out.display()))?;
    }
    if !staged.join("Contents/MacOS").is_dir() {
        return Err("the update archive is not a macOS app bundle".into());
    }
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("could not set permissions on the new app: {e}"))?;

    let previous = temp.path().join("previous.app");
    std::fs::rename(&target, &previous)
        .map_err(|e| format!("could not move the old app aside: {e}"))?;
    if let Err(e) = std::fs::rename(&staged, &target) {
        let _ = std::fs::rename(&previous, &target);
        return Err(format!("could not put the new app in place: {e}"));
    }
    // `previous` and the staging directory go away with `temp`.
    Ok(())
}

/// The `.app` bundle this executable lives in.
#[cfg(target_os = "macos")]
fn macos_bundle() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not find this app: {e}"))?;
    exe.ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .map(PathBuf::from)
        .ok_or_else(|| format!("{} is not inside a .app bundle", exe.display()))
}

/// Passive, restart when done, and `/NS`: the cargo-packager NSIS template recreates the Desktop
/// and Start-menu shortcuts for every passive/silent install, which would bring back one the user
/// deleted. `/NS` is its documented opt-out, so an update leaves the user's shortcuts alone.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const NSIS_ARGS: [&str; 3] = ["/P", "/R", "/NS"];

#[cfg(target_os = "windows")]
fn install(bytes: &[u8]) -> Result<(), String> {
    let setup =
        std::env::temp_dir().join(format!("tenkai-{}-setup.exe", env!("CARGO_PKG_VERSION")));
    std::fs::write(&setup, bytes).map_err(|e| format!("could not save the installer: {e}"))?;
    // The NSIS setup is a GUI exe, so it shows no console of its own; no CREATE_NO_WINDOW needed.
    tenkai_core::journal!("update: starting {} /P /R /NS", setup.display());
    std::process::Command::new(&setup)
        .args(NSIS_ARGS)
        .spawn()
        .map_err(|e| format!("could not start the installer: {e}"))?;
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn install(_bytes: &[u8]) -> Result<(), String> {
    Err("updates are only supported on macOS and Windows".into())
}

/// End this process. On macOS the bundle has already been replaced, so start
/// the executable now at that path. On Windows the installer (started with
/// `/R`) kills this process and restarts the new build itself.
#[cfg(target_os = "macos")]
fn finish() -> ! {
    match std::env::current_exe() {
        Ok(exe) => {
            if let Err(e) = std::process::Command::new(&exe)
                .env_remove("TENKAI_UPDATE")
                .spawn()
            {
                eprintln!("could not relaunch {}: {e}", exe.display());
            }
        }
        Err(e) => eprintln!("could not find this app to relaunch it: {e}"),
    }
    std::process::exit(0);
}

#[cfg(target_os = "windows")]
fn finish() -> ! {
    tenkai_core::journal!("update: exiting so the installer can replace Tenkai.exe");
    std::process::exit(0);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn finish() -> ! {
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment(name: &str) -> Option<String> {
        match name {
            "TENKAI_UPDATE_URL" => Some("http://127.0.0.1:9/latest.json".into()),
            "TENKAI_UPDATE_PUBKEY" => Some("untrusted comment: not a key\nAAAA".into()),
            _ => None,
        }
    }

    #[test]
    fn environment_overrides_are_off_in_release_configuration() {
        // A debug build may pick a local feed; a release build must keep both
        // the feed and the signing key baked in.
        assert_eq!(
            endpoint_with(environment, true),
            "http://127.0.0.1:9/latest.json"
        );
        assert_eq!(endpoint_with(environment, false), DEFAULT_ENDPOINT);

        assert_eq!(
            public_key_text(environment, true).unwrap(),
            "untrusted comment: not a key\nAAAA"
        );
        let release_key = public_key_text(environment, false).unwrap();
        assert_ne!(release_key, "untrusted comment: not a key\nAAAA");
        assert!(PublicKey::decode(&release_key).is_ok());
    }

    #[test]
    fn compiled_build_uses_the_expected_override_policy() {
        // Run under `cargo test --release` this asserts the environment loses.
        assert_eq!(ENV_OVERRIDES, cfg!(debug_assertions));
        let expected = if cfg!(debug_assertions) {
            "http://127.0.0.1:9/latest.json"
        } else {
            DEFAULT_ENDPOINT
        };
        assert_eq!(endpoint_with(environment, ENV_OVERRIDES), expected);
    }

    #[test]
    fn bundled_key_decodes() {
        // The key from the old tauri.conf.json must stay usable here; a typo would only
        // show up as "every update is forged".
        assert!(public_key().is_ok());
    }

    #[test]
    fn bundled_key_is_the_one_0_9_x_installs_trust() {
        // 0.9.10–0.9.12 verifies 0.10.x against this key id (tauri.conf.json at v0.9.12).
        // Rotating it would make every installed 0.9.x app reject the update.
        let key = public_key_text(|_| None, false).unwrap();
        assert!(
            key.contains("minisign public key: C901DEA17478B571"),
            "unexpected update key: {key}"
        );
    }

    #[test]
    fn feed_signature_is_accepted_as_base64_or_plain_text() {
        // The Tauri feed carries the base64 `.sig` file; a `.minisig` on disk is plain text.
        // Both must reach `Signature::decode`, or every update is "unreadable".
        let plain = "untrusted comment: test\nAAAA\n";
        assert_eq!(signature_text(plain), plain.trim());
        use base64::Engine as _;
        let wrapped = base64::engine::general_purpose::STANDARD.encode(plain);
        assert_eq!(signature_text(&wrapped), plain);
    }

    #[test]
    fn passive_update_does_not_recreate_shortcuts() {
        // Without `/NS` the NSIS template calls CreateDesktopShortcut on every passive install.
        assert!(NSIS_ARGS.contains(&"/P") && NSIS_ARGS.contains(&"/R"));
        assert!(NSIS_ARGS.contains(&"/NS"));
    }

    #[test]
    fn installer_survives_the_running_app_check_race() {
        // cargo-packager 0.11.8 ships nsis-tauri-utils 0.2.1, whose KillProcess fails
        // when the app exits between its two process scans (tauri#12309: the updater
        // spawns the setup and quits at once). It also fails on the SYSTEM lock-screen
        // helper. The stock template aborted with "Failed to kill Tenkai"; the vendored
        // one must try, go on, and retry the real exe copy instead.
        let template = include_str!("../installer.nsi");
        let check = template
            .split("!macro CheckIfAppIsRunning")
            .nth(1)
            .and_then(|rest| rest.split("!macroend").next())
            .expect("installer template lost CheckIfAppIsRunning");
        assert!(check.contains("KillProcess"), "{check}");
        assert!(check.contains("Goto app_check_done"), "{check}");
        assert!(!check.contains("failedToKillApp"), "{check}");
        assert!(template.contains("File /nonfatal \"${MAINBINARYSRCPATH}\""));
        assert!(template.contains("main_binary_locked:"));
    }

    #[test]
    fn newer_versions_are_newer() {
        let current = semver::Version::parse("0.9.12").unwrap();
        assert!(semver::Version::parse("0.10.0").unwrap() > current);
        assert!(semver::Version::parse("0.9.12").unwrap() <= current);
    }

    #[test]
    fn project_platform_key_is_known() {
        // This crate only ships for the two targets with a feed entry.
        assert!(matches!(
            target_key(),
            Some("darwin-aarch64") | Some("windows-x86_64")
        ));
    }

    fn available(version: &str) -> Available {
        Available {
            version: version.into(),
            notes: None,
            url: String::new(),
            signature: String::new(),
        }
    }

    #[test]
    fn an_automatic_check_stays_silent_without_a_newer_release() {
        // No update and a failed check must both leave the user alone; only a release is news.
        let none: Result<Option<Available>, String> = Ok(None);
        assert_eq!(available_version(none), None);
        let error: Result<Option<Available>, String> = Err("offline".into());
        assert_eq!(available_version(error), None);
        assert_eq!(
            available_version(Ok(Some(available("0.11.0")))),
            Some("0.11.0".into())
        );
    }

    #[test]
    fn later_keeps_this_version_quiet_but_a_newer_release_asks_again() {
        let mut auto = AutoUpdate::default();
        assert!(auto.should_prompt(Some("0.11.0"), false));
        auto.dismiss("0.11.0");
        assert!(
            !auto.should_prompt(Some("0.11.0"), false),
            "Later must not bring the same prompt back"
        );
        assert!(
            auto.should_prompt(Some("0.12.0"), false),
            "a newer release is a new question"
        );
    }

    #[test]
    fn an_open_sheet_or_live_session_is_not_interrupted() {
        let auto = AutoUpdate::default();
        assert!(!auto.should_prompt(Some("0.11.0"), true));
        assert!(!auto.should_prompt(None, false));
    }
}

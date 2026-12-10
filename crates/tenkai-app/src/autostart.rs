//! Start with the computer, registered exactly as `tauri-plugin-autostart` did: the crate behind
//! that plugin (`auto-launch` 0.6), app name "Tenkai" (Tauri's `PackageInfo::name`) and the same
//! `--autostart` argument. The login item users already have therefore keeps pointing at the same
//! LaunchAgent (`~/Library/LaunchAgents/Tenkai.plist`) or `Run\Tenkai` value.
//!
//! A dev build never touches it: `cargo run` must not repoint the user's login item at
//! `target/debug`. The shipped (release) app owns it, and rewrites its own path on start so the
//! item follows the bundle after an in-app update.

use auto_launch::{AutoLaunch, AutoLaunchBuilder};

const APP: &str = "Tenkai";
const ARGS: [&str; 1] = ["--autostart"];

fn launcher() -> Result<AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut builder = AutoLaunchBuilder::new();
    builder.set_app_name(APP).set_args(&ARGS);
    // the plugin registered the executable inside the bundle, not the .app
    builder.set_app_path(&exe.to_string_lossy());
    #[cfg(target_os = "macos")]
    builder.set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent);
    builder.build().map_err(|e| e.to_string())
}

/// Turn the login item on or off.
pub fn set(on: bool) {
    let Ok(launch) = launcher() else { return };
    if launch.is_enabled().unwrap_or(false) == on {
        return;
    }
    let result = if on {
        launch.enable()
    } else {
        launch.disable()
    };
    match result {
        Ok(()) => tenkai_core::journal!("start with computer: {on}"),
        Err(e) => tenkai_core::journal!("start with computer ({on}) failed: {e}"),
    }
}

/// Follow `settings.manual_start` at launch, like the Tauri build did. In a release build an
/// enabled login item is rewritten so it points at this bundle after an update moved the binary.
pub fn apply(want: bool) {
    if cfg!(debug_assertions) {
        return;
    }
    let Ok(launch) = launcher() else { return };
    let enabled = launch.is_enabled().unwrap_or(false);
    if enabled == want {
        if want {
            let _ = launch.enable();
        }
        return;
    }
    set(want);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_login_item_matches_the_tauri_plugin() {
        let launch = super::launcher().expect("a launcher can be built");
        assert_eq!(
            launch.get_app_name(),
            "Tenkai",
            "the LaunchAgent / Run value is named 'Tenkai'"
        );
        assert_eq!(
            launch.get_args(),
            ["--autostart"],
            "existing login items pass --autostart"
        );
        assert!(std::path::Path::new(launch.get_app_path()).is_absolute());
    }
}

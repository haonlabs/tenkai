//! Native notifications on the desktop.
//!
//! Everything the app wants the user to see outside its window arrives as
//! `tenkai_core::Event::Notify`: crossing failures, pair requests, "saved to ...", and the
//! notifications another device mirrors here. `notify-rust` shows them as real system
//! notifications on both targets (NSUserNotification on macOS, a WinRT toast on Windows).
//!
//! Showing one may block until the platform accepts it, so every call is handed to a short-lived
//! thread; the GPUI thread never waits on the notification centre.

use std::thread;

/// The bundle / AppUserModel id the installer registers. Windows toasts are grouped under it and
/// macOS attributes the banner to the app; both need the value the shipped bundle carries.
pub const APP_ID: &str = "id.haonlabs.tenkai";

/// Show one notification. The text is already human-readable when it gets here; no formatting.
pub fn show(title: &str, body: &str) {
    let (title, body) = (title.to_owned(), body.to_owned());
    let spawned = thread::Builder::new()
        .name("tenkai-notify".into())
        .spawn(move || deliver(&title, &body));
    if let Err(error) = spawned {
        log::warn!("notification thread: {error}");
    }
}

fn deliver(title: &str, body: &str) {
    let mut notification = notify_rust::Notification::new();
    notification.summary(title).body(body);

    #[cfg(target_os = "macos")]
    {
        // Set once per process; the second and later calls return AlreadySet, which is fine.
        let _ = notify_rust::set_application(APP_ID);
    }
    #[cfg(target_os = "windows")]
    {
        notification.app_id(APP_ID);
    }

    match notification.show() {
        Ok(_) => log::info!("notification: {title}"),
        Err(error) => log::warn!("notification: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id must match `tauri.conf.json` / the packager so an upgrade keeps one notification
    /// source instead of two.
    #[test]
    fn app_id_matches_the_bundle_identifier() {
        assert_eq!(APP_ID, "id.haonlabs.tenkai");
    }
}

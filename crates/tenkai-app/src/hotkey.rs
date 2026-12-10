//! Ctrl+Alt+V, the same global shortcut the Tauri build registered: the files that just
//! arrived go onto the clipboard and are pasted into the app in front.
//!
//! The shortcut is process-wide and lives as long as the app, so the manager stays here.
//! Presses are drained on the UI tick; a release is one paste, as today (holding the chord
//! must not paste repeatedly).

use std::cell::RefCell;

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

thread_local! {
    static MANAGER: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
}

/// Register Ctrl+Alt+V. On macOS this is ⌃⌥V, exactly the plugin's `CONTROL | ALT` + `KeyV`.
pub fn install() -> Result<(), String> {
    let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
    manager
        .register(HotKey::new(
            Some(Modifiers::ALT | Modifiers::CONTROL),
            Code::KeyV,
        ))
        .map_err(|e| e.to_string())?;
    MANAGER.with(|m| m.borrow_mut().replace(manager));
    Ok(())
}

/// True when the shortcut was released since the last call.
pub fn take_release() -> bool {
    let mut released = false;
    while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
        if event.state == HotKeyState::Released {
            released = true;
        }
    }
    released
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_shortcut_is_ctrl_alt_v() {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers};
        let hotkey = HotKey::new(Some(Modifiers::ALT | Modifiers::CONTROL), Code::KeyV);
        assert_eq!(hotkey.mods, Modifiers::ALT | Modifiers::CONTROL);
        assert_eq!(hotkey.key, Code::KeyV);
    }
}

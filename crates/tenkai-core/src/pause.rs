//! Pause: the one switch that keeps Tenkai out of the way while the user plays.
//!
//! Pausing turns portal crossings and the edge glow off, takes no mouse or keyboard (local or
//! injected), and ends any input session in either direction. Clipboard and file transfers keep
//! working. A pause carries a reason: the user's switch, or the full-screen-game watcher added in
//! part 2. Reasons are independent, so the game watcher resuming never lifts a manual pause.
//!
//! The tracker and the KVM receiver both ask [`input_allowed`] before portals or input; there is
//! no other way into a session.

use crate::{event::Event, kvm, Core};
use std::sync::atomic::{AtomicU8, Ordering};

/// Why Tenkai is paused. `Manual` is the user; `Auto` is the full-screen-game watcher (part 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseReason {
    Manual,
    Auto,
}

impl PauseReason {
    fn bit(self) -> u8 {
        match self {
            Self::Manual => 0b01,
            Self::Auto => 0b10,
        }
    }
}

/// One bit per active reason; both may be set at once.
static REASONS: AtomicU8 = AtomicU8::new(0);

/// Pause for `reason` (idempotent). Another reason's pause stays.
pub fn pause(reason: PauseReason) {
    REASONS.fetch_or(reason.bit(), Ordering::SeqCst);
}

/// Clear `reason`'s pause. Tenkai stays paused while any other reason is still active.
pub fn resume(reason: PauseReason) {
    REASONS.fetch_and(!reason.bit(), Ordering::SeqCst);
}

/// Whether Tenkai is paused for any reason right now.
pub fn paused() -> bool {
    REASONS.load(Ordering::SeqCst) != 0
}

/// Why it is paused, if it is; the manual reason wins when both are set.
pub fn reason() -> Option<PauseReason> {
    let bits = REASONS.load(Ordering::SeqCst);
    if bits & PauseReason::Manual.bit() != 0 {
        Some(PauseReason::Manual)
    } else if bits & PauseReason::Auto.bit() != 0 {
        Some(PauseReason::Auto)
    } else {
        None
    }
}

/// The gate portal triggering and input sessions go through: `false` while paused.
pub fn input_allowed() -> bool {
    !paused()
}

impl Core {
    /// Pause or resume Tenkai for `reason`. Pausing ends any input session in either direction
    /// (the pointer comes home) and releases any overlay that was catching a drag. A manual pause
    /// is saved in Settings, so a restart starts paused. Returns whether Tenkai is paused now.
    pub fn set_paused(&self, on: bool, reason: PauseReason) -> bool {
        if on {
            pause(reason);
        } else {
            resume(reason);
        }
        if reason == PauseReason::Manual {
            let mut s = self.state.lock().unwrap();
            s.settings.paused = on;
            s.settings.save();
        }
        if on {
            kvm::end_sessions();
            // a driven session's band and state go at once; the cursor is shown here, not only
            // when its async loop notices
            let driven = self.state.lock().unwrap().session.is_some();
            if driven {
                self.free_driven();
            }
        }
        let now = paused();
        self.emit(Event::Pause { paused: now });
        self.host.refresh_tray();
        now
    }

    /// Whether Tenkai is paused for any reason.
    pub fn paused(&self) -> bool {
        paused()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The state is process-global; tests that change it must not overlap.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn clean() -> std::sync::MutexGuard<'static, ()> {
        let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        REASONS.store(0, Ordering::SeqCst);
        guard
    }

    #[test]
    fn paused_blocks_portals_and_input_until_resumed() {
        let _g = clean();
        assert!(input_allowed());

        pause(PauseReason::Manual);
        assert!(paused());
        assert!(
            !input_allowed(),
            "the tracker and receiver ask this before a crossing"
        );

        resume(PauseReason::Manual);
        assert!(
            input_allowed(),
            "resuming restores crossings without a restart"
        );
        assert_eq!(reason(), None);
    }

    #[test]
    fn auto_and_manual_pauses_do_not_clear_each_other() {
        let _g = clean();
        pause(PauseReason::Manual);
        pause(PauseReason::Auto);

        resume(PauseReason::Auto);
        assert!(paused(), "the game ending does not lift the user's pause");
        assert_eq!(reason(), Some(PauseReason::Manual));

        pause(PauseReason::Auto);
        resume(PauseReason::Manual);
        assert!(
            paused(),
            "unpausing by hand leaves the game's pause in place"
        );
        assert_eq!(reason(), Some(PauseReason::Auto));

        resume(PauseReason::Auto);
        assert!(!paused());
        assert_eq!(reason(), None);
    }
}

//! Pause: the one switch that keeps Tenkai out of the way while the user plays.
//!
//! Pausing turns portal crossings and the edge glow off, takes no mouse or keyboard (local or
//! injected), and ends any input session in either direction. Clipboard and file transfers keep
//! working. A pause carries a reason: the user's switch, the full-screen-game watcher, or the
//! no-paired-device watcher. Reasons are independent, so an automatic resume never lifts a manual
//! pause.
//!
//! The tracker and the KVM receiver both ask [`input_allowed`] before portals or input; there is
//! no other way into a session.

use crate::{event::Event, kvm, platform, Core};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Why Tenkai is paused. `Manual` is the user, `Auto` is the full-screen-game watcher, and
/// `NoPeer` is the no-paired-device-nearby watcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseReason {
    Manual,
    Auto,
    NoPeer,
}

impl PauseReason {
    fn bit(self) -> u8 {
        match self {
            Self::Manual => 0b001,
            Self::Auto => 0b010,
            Self::NoPeer => 0b100,
        }
    }
}

/// One bit per active reason; all may be set at once.
static REASONS: AtomicU8 = AtomicU8::new(0);

/// Set by a manual Resume while a full-screen game is still up: the watcher must not put the Auto
/// pause straight back. It is cleared by the first sample that sees no game, so the next game (or
/// the same one after leaving) pauses normally.
static AUTO_SUPPRESSED: AtomicBool = AtomicBool::new(false);

/// Set by a manual Resume while no paired device is nearby: the watcher must not put the NoPeer
/// pause straight back. It is cleared by the first sample that sees a paired device again, so the
/// next absence (or the same one after the device returns) pauses normally.
static NO_PEER_SUPPRESSED: AtomicBool = AtomicBool::new(false);

/// Pause for `reason` (idempotent). Another reason's pause stays.
pub fn pause(reason: PauseReason) {
    REASONS.fetch_or(reason.bit(), Ordering::SeqCst);
}

/// Clear `reason`'s pause. Tenkai stays paused while any other reason is still active.
pub fn resume(reason: PauseReason) {
    REASONS.fetch_and(!reason.bit(), Ordering::SeqCst);
}

/// The user's own Resume (header switch or tray): lifts every reason, including both watchers',
/// and holds each watcher off until it sees its condition clear.
pub fn resume_manually() {
    REASONS.store(0, Ordering::SeqCst);
    AUTO_SUPPRESSED.store(true, Ordering::SeqCst);
    NO_PEER_SUPPRESSED.store(true, Ordering::SeqCst);
}

/// A Wake up request lifts only the no-peer pause and holds the watcher off until a paired device
/// is heard again; a manual pause stays.
pub fn wake_peer() {
    resume(PauseReason::NoPeer);
    NO_PEER_SUPPRESSED.store(true, Ordering::SeqCst);
}

/// Whether Tenkai is paused for any reason right now.
pub fn paused() -> bool {
    REASONS.load(Ordering::SeqCst) != 0
}

/// Paused for a local reason (`Manual` or `Auto`), excluding `NoPeer` so two idle peers
/// waiting on each other never deadlock.
pub fn locally_paused() -> bool {
    REASONS.load(Ordering::SeqCst) & (PauseReason::Manual.bit() | PauseReason::Auto.bit()) != 0
}

/// Why it is paused, if it is; the manual reason wins, then a full-screen game, then no peer.
pub fn reason() -> Option<PauseReason> {
    let bits = REASONS.load(Ordering::SeqCst);
    if bits & PauseReason::Manual.bit() != 0 {
        Some(PauseReason::Manual)
    } else if bits & PauseReason::Auto.bit() != 0 {
        Some(PauseReason::Auto)
    } else if bits & PauseReason::NoPeer.bit() != 0 {
        Some(PauseReason::NoPeer)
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
    /// is saved in Settings, so a restart starts paused. A manual resume lifts an Auto pause too
    /// and keeps the game watcher off until it sees the game leave, so the switch does not flip
    /// straight back. Returns whether Tenkai is paused now.
    pub fn set_paused(&self, on: bool, reason: PauseReason) -> bool {
        if on {
            pause(reason);
        } else if reason == PauseReason::Manual {
            resume_manually();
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
            // Paused Tenkai shows no portals; destroying their windows means not even a style bug
            // in the OS seam can leave something over another app's clicks.
            self.show_portal_windows(false);
        } else if !paused() {
            // back from the last pause reason: the saved portals get their windows again
            self.show_portal_windows(true);
        }
        let now = paused();
        let why = crate::pause::reason();
        self.emit(Event::Pause {
            paused: now,
            reason: why,
        });
        self.host.refresh_tray();
        crate::api::session::notify_availability();
        now
    }

    /// Whether Tenkai is paused for any reason.
    pub fn paused(&self) -> bool {
        paused()
    }

    /// Create or destroy every saved portal's overlay window. Hiding leaves the portal in
    /// settings, so resume builds its window again through `place_portal`.
    pub(crate) fn show_portal_windows(&self, show: bool) {
        let portals: Vec<(String, crate::platform::Portal)> = {
            let s = self.state.lock().unwrap();
            s.settings
                .portals
                .iter()
                .filter(|(fp, _)| s.settings.is_paired(fp))
                .map(|(fp, portal)| (fp.clone(), *portal))
                .collect()
        };
        for (fp, portal) in portals {
            if show {
                if let Err(e) = self.place_portal(&fp, &portal) {
                    journal!("overlay: {e}");
                }
            } else {
                self.host.hide_window(&crate::state::portal_label(&fp));
            }
        }
    }

    /// Watch for a full-screen game while `auto_pause_for_games` is on: pause Tenkai (`Auto`) about
    /// two seconds after one takes the screen, and resume when it is gone. A manual pause is never
    /// cleared; turning the setting off lifts an Auto pause on the next sample. A manual resume
    /// keeps this watcher off until it has seen the game leave, so it does not pause straight back.
    pub fn start_auto_pause(self: &Arc<Self>) {
        let core = self.clone();
        self.spawn(async move {
            let mut watch = GameWatch::default();
            let mut tick = tokio::time::interval(GAME_POLL);
            loop {
                tick.tick().await;
                let enabled = core.state.lock().unwrap().settings.auto_pause_for_games;
                let game = enabled && platform::fullscreen_game_active();
                if !game {
                    // the game is gone: a manual resume no longer needs to hold the watcher off
                    AUTO_SUPPRESSED.store(false, Ordering::SeqCst);
                }
                let suppressed = AUTO_SUPPRESSED.load(Ordering::SeqCst);
                if let Some(on) =
                    watch.poll(enabled, game, Instant::now(), GAME_DEBOUNCE, suppressed)
                {
                    core.set_paused(on, PauseReason::Auto);
                }
            }
        });
    }

    /// Watch for paired devices on the network while `auto_pause_without_device` is on: pause Tenkai
    /// (`NoPeer`) after a grace period with none live, and resume when one is heard again. Nothing is
    /// auto-paused before at least one device is paired. A manual pause is never cleared; turning the
    /// setting off lifts a NoPeer pause on the next sample. A manual resume keeps this watcher off
    /// until it has seen a paired device again, so it does not pause straight back.
    pub fn start_pause_without_peer(self: &Arc<Self>) {
        let core = self.clone();
        self.spawn(async move {
            let mut watch = PeerWatch::default();
            let mut tick = tokio::time::interval(PEER_POLL);
            loop {
                tick.tick().await;
                let (enabled, absent) = {
                    let s = core.state.lock().unwrap();
                    let enabled =
                        s.settings.auto_pause_without_device && !s.settings.paired.is_empty();
                    (enabled, enabled && !s.has_live_paired_peer())
                };
                if !absent {
                    // a paired device is back (or the watcher is disarmed): a manual resume can
                    // stop holding it off
                    NO_PEER_SUPPRESSED.store(false, Ordering::SeqCst);
                }
                let suppressed = NO_PEER_SUPPRESSED.load(Ordering::SeqCst);
                if let Some(on) =
                    watch.poll(enabled, absent, Instant::now(), PEER_DEBOUNCE, suppressed)
                {
                    core.set_paused(on, PauseReason::NoPeer);
                }
            }
        });
    }
}

/// How often the watcher samples the OS, and how long the answer must hold before Tenkai follows:
/// long enough that alt-tabbing out for a moment does not flap the pause, short enough to feel
/// automatic.
const GAME_POLL: Duration = Duration::from_secs(1);
const GAME_DEBOUNCE: Duration = Duration::from_secs(2);

/// How often the no-peer watcher checks presence, and how long absence or presence must hold:
/// long enough for startup discovery and missed heartbeats not to flap the pause, short enough to
/// step aside soon after leaving the network.
const PEER_POLL: Duration = Duration::from_secs(1);
const PEER_DEBOUNCE: Duration = Duration::from_secs(5);

/// The no-peer watcher's state machine, with no timer of its own so tests can feed it observations
/// and timestamps. It reports a change only once the observation has held for `hold`.
#[derive(Default)]
struct PeerWatch {
    /// what the watcher has settled on: whether no paired device is nearby
    absent: bool,
    /// a different observation being timed: `(what, since when)`
    pending: Option<(bool, Instant)>,
    /// whether the watcher has set a NoPeer pause
    paused: bool,
}

impl PeerWatch {
    /// One observation. Returns the no-peer-pause state to apply when it changed; turning the
    /// setting off (or unpairing every device) reports a resume at once. `suppressed` (the user
    /// resumed by hand) ignores the absence until a paired device is present again, without
    /// reporting anything: the resume already happened.
    fn poll(
        &mut self,
        enabled: bool,
        absent: bool,
        now: Instant,
        hold: Duration,
        suppressed: bool,
    ) -> Option<bool> {
        if suppressed {
            self.absent = false;
            self.pending = None;
            self.paused = false;
            return None;
        }
        if !enabled {
            self.absent = false;
            self.pending = None;
            return self.paused.then(|| {
                self.paused = false;
                false
            });
        }
        if absent == self.absent {
            self.pending = None;
            return None;
        }
        match self.pending {
            Some((pending, since)) if pending == absent => {
                if now.duration_since(since) < hold {
                    return None;
                }
            }
            _ => {
                self.pending = Some((absent, now));
                return None;
            }
        }
        self.pending = None;
        self.absent = absent;
        self.paused = absent;
        Some(absent)
    }
}

/// The full-screen-game watcher's state machine, with no timer of its own so tests can feed it
/// observations and timestamps. It reports a change only once the observation has held for `hold`.
#[derive(Default)]
struct GameWatch {
    /// what the watcher has settled on
    game: bool,
    /// a different observation being timed: `(what, since when)`
    pending: Option<(bool, Instant)>,
    /// whether the watcher has set an Auto pause
    paused: bool,
}

impl GameWatch {
    /// One observation. Returns the auto-pause state to apply when it changed; turning the setting
    /// off reports a resume at once. `suppressed` (the user resumed by hand) ignores the game until
    /// it is gone, without reporting anything: the resume already happened.
    fn poll(
        &mut self,
        enabled: bool,
        game: bool,
        now: Instant,
        hold: Duration,
        suppressed: bool,
    ) -> Option<bool> {
        if suppressed {
            self.game = false;
            self.pending = None;
            self.paused = false;
            return None;
        }
        if !enabled {
            self.game = false;
            self.pending = None;
            return self.paused.then(|| {
                self.paused = false;
                false
            });
        }
        if game == self.game {
            self.pending = None;
            return None;
        }
        match self.pending {
            Some((pending, since)) if pending == game => {
                if now.duration_since(since) < hold {
                    return None;
                }
            }
            _ => {
                self.pending = Some((game, now));
                return None;
            }
        }
        self.pending = None;
        self.game = game;
        self.paused = game;
        Some(game)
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
        AUTO_SUPPRESSED.store(false, Ordering::SeqCst);
        NO_PEER_SUPPRESSED.store(false, Ordering::SeqCst);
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

    /// Feed one observation through the watcher and apply its answer, as the real loop does.
    fn observe(watch: &mut GameWatch, enabled: bool, game: bool, at: Instant) {
        if !game {
            AUTO_SUPPRESSED.store(false, Ordering::SeqCst);
        }
        let suppressed = AUTO_SUPPRESSED.load(Ordering::SeqCst);
        if let Some(on) = watch.poll(enabled, game, at, GAME_DEBOUNCE, suppressed) {
            if on {
                pause(PauseReason::Auto);
            } else {
                resume(PauseReason::Auto);
            }
        }
    }

    #[test]
    fn a_game_pauses_after_the_debounce_and_resumes_when_it_goes() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = GameWatch::default();

        observe(&mut watch, true, true, t);
        observe(&mut watch, true, true, t + second * 1);
        assert!(
            !paused(),
            "a brief full-screen blip (alt-tab) does not pause"
        );

        observe(&mut watch, true, true, t + second * 2);
        assert!(paused(), "a held full-screen game pauses Tenkai");
        assert_eq!(reason(), Some(PauseReason::Auto));

        observe(&mut watch, true, false, t + second * 3);
        observe(&mut watch, true, false, t + second * 4);
        assert!(paused(), "leaving the game is debounced too");
        observe(&mut watch, true, false, t + second * 5);
        assert!(!paused(), "the game ending resumes Tenkai");
        assert_eq!(reason(), None);
    }

    #[test]
    fn a_short_alt_tab_does_not_flap_the_pause() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = GameWatch::default();
        observe(&mut watch, true, true, t);
        observe(&mut watch, true, true, t + second);
        observe(&mut watch, true, true, t + second * 2);
        assert!(paused());

        // out for one sample and back: neither direction should have been applied
        observe(&mut watch, true, false, t + second * 3);
        observe(&mut watch, true, true, t + second * 4);
        observe(&mut watch, true, true, t + second * 5);
        assert!(paused(), "one sample out never resumed");
        observe(&mut watch, true, true, t + second * 6);
        assert!(paused());
    }

    #[test]
    fn an_auto_resume_leaves_a_manual_pause_alone() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = GameWatch::default();

        pause(PauseReason::Manual);
        observe(&mut watch, true, true, t);
        observe(&mut watch, true, true, t + second * 2);
        assert_eq!(
            reason(),
            Some(PauseReason::Manual),
            "the manual reason wins"
        );

        observe(&mut watch, true, false, t + second * 3);
        observe(&mut watch, true, false, t + second * 5);
        assert!(paused(), "the game ending does not lift the user's pause");
        assert_eq!(reason(), Some(PauseReason::Manual));
    }

    #[test]
    fn a_manual_resume_clears_an_auto_pause_and_holds_until_the_game_leaves() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = GameWatch::default();

        observe(&mut watch, true, true, t);
        observe(&mut watch, true, true, t + second * 2);
        assert_eq!(reason(), Some(PauseReason::Auto));

        // the header switch (or tray) while the game is still up
        resume_manually();
        assert!(!paused(), "a manual resume lifts the game's pause too");

        // the watcher keeps seeing the game: it must not pause straight back
        observe(&mut watch, true, true, t + second * 3);
        observe(&mut watch, true, true, t + second * 6);
        assert!(!paused(), "the game stays up but the user already resumed");

        // the game leaves; the next one is allowed to pause again
        observe(&mut watch, true, false, t + second * 7);
        assert!(!paused());
        observe(&mut watch, true, true, t + second * 8);
        observe(&mut watch, true, true, t + second * 10);
        assert_eq!(
            reason(),
            Some(PauseReason::Auto),
            "a new game pauses normally after the suppression clears"
        );
    }

    #[test]
    fn turning_the_setting_off_clears_an_auto_pause_at_once() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = GameWatch::default();
        observe(&mut watch, true, true, t);
        observe(&mut watch, true, true, t + second * 2);
        assert_eq!(reason(), Some(PauseReason::Auto));

        // no debounce on disable: the very next sample resumes
        observe(&mut watch, false, true, t + second * 3);
        assert!(!paused(), "turning auto-pause off clears its pause");
        assert_eq!(reason(), None);
    }

    #[test]
    fn the_setting_off_keeps_a_manual_pause_and_does_not_start_a_new_auto_one() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = GameWatch::default();

        pause(PauseReason::Manual);
        observe(&mut watch, false, true, t);
        observe(&mut watch, false, true, t + second * 4);
        assert!(paused());
        assert_eq!(reason(), Some(PauseReason::Manual));

        resume(PauseReason::Manual);
        observe(&mut watch, false, true, t + second * 5);
        assert!(!paused(), "with the setting off a game never pauses Tenkai");
    }

    #[test]
    fn no_peer_and_game_and_manual_pauses_are_independent() {
        let _g = clean();
        pause(PauseReason::Manual);
        pause(PauseReason::Auto);
        pause(PauseReason::NoPeer);
        assert_eq!(reason(), Some(PauseReason::Manual));

        resume(PauseReason::Auto);
        assert_eq!(reason(), Some(PauseReason::Manual));
        resume(PauseReason::Manual);
        assert_eq!(
            reason(),
            Some(PauseReason::NoPeer),
            "the game ending and the user resuming leave the no-peer pause"
        );

        pause(PauseReason::Auto);
        resume(PauseReason::NoPeer);
        assert_eq!(reason(), Some(PauseReason::Auto));
        resume(PauseReason::Auto);
        assert!(!paused());
        assert_eq!(reason(), None);
    }

    /// Feed one observation through the no-peer watcher and apply its answer, as the real loop does.
    fn observe_peer(watch: &mut PeerWatch, enabled: bool, absent: bool, at: Instant) {
        if !absent {
            NO_PEER_SUPPRESSED.store(false, Ordering::SeqCst);
        }
        let suppressed = NO_PEER_SUPPRESSED.load(Ordering::SeqCst);
        if let Some(on) = watch.poll(enabled, absent, at, PEER_DEBOUNCE, suppressed) {
            if on {
                pause(PauseReason::NoPeer);
            } else {
                resume(PauseReason::NoPeer);
            }
        }
    }

    #[test]
    fn absence_pauses_after_the_debounce_and_a_peer_returning_resumes() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();

        // startup grace: no paired peer heard yet must hold for the debounce
        observe_peer(&mut watch, true, true, t);
        observe_peer(&mut watch, true, true, t + second * 4);
        assert!(
            !paused(),
            "a fresh or moving install gets a few seconds to find a paired device"
        );
        observe_peer(&mut watch, true, true, t + second * 5);
        assert!(paused(), "a held absence pauses Tenkai");
        assert_eq!(reason(), Some(PauseReason::NoPeer));

        observe_peer(&mut watch, true, false, t + second * 6);
        observe_peer(&mut watch, true, false, t + second * 10);
        assert!(paused(), "returning home is debounced too");
        observe_peer(&mut watch, true, false, t + second * 11);
        assert!(
            !paused(),
            "a paired device back on the network resumes Tenkai"
        );
        assert_eq!(reason(), None);
    }

    #[test]
    fn a_short_discovery_blip_does_not_flap_the_no_peer_pause() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();
        observe_peer(&mut watch, true, true, t);
        observe_peer(&mut watch, true, true, t + second * 5);
        assert!(paused());

        // one sample with a peer and gone again: neither direction should be applied
        observe_peer(&mut watch, true, false, t + second * 6);
        observe_peer(&mut watch, true, true, t + second * 7);
        observe_peer(&mut watch, true, true, t + second * 12);
        assert!(paused(), "one heartbeat never resumed");

        // the peer returning briefly before the debounce expires does not resume either
        observe_peer(&mut watch, true, false, t + second * 13);
        observe_peer(&mut watch, true, true, t + second * 15);
        assert!(paused());
    }

    #[test]
    fn a_no_peer_resume_leaves_a_manual_pause_alone() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();

        pause(PauseReason::Manual);
        observe_peer(&mut watch, true, true, t);
        observe_peer(&mut watch, true, true, t + second * 5);
        assert_eq!(
            reason(),
            Some(PauseReason::Manual),
            "the manual reason wins"
        );

        observe_peer(&mut watch, true, false, t + second * 6);
        observe_peer(&mut watch, true, false, t + second * 11);
        assert!(paused(), "a peer returning does not lift the user's pause");
        assert_eq!(reason(), Some(PauseReason::Manual));
    }

    #[test]
    fn a_manual_resume_clears_a_no_peer_pause_and_holds_until_a_peer_returns() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();

        observe_peer(&mut watch, true, true, t);
        observe_peer(&mut watch, true, true, t + second * 5);
        assert_eq!(reason(), Some(PauseReason::NoPeer));

        // the header switch (or tray) while still away from paired devices
        resume_manually();
        assert!(!paused(), "a manual resume lifts the no-peer pause too");

        // the watcher keeps seeing no peer: it must not pause straight back
        observe_peer(&mut watch, true, true, t + second * 6);
        observe_peer(&mut watch, true, true, t + second * 12);
        assert!(!paused(), "still away but the user already resumed");

        // a paired device returns; the next absence is allowed to pause again
        observe_peer(&mut watch, true, false, t + second * 13);
        observe_peer(&mut watch, true, false, t + second * 18);
        assert!(!paused());
        observe_peer(&mut watch, true, true, t + second * 19);
        observe_peer(&mut watch, true, true, t + second * 25);
        assert_eq!(
            reason(),
            Some(PauseReason::NoPeer),
            "a new absence pauses normally after the suppression clears"
        );
    }

    #[test]
    fn wake_up_lifts_only_the_no_peer_pause_and_holds_until_a_peer_returns() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();

        observe_peer(&mut watch, true, true, t);
        observe_peer(&mut watch, true, true, t + second * 5);
        assert_eq!(reason(), Some(PauseReason::NoPeer));

        wake_peer();
        assert!(!paused(), "Wake up lifts the no-peer pause");
        observe_peer(&mut watch, true, true, t + second * 6);
        observe_peer(&mut watch, true, true, t + second * 12);
        assert!(!paused(), "the watcher stays off after Wake up");

        observe_peer(&mut watch, true, false, t + second * 13);
        observe_peer(&mut watch, true, false, t + second * 18);
        observe_peer(&mut watch, true, true, t + second * 19);
        observe_peer(&mut watch, true, true, t + second * 25);
        assert_eq!(
            reason(),
            Some(PauseReason::NoPeer),
            "the next absence pauses normally after a peer returns"
        );

        pause(PauseReason::Manual);
        wake_peer();
        assert!(paused(), "Wake up leaves a manual pause alone");
        assert_eq!(reason(), Some(PauseReason::Manual));
    }

    #[test]
    fn turning_the_no_peer_setting_off_clears_its_pause_at_once() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();
        observe_peer(&mut watch, true, true, t);
        observe_peer(&mut watch, true, true, t + second * 5);
        assert_eq!(reason(), Some(PauseReason::NoPeer));

        // no debounce on disable: the very next sample resumes
        observe_peer(&mut watch, false, true, t + second * 6);
        assert!(!paused(), "turning the setting off clears its pause");
        assert_eq!(reason(), None);
    }

    #[test]
    fn the_no_peer_setting_off_keeps_a_manual_pause_and_never_pauses() {
        let _g = clean();
        let (t, second) = (Instant::now(), Duration::from_secs(1));
        let mut watch = PeerWatch::default();

        pause(PauseReason::Manual);
        observe_peer(&mut watch, false, true, t);
        observe_peer(&mut watch, false, true, t + second * 6);
        assert!(paused());
        assert_eq!(reason(), Some(PauseReason::Manual));

        resume(PauseReason::Manual);
        observe_peer(&mut watch, false, true, t + second * 7);
        assert!(
            !paused(),
            "with the setting off no peer absence pauses Tenkai"
        );
    }

    #[test]
    fn peer_uncontrollable_states_trigger_absence_without_mutual_pause_deadlock() {
        use crate::{
            api::session::local_available,
            network::discovery::{self, DeviceInfo, DeviceType, Peer},
            settings::{PairedDevice, Settings},
            state::{State, BAND},
        };
        use std::collections::HashMap;

        let _g = clean();

        // Only Manual and Auto pauses mark this device locally unavailable; NoPeer does not,
        // so two idle peers never deadlock waiting for each other.
        pause(PauseReason::NoPeer);
        assert!(!locally_paused());
        assert!(local_available(false, locally_paused(), false));
        pause(PauseReason::Auto);
        assert!(locally_paused());
        assert!(!local_available(false, locally_paused(), false));
        resume(PauseReason::Auto);
        assert!(!locally_paused());
        pause(PauseReason::Manual);
        assert!(locally_paused());
        assert!(!local_available(false, locally_paused(), false));
        resume(PauseReason::Manual);
        resume(PauseReason::NoPeer);

        assert!(
            !local_available(true, false, false),
            "asleep is unavailable"
        );
        assert!(
            !local_available(false, false, true),
            "blocked secure desktop is unavailable"
        );

        let peer =
            |fp: &str, controllable: bool, available: bool, proto: u32, seen: Instant| Peer {
                info: DeviceInfo {
                    alias: fp.into(),
                    device_type: DeviceType::Desktop,
                    os: "macos".into(),
                    fingerprint: fp.into(),
                    aspect_ratio: 1.6,
                    telemetry_port: 1,
                    transfer_port: 2,
                    kvm_port: 3,
                    proto,
                    mac: None,
                    controllable,
                    available,
                    text: true,
                },
                addr: "192.168.1.2".parse().unwrap(),
                seen,
            };

        let mut settings = Settings::default();
        settings.paired.push(PairedDevice {
            fingerprint: "a".into(),
            alias: "Mac".into(),
        });
        let mut st = State {
            settings,
            peers: HashMap::new(),
            last_y: 0.0,
            session: None,
            hover: None,
            handoff: false,
            carry: Default::default(),
            carry_window: BAND.into(),
            carry_press: None,
            pending: HashMap::new(),
            next_request: 0,
            recent: Vec::new(),
            outbox: Vec::new(),
        };

        let now = Instant::now();
        st.peers
            .insert("a".into(), peer("a", true, true, kvm::PROTOCOL, now));
        assert!(st.has_live_paired_peer());

        st.peers
            .insert("a".into(), peer("a", true, false, kvm::PROTOCOL, now));
        assert!(
            !st.has_live_paired_peer(),
            "asleep, paused, or blocked-secure peer counts as absent"
        );

        st.peers
            .insert("a".into(), peer("a", false, true, kvm::PROTOCOL, now));
        assert!(
            !st.has_live_paired_peer(),
            "peer lacking input permission counts as absent"
        );

        st.peers
            .insert("a".into(), peer("a", true, true, kvm::PROTOCOL + 1, now));
        assert!(
            !st.has_live_paired_peer(),
            "protocol-mismatched peer counts as absent"
        );

        st.peers.insert(
            "a".into(),
            peer(
                "a",
                true,
                true,
                kvm::PROTOCOL,
                now - discovery::STALE - Duration::from_secs(1),
            ),
        );
        assert!(!st.has_live_paired_peer(), "stale peer counts as absent");

        // A second paired peer that is controllable keeps Tenkai active even while the first sleeps.
        st.settings.paired.push(PairedDevice {
            fingerprint: "b".into(),
            alias: "PC".into(),
        });
        st.peers
            .insert("a".into(), peer("a", true, false, kvm::PROTOCOL, now));
        st.peers
            .insert("b".into(), peer("b", true, true, kvm::PROTOCOL, now));
        assert!(st.has_live_paired_peer());
    }
}

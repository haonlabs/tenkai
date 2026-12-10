// Modified for Tenkai (2026): rebrand from LOKA. Original: LOKA by Aufa Nirsad.
//! A file drag carried across the edge with the cursor. The files travel as a transfer batch while the
//! button stays held, announced first by a manifest (names + sizes). On this side a native drag starts under
//! the cursor once the held button (Drag frame / return) and the manifest are both here, in either order:
//! its files are virtual and fill in as the transfer arrives (`Growing`). Without a manifest it waits for
//! every file (batch complete) instead. Released before the drag could start: the files are saved to the
//! received folder.

use crate::network::transfer::Promised;
use std::{collections::HashMap, path::PathBuf};

use crate::platform;

#[derive(Debug, PartialEq, Clone)]
pub enum Step {
    /// start a native drag of these files now
    Start(Vec<PathBuf>),
    /// start a native drag of drag batch `.0`'s files, still arriving
    Stream(u64, Vec<Promised>),
    /// the button went up first: keep the files as a plain transfer
    Save(Vec<PathBuf>),
    Wait,
}

enum State {
    /// button held here, nothing to drag yet
    Waiting,
    /// manifest here, the cursor (and its held button) not yet
    Announced(Vec<Promised>),
    /// files here, the cursor not yet
    Ready(Vec<PathBuf>),
    /// button released before the drag could start
    Released,
    /// a streamed drag started; the files just finish landing
    Streaming,
}

#[derive(Default)]
pub struct Carry(HashMap<u64, State>);

impl Carry {
    /// The cursor arrived here with drag `batch` and its button held.
    pub fn held(&mut self, batch: u64) -> Step {
        match self.0.remove(&batch) {
            Some(State::Ready(files)) => Step::Start(files),
            Some(State::Announced(files)) => {
                self.0.insert(batch, State::Streaming);
                Step::Stream(batch, files)
            }
            _ => {
                self.0.insert(batch, State::Waiting);
                Step::Wait
            }
        }
    }

    /// Drag `batch` announced its files.
    pub fn manifest(&mut self, batch: u64, files: Vec<Promised>, button_down: bool) -> Step {
        match self.0.remove(&batch) {
            Some(State::Waiting) if button_down => {
                self.0.insert(batch, State::Streaming);
                Step::Stream(batch, files)
            }
            Some(State::Waiting | State::Released) => {
                self.0.insert(batch, State::Released);
                Step::Wait
            }
            // the files beat their own manifest: the complete path is better
            Some(s @ (State::Ready(_) | State::Streaming | State::Announced(_))) => {
                self.0.insert(batch, s);
                Step::Wait
            }
            None => {
                self.0.insert(batch, State::Announced(files));
                Step::Wait
            }
        }
    }

    /// Every file of drag `batch` arrived.
    pub fn files(&mut self, batch: u64, files: Vec<PathBuf>, button_down: bool) -> Step {
        match self.0.remove(&batch) {
            Some(State::Waiting) if button_down => Step::Start(files),
            Some(State::Waiting | State::Released) => Step::Save(files),
            Some(State::Streaming) => Step::Wait,
            Some(State::Ready(_) | State::Announced(_)) | None => {
                self.0.insert(batch, State::Ready(files));
                Step::Wait
            }
        }
    }

    /// The button is up: drags still waiting to start end up saved.
    pub fn released(&mut self) {
        for s in self.0.values_mut() {
            if matches!(s, State::Waiting) {
                *s = State::Released;
            }
        }
    }

    pub fn waiting(&self) -> bool {
        self.0.values().any(|s| matches!(s, State::Waiting))
    }
}

/// Start a native drag of `files` (drag `batch`, still arriving) under the cursor.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn stream_drag(
    window: &dyn platform::OverlayWindow,
    batch: u64,
    files: Vec<Promised>,
) -> Result<(), String> {
    platform::drag_start(window, batch, files)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn stream_drag(
    _: &dyn platform::OverlayWindow,
    _: u64,
    _: Vec<Promised>,
) -> Result<(), String> {
    Err("streamed drags need Windows or macOS".into())
}

/// Start a native drag of complete files in `files`.
#[cfg(target_os = "windows")]
pub fn start_files(
    window: &dyn platform::OverlayWindow,
    files: Vec<PathBuf>,
) -> Result<(), String> {
    platform::drag_start_files(window, files)
}

/// Start a native drag of complete files in `files` (the same file promises a streamed drag uses).
#[cfg(target_os = "macos")]
pub fn start_files(
    window: &dyn platform::OverlayWindow,
    files: Vec<PathBuf>,
) -> Result<(), String> {
    platform::drag_start(window, 0, promised(&files))
}

/// The complete files of `files` as promises; a folder's tree is walked, its root kept in the name.
#[cfg(target_os = "macos")]
fn promised(files: &[PathBuf]) -> Vec<Promised> {
    crate::network::transfer::expand(files)
        .into_iter()
        .filter_map(|(path, name)| {
            let size = std::fs::metadata(&path).ok()?.len();
            Some(Promised { name, path, size })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_starts_whichever_comes_last_and_saves_after_an_early_release() {
        let f = || vec![PathBuf::from("a.txt")];
        let m = || {
            vec![Promised {
                name: "a.txt".into(),
                path: PathBuf::from("a.txt"),
                size: 1,
            }]
        };
        let mut c = Carry::default();
        // manifest first, then the held cursor: the drag starts before any file arrived
        assert_eq!(c.manifest(1, m(), false), Step::Wait);
        assert_eq!(c.held(1), Step::Stream(1, m()));
        assert!(!c.waiting());
        assert_eq!(
            c.files(1, f(), true),
            Step::Wait,
            "a streamed drag is already running"
        );
        // held cursor first, then the manifest with the button still down
        assert_eq!(c.held(2), Step::Wait);
        assert!(c.waiting());
        assert_eq!(c.manifest(2, m(), true), Step::Stream(2, m()));
        assert_eq!(c.files(2, f(), false), Step::Wait);
        // released before the manifest came: the files are saved once complete
        assert_eq!(c.held(3), Step::Wait);
        c.released();
        assert!(!c.waiting());
        assert_eq!(c.manifest(3, m(), false), Step::Wait);
        assert_eq!(c.files(3, f(), false), Step::Save(f()));
        // tiny files beat the cursor (and the manifest): the complete files are dragged
        assert_eq!(c.files(4, f(), false), Step::Wait);
        assert_eq!(c.manifest(4, m(), false), Step::Wait);
        assert_eq!(c.held(4), Step::Start(f()));
        // no manifest (older sender): wait for the files with the button held
        assert_eq!(c.held(5), Step::Wait);
        assert_eq!(c.files(5, f(), true), Step::Start(f()));
        assert!(c.0.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn complete_files_become_promises_under_their_folder() {
        let root = std::env::temp_dir().join(format!("tenkai-carry-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("Photos/trip")).unwrap();
        std::fs::write(root.join("Photos/trip/a.jpg"), b"abcd").unwrap();
        let got = promised(&[root.join("Photos")]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].name, "Photos/trip/a.jpg");
        assert_eq!(got[0].size, 4);
        let _ = std::fs::remove_dir_all(&root);
    }
}

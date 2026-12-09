<!-- Modified for Tenkai (2026): added change log for the fork. Original: LOKA by Aufa Nirsad. -->

# Changes in Tenkai

Tenkai is a modified version of [LOKA](https://github.com/fanrsd/LOKA) 0.9.9 by Aufa Nirsad (commit `8aeaeb6`).
Files changed by Tenkai carry a "Modified for Tenkai (2026)" header, except JSON files (which cannot hold
comments) and generated lock files.

## P0 — Rebrand and setup

- Renamed the app and binary from LOKA to **Tenkai**: `tauri.conf.json`, `Cargo.toml`, `main.rs`,
  `package.json`, `index.html`, window titles and user-facing strings in `src/*.tsx` and `src-tauri/src/*.rs`.
- New bundle id `dev.tenkai.app` (fresh data folder; pair again): `tauri.conf.json`, `notify.rs`,
  `headless.rs`, Android `build.gradle.kts` / `AndroidManifest.xml` / Kotlin package.
- Windows lock-screen service and Send To entry renamed: `TenkaiSecureInput`, `Tenkai Secure Input\tenkai.exe`,
  `tenkai-secure-*`, `Tenkai.lnk` (`platform/lockscreen.rs`, `lib.rs`).
- Android plugin renamed from `loka` to `tenkai` (`build.rs`, `capabilities/default.json`, `lib.rs`,
  `gen/android`, `src/Control.tsx`).
- Runtime file names and local keys renamed: journal `tenkai.log`, temp prefixes, localStorage keys,
  Linux udev file names, CSS `tenkai-range` class.
- **Auto-update disabled**: removed the updater endpoint and signing key from `tauri.conf.json`, removed
  `tauri-plugin-updater` from `Cargo.toml`/`Cargo.lock`, stubbed `update.rs`, and removed the GitHub releases
  feed from `src/About.tsx`.
- Kept LOKA network protocol identifiers unchanged for interoperability: ALPN `loka/2`, certificate name
  `loka`, UDP 53318, and the wire format (`network/secure.rs` documents why).
- Notices and docs: appended a Tenkai section to `NOTICE`; rewrote `README.md` and `README.id.md` with credit;
  updated `CONTRIBUTING.md`; added this file.
- Removed the upstream website and release tooling: deleted `docs/CNAME` and `docs/index.html`, deleted
  `scripts/release.mjs`, and retargeted `codemagic.yaml` to build an unsigned universal `.app`/`.dmg` only.
- Not touched in this piece: network protocol logic, `platform/windows.rs` logic (except comments),
  `kvm.rs` scroll code, and `platform/macos.rs` logic (string edits only).

## P5 — Windows drag hang and hidden cursors

- App-level heartbeat (wire-compatible, no new frame tag): the driven app sends `Lock { on: false }` on its
  1 s tick and the driver gives its cursor and input back after 3 s without any frame, even when QUIC
  keep-alives still answer. Both computers need this build (an older driven app sends no heartbeat):
  `kvm.rs` (`peer_silent`, `HEARTBEAT_TIMEOUT`, `send_session`, `session`, tests).
- Mac cursor restore: after a driving session, `release()` shows the cursor until `CGCursorIsVisible()`
  agrees (capped) and logs `capture stopped, cursor visible: …`; the 2 s watchdog re-shows a hidden cursor
  while at home: `platform/macos.rs`, `lib.rs`.
- No tokio task waits on the main thread any more: tray refresh, click-through changes and overlay hiding are
  posted with `run_on_main_thread`; the watchdog queries monitors on a bounded `spawn_blocking` (one in
  flight) instead of stalling its loop; `report()` reads window geometry before taking the app state lock:
  `lib.rs`.
- Windows virtual drag moved off the tao main thread: both the streamed and complete-file drags run on their
  own STA thread with a tiny hidden owner window, a custom `IDropSource` that cancels when the driven session
  is gone (after a short grace) and a 60 s ceiling, and an up-to-30 s pump for Explorer's async copy. Session
  end lifts any injected button, restores the cursor scheme and wakes a still-running OLE loop:
  `platform/vdrag_windows.rs`, `carry.rs`, `lib.rs`, `platform/windows.rs`; `Cargo.toml` gains
  `Win32_System_SystemServices`.
- Windows hang watchdog: a plain `std::thread` pings the main thread and the tokio runtime (10 s limit each).
  On failure it appends `HANG: main` / `HANG: runtime` to `logs/hang.log` (independent of the normal logger),
  restores cursors and lifts buttons, launches a fresh Tenkai after this process exits, and exits: `lib.rs`,
  `platform/windows.rs`.
- Verified on the Mac with `cargo test --lib` (57 passed); `cargo check --target x86_64-pc-windows-msvc`
  type-checks the Windows code too, with the native C/resource steps stubbed because this Mac has no Windows
  SDK. Runtime behaviour of the Windows drag and watchdog is unverified here.

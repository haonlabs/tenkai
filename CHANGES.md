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

## P2 — Windows dual-monitor cursor

- **Root cause A:** Windows injection now moves the cursor with `SetCursorPos` in physical pixels (the same space
  as tao's monitor rects and `GetCursorPos`) plus one tagged zero relative `SendInput` hover, instead of absolute
  virtual-desktop `SendInput`, which landed short on mixed-DPI multi-monitor desktops. The process is made
  per-monitor-v2 DPI aware before the first monitor query, and the first move of each driven session journals
  where Windows actually put the cursor: `platform/windows.rs`, `platform/mod.rs`, `lib.rs` (`platform::init()`
  at the top of `run()`), `Cargo.toml` (`Win32_UI_HiDpi`).
- **Root cause B:** on a screen change, a portal whose segment now sits on the border between two monitors is
  moved off it (to the outer edge, or wherever `fit` has room) and journaled. Unit test
  `portal_moves_off_an_edge_shared_with_a_new_screen`: `platform/mod.rs`, `lib.rs` screen-change handler.
- **Hot-plug during a driven session:** the receiving side re-reads its screens every session beat and follows
  the new bounding box (`kvm.rs` `Receiver::resize`), and the "way back" band follows the live screens too
  (`lib.rs`), so a session that started before monitor 2 was plugged in can enter it and return.
- **Needs real hardware:** a Mac and a two-monitor Windows PC (ideally mixed scaling) to confirm the fix.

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

## P1 — Mac Retina edge and slow trackpad (upstream PRs #3 and #4, by albarmuzaqi)

Cherry-picked from LOKA pull request heads (authorship kept, original commits `4d5ad76` and `baf6b7f`):

- **Retina right edge never crosses** (PR #3): `Portal::sample` now treats up to 1 px past the last pixel as
  the edge, and macOS `scale_at` looks a point inward when the cursor sits exactly on a display's right/bottom
  bound. New test `retina_cursor_a_fraction_past_the_last_pixel_is_on_the_edge`.
  Files: `platform/mod.rs`, `platform/macos.rs`.
- **Slow trackpad strokes don't move the other cursor** (PR #4): `tap_callback` reads the double motion
  deltas and carries the sub-point remainder in `MOTION`, which `release()` resets. File: `platform/macos.rs`.
- No protocol change.

## P2 — Tenkai identity: app icon and tray icon (direction A "Lingkar")

The chosen visual direction is C "Cakrawala"; its logo was swapped for A's expanding rings, drawn in C's
night-and-amber palette (original artwork, no LOKA or anime assets).

- New `src-tauri/icons/source.svg`; `npx tauri icon` regenerated `32x32`, `64x64`, `128x128`,
  `128x128@2x`, `icon.png`, `icon.icns`, `icon.ico`, the Windows `Square*Logo`/`StoreLogo` images and the
  Android mipmaps in `icons/android`, copied into `gen/android`'s `res/mipmap-*` too.
- Android adaptive icon background is `#070A12` (night); `ic_launcher_round.xml` now matches `ic_launcher.xml`
  and the old `@color/ic_launcher_bg` (`#0B0D16`) is gone.
- New tray sources and files: `tray.svg` → `tray.png` (18 px) / `tray@2x.png` (36 px) and
  `tray-active.svg` → the same pair, black + alpha for macOS templates; `tray-win.svg` /
  `tray-win-active.svg` → `tray.ico` / `tray-active.ico` (16–256 px) for Windows.
- `setup_tray` now loads those instead of `default_window_icon`, with `icon_as_template(true)` on macOS;
  `refresh_tray` swaps to the active glyph while this computer drives another one (the tracker calls it when
  a crossing starts or ends). `Cargo.toml`: enabled tauri's `image-ico` feature to decode the `.ico` at runtime.


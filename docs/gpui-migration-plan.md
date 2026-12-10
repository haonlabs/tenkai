# Tenkai: move from Tauri 2 + React 19 to pure Rust + GPUI

Status: executed. The switch-over release 0.10.0 shipped this plan; the document is kept as
the migration record. Written 2026-12-10 against `main` at `5f98e5b` (0.9.12).

## 0. Summary

- **What changes:** the ~4.2k-line React/TS UI in `src/` and every Tauri dependency go away. The app becomes a Cargo workspace with two crates:
  - `tenkai-core`: the existing logic, moved and decoupled from Tauri.
  - `tenkai-app`: a GPUI binary with the windows, tray, updater and every screen.
- **What stays:** most of the ~13k lines of Rust (KVM, networking on UDP 53318, pairing and TLS, transfers, the platform input engines and the data-folder migration) moves into `tenkai-core` unchanged, apart from its seams to Tauri.
- **Targets:** macOS (arm64) and Windows (x64). Android, the `--sim-mobile` simulator, and the Linux desktop and `--headless` code are removed (see §8, risk 1 on Linux).
- **GPUI:** `gpui = "=0.3.0"` from crates.io. Apache-2.0, published on 2026-12-09 from the new standalone `zed-industries/gpui` repo. Zed ships the same code on macOS (Metal) and Windows (DirectX 11 + DirectWrite).
- **Terminal:** `alacritty_terminal` 0.26 (Apache-2.0) plus a small GPUI view of our own. Zed's `terminal` and `terminal_view` crates are **GPL-3.0-or-later**, so do not copy from them (§3).
- **Keeping `main` shippable:** the new crates are built next to `src-tauri`. Tauri keeps shipping 0.9.x from the same `tenkai-core` until the GPUI app reaches parity. Then one switch-over release updates every 0.9.x install through the existing signed `latest.json` feed.
- **LOKA:** the fork wording goes and LOKA gets one credits line at the end of the READMEs. **The `NOTICE` file must stay for as long as any LOKA-derived code remains**, which after the GPUI migration means about 9.3k lines in 21 Rust files. Deleting `NOTICE` needs an extra clean-room phase (Phase 5, §6). The Oka mascot itself is already gone from the artwork. Only its mood vocabulary and some text references are left, and piece L1 removes them.

---

## 1. Target architecture

### 1.1 Workspace layout

```
Cargo.toml                      # [workspace] members = crates/*, src-tauri (until switch-over)
crates/
  tenkai-core/                  # no GPUI, no Tauri; unit tests run headless on both OSes
    src/lib.rs                  # Core: owns the tokio runtime, state, and an Event sender
    src/api/                    # what used to be #[tauri::command]s, split by domain (from lib.rs)
      device.rs  pairing.rs  portals.rs  session.rs  transfers.rs  remote.rs  checks.rs
    src/event.rs                # enum Event { Device, Peer, Paired, PairCode, PairRequest, …, Transfer, Update }
    src/kvm.rs  src/settings.rs  src/journal.rs  src/clip.rs  src/carry.rs
    src/shell.rs  src/share.rs  src/audio.rs  src/notify.rs
    src/network/{discovery,secure,telemetry,transfer}.rs
    src/platform/{mod,macos,windows,lockscreen,vdrag_macos,vdrag_windows}.rs
  tenkai-app/                   # GPUI binary "Tenkai"
    src/main.rs                 # Application::new().run(): single instance, tray, windows, hotkey
    src/state.rs                # Entity<AppState> mirrors Core events; actions call Core
    src/theme.rs  src/fonts.rs  src/sound.rs
    src/ui/                     # small widget kit: button, toggle, slider, text_input, disclosure, modal, progress, badge
    src/views/                  # one file per screen (see §4)
    src/windows/{main,overlay}.rs
    src/tray.rs  src/instance.rs  src/hotkey.rs  src/autostart.rs  src/updater.rs  src/notify.rs
    assets/{fonts,icons,mascot}/
    Cargo.toml                  # [package.metadata.packager]: .app/.dmg, NSIS .exe, updater .tar.gz/.sig
src-tauri/                      # unchanged UI host until switch-over; depends on tenkai-core
```

Why two crates and not more: `tenkai-core` has to build without GPUI, so the Tauri app can share it during the transition and its tests run fast in CI. Further splits can wait until something needs them.

### 1.2 Core modules: kept, adapted, removed

| Module (today, `src-tauri/src/`) | Lines | Fate |
|---|---|---|
| `kvm.rs` | 2280 | **Kept as-is.** Two `prepare_overlay(&tauri::WebviewWindow)` test stubs change signature (C3). |
| `network/discovery.rs`, `secure.rs`, `telemetry.rs`, `transfer.rs`, `mod.rs` | 1351 | **Kept as-is** (no Tauri use today). |
| `settings.rs`, `journal.rs` | 525 | **Kept.** `settings.rs` gains `look` (accent) and `sound` fields, which today live in WebView `localStorage`. The data dir becomes `dirs::data_dir()/id.haonlabs.tenkai`, the same folder Tauri's `app_data_dir()` uses. |
| `platform/mod.rs`, `macos.rs`, `windows.rs`, `lockscreen.rs` | 2536 | **Kept.** `prepare_overlay` and `set_click_through` take a `raw_window_handle::WindowHandle` instead of `tauri::WebviewWindow` (C3). `screens()` stops using `app.available_monitors()` and lists monitors natively. |
| `platform/vdrag_macos.rs`, `vdrag_windows.rs`, `carry.rs` | 995 | **Kept.** Same raw-handle change. Starting a macOS drag needs the current `NSEvent`, which the A0 spike checks. |
| `clip.rs`, `notify.rs`, `audio.rs`, `share.rs`, `shell.rs` | 1621 | **Adapted.** `tauri::async_runtime` becomes the Core's tokio handle, `app.emit` becomes `Event`, and `#[tauri::command]` becomes a `Core` method. `shell.rs` drops `tauri::ipc::Channel`: terminal bytes go straight to the in-process terminal model. `notify.rs` switches from `tauri-plugin-notification` to the app-side notifier. |
| `lib.rs` | 2716 | **Split.** The domain logic (sessions, `track()`, pairing, portals, peers, checks, troubleshoot) moves to `tenkai-core/src/api/*`. The Tauri glue (Builder, plugins, `generate_handler!`, `setup_tray`, `tray_menu`, `refresh_tray`, `open_overlay`, `on_window_event`) is rewritten in `tenkai-app`. |
| `update.rs` | 42 | **Replaced** by `tenkai-app/src/updater.rs`. |
| `main.rs` | 7 | **Replaced** by `tenkai-app/src/main.rs`. |
| `platform/android.rs`, `sim.rs`, `gen/android/`, `icons/android/` | n/a | **Removed** (P1). |
| `platform/linux.rs`, `headless.rs` | 816 | **Removed** (P1, macOS and Windows only). |

### 1.3 Tauri pieces and their replacements

| Tauri today | Replacement | Note |
|---|---|---|
| `#[tauri::command]` + `invoke` (29 commands) | Methods on `Core` (`Arc<Core>`), called from GPUI actions through `cx.background_spawn` or the Core runtime | No serialization layer. |
| `app.emit` / `emit_to` (about 20 event names) | `tenkai_core::Event` on an `async_channel`. The app drains it in one `cx.spawn` loop and updates `Entity<AppState>` with `cx.notify()` | One fan-out point; views `observe` the state. |
| `State<…>` / `app.manage` | Fields on `Core`; `AppState` as a GPUI `Global`/`Entity` | |
| `tauri::async_runtime` | A tokio multi-thread runtime owned by `Core` | GPUI's executor is used only for UI tasks. |
| Main window: transparent, `decorations: false` (Windows) and overlay title bar (macOS) | `WindowOptions { titlebar: Some(TitlebarOptions { appears_transparent: true, traffic_light_position, .. }), window_background: WindowBackgroundAppearance::Transparent, window_decorations: Client (Windows) }` with a custom title bar | Windows caption buttons use `WindowControlArea::{Drag, Min, Max, Close}`, so Snap Layouts keep working. |
| Overlay windows (`edge-overlay`, `portal-<fp>`: transparent, always on top, no taskbar entry, not focused, click-through) | `WindowKind::PopUp`, `focus: false`, `show: false` until placed, transparent background. Click-through and "no taskbar" go through the existing native code in `platform/*` on the raw handle | Spike A0 proves this on both OSes, including a second monitor with a different DPI on Windows. |
| `DragDropEvent` on overlays | GPUI `on_drop::<ExternalPaths>` and `on_drag_move` | |
| `tauri-plugin-dialog` (`open`, folder picker) | GPUI's own `cx.prompt_for_paths(PathPromptOptions { files, directories, multiple })` | Built in, so no `rfd`. |
| `@tauri-apps/api/menu` context menu (Home device rows) | `muda::ContextMenu` shown on the window's raw handle (native menu) | `muda` already comes with `tray-icon`. |
| Tray (`TrayIconBuilder`, template icon on macOS, `.ico` on Windows) | `tray-icon` 0.28 + `muda`, the crates Tauri itself wraps. Created inside `app.run`; events forwarded into GPUI through a channel | Existing tray PNG and ICO assets carry over. Keep the macOS lifecycle: Cmd+Q, Dock Quit and closing the window hide to the tray (`Accessory`, no Dock icon) and stay running; only the tray's Quit exits. |
| `tauri-plugin-global-shortcut` (Ctrl+Alt+V) | `global-hotkey` 0.11 (the crate the plugin wraps) | |
| `tauri-plugin-single-instance` (second launch passes Send To files) | `instance.rs`: a named pipe on Windows (`windows-sys` `Win32_System_Pipes` is already enabled) and a Unix socket in the data dir on macOS. On macOS, Finder "Open With" files also arrive through GPUI `on_open_urls` (`file://` URLs) | About 80 lines; the `single-instance` crate cannot pass arguments along. |
| `tauri-plugin-autostart` (`--autostart`) | `auto-launch` 0.6 (the crate the plugin wraps), same app name and arguments, so existing login items keep working | Check that the macOS launcher mode matches what the plugin wrote. |
| `tauri-plugin-notification` | `notify-rust` on macOS. On Windows, the WinRT toast code already in `notify.rs` (`windows` `UI_Notifications`), with the AUMID set by the installer | |
| `tauri-plugin-updater` (minisign `latest.json`) | `updater.rs`: `ureq` fetch, `minisign-verify` against the **same public key**, then install: macOS swaps the `.app` from `.app.tar.gz` and relaunches; Windows runs the NSIS `setup.exe /P /R` (passive, as today) | Same feed format, so 0.9.x installs update straight into the GPUI build (§5.3). |
| `open_url` / `reveal` | `cx.open_url`, `cx.reveal_path` (built into GPUI) | |
| `tauri.conf.json` bundling | `cargo-packager` (`[package.metadata.packager]`): `.app` + `.dmg` on macOS, NSIS (+ MSI if kept) on Windows | It reuses Tauri's NSIS template lineage, which keeps the install dir and uninstall key compatible (checked in R2). |
| `macOSPrivateApi` (transparent window) | Not needed: GPUI's transparent background uses public API | |
| WebView2 runtime (Windows) | Gone | Smaller install, no Edge dependency. |

### 1.4 GPUI pin and platform status

- **Pin:** `gpui = "=0.3.0"` (crates.io, Apache-2.0, repo `zed-industries/gpui`, published 2026-12-09). Exact pin plus a committed `Cargo.lock`. Upgrades are deliberate, one piece each.
  - **Fallback:** if 0.3.0 is broken on one OS, pin `gpui = { git = "https://github.com/zed-industries/gpui", rev = "<sha>" }`.
- **Do not use `gpui-component` (0.13):** it depends on its own fork (`gpui-pre =0.3.16`), not the official `gpui`, and two GPUI copies cannot be mixed. Tenkai needs about 8 simple widgets (§4.2), so write them.
- **Windows:** GPUI's Windows backend (DirectX 11, DirectWrite, DirectComposition for transparency) is what Zed has shipped on Windows since 2025. Spike A0 must confirm three things on the user's two-monitor, mixed-DPI PC:
  - Transparent PopUp windows on the second monitor.
  - Click-through.
  - The mapping between physical pixels (KVM space) and GPUI logical pixels.
- **macOS:** Metal. Minimum macOS follows GPUI (10.15+); Tenkai ships arm64 only, as today.
- **Fonts:**
  - Display face: Outfit (OFL-1.1). Embed static TTFs (Regular, Medium, SemiBold) from `assets/fonts` with `cx.text_system().add_fonts(...)`. Do not rely on GPUI picking weights from the variable font.
  - Body text: the system face (`.SystemUIFont` on macOS; `Segoe UI Variable Text`, falling back to `Segoe UI`, on Windows).
  - Windows caption glyphs become SVG icons, so no dependency on Segoe Fluent Icons.
- **Theming:**
  - `theme.rs` ports the CSS tokens in `src/index.css` (`--tk-*`, light and dark) to a `Theme` global.
  - Appearance follows `window.appearance()` and `observe_window_appearance`.
  - The accent comes from `settings.look` and live-updates every window, replacing the `look` event.
  - Click sound: `sound.rs` synthesizes the same 1.6→0.9 kHz blip with `cpal` (already a dependency), and the `Button` widget calls it.

---

## 2. Data, identity and continuity

- **Data folder:** the same folder, `~/Library/Application Support/id.haonlabs.tenkai` on macOS and `%APPDATA%\id.haonlabs.tenkai` on Windows. Pairings, `identity.key`, settings and the journal survive untouched.
- **`migrate_data_dir`:** the `dev.tenkai.app` migration in `settings.rs` stays.
- **WebView leftovers:** add a one-time cleanup of `~/Library/WebKit/id.haonlabs.tenkai`, `~/Library/Caches/id.haonlabs.tenkai` and `%LOCALAPPDATA%\id.haonlabs.tenkai\EBWebView`.
- **`localStorage` values** (`tenkai.look`, `tenkai.sound`) are lost on the switch and fall back to defaults. Note it in CHANGES. Reading WebKit's or WebView2's storage files is not worth the code.
- **macOS permissions:** today's build is ad-hoc signed (`signingIdentity: "-"`), so macOS ties the Accessibility and Input Monitoring grants to the exact binary. Users re-grant after the switch, as after every update today. A Developer ID signature fixes this for every later update (question Q4).
- **UDP 53318:** unchanged unless Q3 picks a new protocol.

---

## 3. Terminal: alacritty_terminal + a GPUI view

- **Today:**
  - `Terminal.tsx` puts xterm.js into the page.
  - `term_open` dials the paired device's shell service over the pinned TLS link.
  - Bytes stream back through `tauri::ipc::Channel`.
  - The PTY runs on the **remote** device (`portable-pty` in `shell.rs`).
- **New:** `tenkai-app/src/views/terminal.rs` + `terminal/model.rs`:
  - The model holds an `alacritty_terminal::Term<Listener>` and a `vte::ansi::Processor`. Network bytes from the `shell.rs` client go to `processor.advance(&mut term, bytes)`, followed by `cx.notify()`. No alacritty PTY or event loop is needed, because the PTY is remote.
  - The view draws the grid with one `ShapedLine` per row: cell background quads, cursor, selection, and bold/italic/underline/inverse/256-colour/truecolour.
  - Resize: measure the cell size from the monospace font, then `term.resize` and `term_resize(cols, rows)`.
  - Input: keys become bytes through a small mapping table (xterm sequences, app-cursor mode, Alt as Esc prefix), plus bracketed paste, copy of the selection, scrollback with the wheel, and mouse reporting only if the remote app asks for it.
  - Esc goes to the shell; only the Close button ends the session (today's behaviour).
- **Licences:**

| Source | Licence | Use |
|---|---|---|
| `alacritty_terminal` (crates.io 0.26) | Apache-2.0 | Dependency. |
| `alacritty` app (key bindings → escape sequences, renderer ideas) | Apache-2.0 | May be read and adapted; keep its copyright line in any file that copies code. |
| `gpui-terminal` 0.1.0 (third-party; alacritty_terminal + gpui 0.2) | MIT OR Apache-2.0 | May be copied and adapted (needs porting to gpui 0.3); keep its notice in copied files. |
| `gpui` crate and its examples (e.g. the `input` text-field example) | Apache-2.0 | May be copied; keep its notice. |
| Zed `crates/terminal`, `crates/terminal_view` | **GPL-3.0-or-later** | **Do not copy, translate or paste from these.** Copying would make the Tenkai binary GPL. Executors must not open them while writing T1, so the code cannot be accused of copying. |
| Zed `crates/ui`, `theme`, `editor`, `workspace` and most other Zed crates | **GPL-3.0-or-later** (some AGPL) | Same rule: do not copy. |

- **Third-party notices:** every MIT or Apache dependency (and OFL for Outfit) needs its licence text shipped with the binaries. Add `cargo-about` to generate `THIRD-PARTY-LICENSES.html` into the bundle, with an "Open source licences" link in About.
  - This is separate from LOKA's `NOTICE`. It stays even after Phase 5, and today's Tauri build is missing it too.

---

## 4. Screen-by-screen inventory: React → GPUI

`src/` today has 23 files and 4,397 lines (4,216 TS/TSX + 181 CSS). The GPUI views go under `crates/tenkai-app/src/views/`.

| React file | Lines | What it is | GPUI replacement | Piece |
|---|---|---|---|---|
| `main.tsx` | 67 | Picks the view by window label (main, overlay band, `portal-*`, `mobile-view`, phone); suppresses browser keys and the context menu | `main.rs` + `windows/main.rs` + `windows/overlay.rs`: each window is opened with its own root view. The phone and simulator routes are removed; key suppression is not needed | A0, S6 |
| `TitleBar.tsx` | 96 | Drag area, double-click to maximize, click-sound toggle, Windows caption buttons; macOS keeps traffic lights | `views/title_bar.rs`: `WindowControlArea` regions, sound toggle, SVG caption glyphs | S1 |
| `Home.tsx` | 569 | Three areas: nearby devices with status labels, actions (native context menu), merged connection check, add-by-IP disclosure; hosts About, Calibrate, ClipHistory, Outbox, Pointer, Remote, Sharing, Transfers, UpdatePrompt | `views/home.rs` (layout, sections, navigation) + `views/devices.rs` (device rows, `muda` context menu) + `views/add_host.rs` | S2 |
| `Face.tsx` | 217 | Lingkar rings (this computer), Cakrawala device mark (other devices), mood → status dot + word; derived from Oka's mood API | `views/mark.rs`: the same two marks drawn with GPUI paths, quads and SVG, plus a `Mascot` slot (§6.4) | S3 + L1 |
| `Pairing.tsx` | 228 | `PairPrompt` (6-digit code, accept/decline), `StateBadge`, `StateNote`, `ConnectionCheck`, `Troubleshoot` steps | `views/pairing.rs` (modal sheet + badge + note) + `views/checks.rs` | S4 |
| `Calibrate.tsx` + `calibration.ts` | 493 + 112 | Desk map: this computer's screens, devices dragged to an edge with snapping, keyboard placement, free spans | `views/calibrate.rs`: canvas with GPUI drag (`on_drag`, `on_drop`), snapping. Uses `platform::free_spans` and `fit` from core instead of the TS copies | S5 |
| `BezelPortal.tsx` | 273 | Overlay canvas: edge glow in the accent colour, transfer pulse, blocked-reason pill rotated on side edges | `views/portal.rs`: gradient quads and box-shadow glow. GPUI has no text rotation, so on side edges the reason shows as a small horizontal PopUp next to the band (§8, risk 4) | S6 |
| `Transfers.tsx` | 119 | Downloads-style stack: progress, speed, time left, cancel, reveal | `views/transfers.rs` | S7 |
| `Sharing.tsx` | 90 | Toggles for what paired devices may open, received-files folder picker | `views/sharing.rs` (`prompt_for_paths` for the folder) | S8 |
| `Pointer.tsx` | 122 | Scroll speed (0.25–4×, log slider), cursor preferences | `views/pointer.rs` (`Slider` widget) | S8 |
| `Outbox.tsx` | 62 | Files from Send To / Open With: pick the paired device | `views/outbox.rs` (modal) | S9 |
| `ClipHistory.tsx` | 62 | Recent clipboard items; click to copy again | `views/clip_history.rs` | S9 |
| `Remote.tsx` | 98 | Per-device remote features: open share (WebDAV), terminal, listen, mic, notification mirroring, with "stopped" events | `views/remote.rs` | S10 |
| `Terminal.tsx` | 97 | xterm.js full-window shell | `views/terminal.rs` (§3) | T1 |
| `About.tsx` | 318 | Version, release notes from GitHub, permission fixes (firewall, Accessibility, lock screen), diagnostics copy, links ("Based on LOKA") | `views/about.rs`; the GitHub releases fetch moves to Rust (`ureq`); the LOKA link becomes the credits line plus "Open source licences" | S11 |
| `UpdatePrompt.tsx` | 112 | "A newer Tenkai": notes, install with progress, or open the download page | `views/update_prompt.rs` | S11 |
| `look.ts` | 25 | Accent colour in `localStorage` + `look` event | `theme.rs` + `settings.look` | A1 |
| `sound.ts` | 38 | Synthesized click on every press | `sound.rs` (`cpal`) + `Button` | A1 |
| `index.css` | 181 | Tailwind 4 + `--tk-*` tokens, light and dark | `theme.rs` | A1 |
| `Mobile.tsx` | 622 | Android phone app | **Removed** | P1 |
| `Control.tsx` | 301 | Android Wireless-debugging wizard | **Removed** | P1 |
| `PhoneView.tsx` | 94 | Simulator phone window | **Removed** | P1 |
| `vite-env.d.ts` | 1 | | **Removed** | X2 |

### 4.2 Widget kit (A1)

Each widget is small and written for Tenkai:

- `Button` (with the click tick)
- `Toggle` (switch with label and hint)
- `Slider`
- `TextInput` (adapted from gpui's Apache-2.0 `input` example: caret, selection, IME through `EntityInputHandler`, paste)
- `Disclosure`
- `Modal`/`Sheet`
- `ProgressBar`
- `Badge`
- `Section` (labelled rule)

Scrolling lists use `div().overflow_y_scroll()`, or `uniform_list` for clip history and transfers.

---

## 5. Migration strategy

### 5.1 Keep `main` shippable

1. **Prep (P1, P2, L1):** removals and doc changes on the Tauri app. It still ships.
2. **Core extraction (C1–C3):** the Tauri app now runs on `tenkai-core`. It can release (a 0.9.13) to prove the extracted core in the field. Behaviour is unchanged.
3. **GPUI app (A*, S*, T1, I*, U1):** built and tested in CI, not released. Developers run `cargo run -p tenkai-app` side by side with the installed Tauri app. Only one can own UDP 53318 at a time, so quit the other first.
4. **Parity QA (X1)** on the user's Mac and two-monitor Windows PC.
5. **Switch-over (X2):** the release workflow builds `tenkai-app`; `src/`, `src-tauri/`, npm, Vite and Tailwind are deleted. The release is 0.10.0.
6. **Optional Phase 5 (N*):** clean-room rewrites so `NOTICE` can go (§6).

### 5.2 CI (`.github/workflows/ci.yml`)

- **During the transition:** matrix `macos-latest`, `windows-latest`:
  - `cargo fmt --check`.
  - `cargo clippy --workspace -- -D warnings`.
  - `cargo test -p tenkai-core`.
  - `cargo build -p tenkai-app --release`.
  - The existing Tauri build job keeps running.
- **After X2:** the npm and Tauri steps go.
- **Workspace cache:** `Swatinem/rust-cache` with `workspaces: .`.
- **Optional:** upload an unsigned `tenkai-app` artifact per OS, so the Windows build can be tried without a release.

### 5.3 Release (`.github/workflows/release.yml`) and the update bridge

- **Version check:** after X2 it reads only the workspace `Cargo.toml` (no `tauri.conf.json` or `package.json`).
- **Build:** `cargo packager --release -p tenkai-app` per OS. It writes:
  - macOS: `Tenkai.app`, `Tenkai_<v>_aarch64.dmg` and `Tenkai.app.tar.gz` + `.sig`.
  - Windows: `Tenkai_<v>_x64-setup.exe` + `.sig` (NSIS), and the `.msi` (kept by default).
- **Signing:** `.sig` files use **the same minisign key** (`TAURI_SIGNING_PRIVATE_KEY`, kept under that name or renamed).
- **`latest.json`:** unchanged format (`darwin-aarch64`, `windows-x86_64`), so **every installed 0.9.x Tauri app finds 0.10.0 and installs it itself**:
  - macOS: the Tauri updater replaces the `.app` bundle with the tarball's `Tenkai.app`.
  - Windows: it runs the NSIS installer in passive mode.
  - R2 must prove the NSIS installer from `cargo-packager` uses the same install dir (`%LOCALAPPDATA%\Tenkai`), product name and uninstall registry key as Tauri's. Otherwise users end up with two Tenkai entries.
  - Test: an installed 0.9.12 pointed at a local `latest.json` (a debug build of 0.9.12 with the endpoint overridden).
- **Release notes:** the `CHANGES.md` section extraction stays as it is.
- **macOS signing and notarization** (R3, if Q4 = Developer ID):
  - Secrets in the `release` environment: `APPLE_CERTIFICATE` (p12, base64), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER`, `APPLE_API_KEY` (App Store Connect key for `notarytool`).
  - Steps: import the cert into a temporary keychain, then `codesign --options runtime --timestamp --entitlements entitlements.plist` on the `.app` (entitlement: `com.apple.security.device.audio-input`).
  - Then `xcrun notarytool submit --wait`, `xcrun stapler staple` on the `.app` and the `.dmg`, and only then create and sign the `.app.tar.gz`.
  - Carry over today's `Info.plist` keys: `NSLocalNetworkUsageDescription`, `NSMicrophoneUsageDescription`, `NSAudioCaptureUsageDescription`, `CFBundleDocumentTypes` (Open With).
- **Windows signing** (R4, if Q5 says so): Azure Artifact Signing (`azure/artifact-signing-action`) on the `.exe`, the installer and the `.msi`, before minisign. Without it, SmartScreen warnings stay as they are today.
- **`codemagic.yaml`:** delete it. It builds only a universal macOS dmg, its header says Tenkai "has no in-app updater" (out of date since 0.9.10), and `release.yml` already builds macOS. It has no mobile steps to remove.

---

## 6. LOKA: credits, Apache-2.0 obligations, Oka, and what blocks deleting NOTICE

> ⚠️ **Not legal advice.** This reads Apache-2.0 §4 the way it is usually applied. If NOTICE deletion matters commercially, have a lawyer confirm the Phase 5 approach.

### 6.1 Fork point

The LOKA 0.9.9 commit in this repo is **`ac70a8b`** ("chore: 0.9.9", Aufa Nirsad, 2026-11-02). Older docs cited the upstream 0.9.9 hash, which does not exist here. Commits after the fork are by Afiv Dicky Efendy, except `3a2250b` and `9439210` by "Bar" (albarmuzaqi, LOKA PRs #3 and #4). The audit below uses `git blame -w -M -C` on HEAD, counting lines by author: LOKA lines are those by Aufa Nirsad, Digilunar (LOKA PR #2) and Bar.

### 6.2 What Apache-2.0 requires while LOKA code remains

- **§4(a):** ship the Apache licence (`LICENSE`). Tenkai is Apache-2.0 anyway, so it stays regardless.
- **§4(b):** files changed from LOKA keep a "modified" notice. **The `Modified for Tenkai (2026)` headers must stay on every carried-over file.**
- **§4(c):** keep LOKA's copyright and attribution notices in the source.
- **§4(d):** because LOKA ships a `NOTICE`, every distribution of a derivative work must carry LOKA's NOTICE attributions. **The LOKA block in `NOTICE` (lines 1–11) stays verbatim**, and the binaries should include it. Today's `.app` and installer do not; fix that in R2 by bundling `NOTICE` next to `THIRD-PARTY-LICENSES.html` and linking it from About.
- LOKA's request for "visible credit" sits inside the NOTICE text. A README credits line plus the shipped NOTICE meets it.

### 6.3 Cleanup now (P2): what can go, what must stay

| Item | Action |
|---|---|
| `README.md` line 1 fork comment, LOKA paragraph at line 68 | **Can go** once the README is fully rewritten in Tenkai's own words (26 LOKA lines remain today, so a rewrite and not just an edit). End it with one credits line: *"Credits: Tenkai began as a fork of [LOKA](https://github.com/fanrsd/LOKA) by Aufa Nirsad (Apache-2.0), with fixes by albarmuzaqi. See NOTICE."* The "uninstall LOKA, both use UDP 53318" note stays as a troubleshooting tip unless Q3 picks a new port. |
| `README.id.md` | Same treatment, Indonesian credits line. |
| `CHANGES.md` intro ("Tenkai is a modified version of LOKA…", per-file header explanation) | **Can go.** Rewrite it as Tenkai's changelog. Version sections stay, because the release workflow reads them. The header line is Tenkai's own file, so it can drop too. |
| `PLAN.md` ("fork plan"), `P5-drag-hang.md` | Internal. Move to `docs/archive/` or delete. They hold no licence obligation. |
| `CONTRIBUTING.md` | 32 of 36 lines are LOKA's. Rewrite it, then the header can drop. |
| About screen "Based on LOKA" link | Replace with the credits line plus "Open source licences" (NOTICE + third-party). |
| `NOTICE` LOKA block | **Must stay** while any row in §6.5 marked "carried over" exists. |
| `NOTICE` Tenkai block ("modified version of LOKA…") | **Can shrink** to "Tenkai, Copyright 2026 Tenkai contributors. Contains code from LOKA (above) and fixes by albarmuzaqi (LOKA PRs #3, #4)." Fix the hash to `ac70a8b` or drop it. |
| `Modified for Tenkai` headers in files **deleted** by the migration (`src/*`, Tauri config, Android) | Go with the files. |
| `Modified for Tenkai` headers in **carried-over** files | **Must stay.** |
| Brand-new files (all of `tenkai-app`, new workflows) | No header needed, **as long as they are not translations of LOKA files** (see the rule in 6.6). |

### 6.4 Oka mascot (L1)

- **Status today:** no Oka artwork is left. `docs/icon.png`, `src-tauri/icons/*` and the tray glyphs were redrawn as the Lingkar rings (commit `655a5ba`), and `Face.tsx` was rewritten (175 of 217 lines are Tenkai's).
- **Replacement mascot:** **Bintik**, with its art in `docs/mascot/<state>.svg` (`ready`, `waiting`, `paired`, `offline`, `searching`).
- **What remains:**
  - Oka's **mood vocabulary and API** (`idle | waiting | happy | sad | searching`, `seed/size/mood/look/label`) in `Face.tsx`'s 42 LOKA lines.
  - ~~The "Oka" text in `README.md:68`, `README.id.md:66`, `CHANGES.md:215` and `PLAN.md:128`.~~ Gone in L1a: the READMEs were rewritten in P2, `CHANGES.md` now says "the old device mark", and the `PLAN.md` row is archived.
  - ~~The `source.svg` header "Based on LOKA" (6 boilerplate SVG lines still blame to LOKA).~~ Gone in L1a: `source.svg` was redrawn from a blank file.
- **L1 does:**
  - Removes every Oka reference: README lines (via P2), `CHANGES.md:215` reworded to "the old device mark", and the `PLAN.md` row (archived).
  - Redraws `source.svg` from a blank file (same Lingkar design, new markup) and drops its "Based on LOKA" header.
  - Creates the **mascot slot** in the GPUI app:
    - `assets/mascot/` with a `README.md` describing the art the slot takes: SVG, one file per state `ready`, `waiting`, `paired`, `offline`, `searching`, monochrome-tintable or full colour, square viewBox. The state names are new and replace Oka's moods.
    - A `Mascot` element in `views/mark.rs` that falls back to the Lingkar mark when no art is present.
- **The art itself was question Q1, and is settled as Bintik** (`docs/mascot/<state>.svg`).

### 6.5 Per-file LOKA audit (HEAD `5f98e5b` vs fork point `ac70a8b`)

"LOKA lines" are lines HEAD still blames on LOKA authors (Aufa Nirsad, Digilunar, Bar).

**Rewritten from scratch or deleted by the migration (no LOKA code left after X2):**

| File | Lines | LOKA lines | Fate |
|---|---|---|---|
| `src/*.tsx`, `src/*.ts`, `src/index.css` (23 files) | 4,397 | 3,591 | Deleted; GPUI views written new |
| `index.html`, `vite.config.ts`, `tsconfig.json`, `package.json`, `package-lock.json` | 116 | 96 (+lock) | Deleted |
| `src-tauri/tauri.conf.json`, `tauri.macos.conf.json`, `capabilities/default.json`, `build.rs` | 50 | 32 | Deleted |
| `src-tauri/Info.plist` | 29 | 25 | Rewritten (packager config, entitlements) |
| `src-tauri/Cargo.toml`, `Cargo.lock` | 66 | 57 | New workspace manifests; lock regenerated |
| `src-tauri/src/main.rs`, `update.rs` | 49 | 19 | Replaced by `tenkai-app` |
| `src-tauri/src/sim.rs`, `headless.rs`, `platform/android.rs`, `platform/linux.rs`, `gen/android/**`, `icons/android/**` | 1204+ | 1,175+ | Deleted (P1) |
| `src-tauri/src/lib.rs`: Tauri glue (Builder, plugins, tray, overlays, window events: about 900 lines) | ~900 | ~750 | Rewritten in `tenkai-app` |
| `.github/workflows/ci.yml` | 60 | 30 | Rewritten (R1) |
| `codemagic.yaml` | 28 | 25 | Deleted |
| `README.md`, `README.id.md`, `CONTRIBUTING.md` | 170 | 81 | Rewritten (P2) |
| `src-tauri/icons/source.svg` | 29 | 6 | Redrawn (L1) |
| `.gitignore` | 5 | 5 | Trivial; rewrite in the switch-over |

**Carried over by the migration (these block deleting NOTICE):**

| File (new home in `tenkai-core`) | Lines | LOKA lines | What it is | Clean-room piece |
|---|---|---|---|---|
| `kvm.rs` | 2280 | 1,969 | KVM protocol, session, receiver geometry, edge crossing | N4a + N4b |
| `lib.rs` domain logic → `api/*.rs` | ~1800 | ~1,530 | Sessions, `track()`, pairing flow, portals, peers, checks, troubleshoot | N11 |
| `platform/mod.rs` | 676 | 612 (incl. 10 Bar) | Engine trait, screens, free spans, `fit`, refit | N5 |
| `platform/macos.rs` | 893 | 629 (incl. 19 Bar) | CGEvent tap, inject, cursor hide, screens | N5 |
| `platform/windows.rs` | 708 | 561 | Hooks, SendInput, DPI, firewall | N6 |
| `platform/lockscreen.rs` | 259 | 252 | Windows SYSTEM service for the password screen | N6 |
| `platform/vdrag_macos.rs` | 155 | 151 | File promise drag | N3 |
| `platform/vdrag_windows.rs` | 586 | 341 | OLE virtual drag | N3 |
| `carry.rs` | 254 | 245 | Drag-carry of files across the portal | N3 |
| `network/transfer.rs` | 594 | 584 | File transfer framing | N3 |
| `network/secure.rs` | 417 | 413 (incl. 16 Digilunar) | Identity, TLS 1.3 pinning, pairing code | N1 |
| `network/discovery.rs` | 217 | 215 | UDP 53318 discovery | N2 |
| `network/telemetry.rs` | 119 | 119 | Link health | N2 |
| `network/mod.rs` | 4 | 4 | Module list (trivial) | N2 |
| `audio.rs` | 496 | 496 | Listen / mic streaming | N7 |
| `clip.rs` | 332 | 332 | Clipboard sync + history | N8 |
| `notify.rs` | 234 | 230 | Notification mirroring | N8 |
| `shell.rs` | 227 | 224 | Remote terminal service | N9 |
| `share.rs` | 146 | 144 | WebDAV share proxy | N9 |
| `settings.rs` | 422 | 131 | Settings, data-dir migration | N10 |
| `journal.rs` | 103 | 98 | Log file | N10 |
| `LICENSE` | 202 | 202 | Standard Apache-2.0 text, not LOKA's creative work. **Stays** (Tenkai is Apache-2.0) and does not block | n/a |
| **Total carried over** | **~10,900** | **~9,280** | | |

### 6.6 Phase 5: clean-room rewrite so NOTICE can be deleted (optional, Q2)

- **What "clean-room" means here:**
  - One **spec writer** (N0) reads the LOKA-derived code and writes behaviour specs: wire formats with byte layouts and test vectors, state machines, timings, platform behaviours and error cases. The specs contain **no code**.
  - **Implementers** (N1–N11) get the spec and the module's public interface only, in a worktree where the LOKA-derived file is deleted. They are told not to read `git log -p`, the old file or LOKA's repo.
  - Translating or refactoring the old file line by line is **not** a rewrite: the result is still derivative even when `git blame` says otherwise.
  - The same human and the same model family have seen the old code, so this is a good-faith process and not a guarantee. A lawyer can tell whether that is enough.
- **Ordering:** after X2, so the GPUI work does not wait on it. While Phase 5 is planned, any new GPUI or app code must also follow the rule: **write from behaviour notes and this plan, not by translating `src/*.tsx`**. Otherwise the screens become new blockers. UI copy is reworded, not pasted.
- **Pieces:** N0 spec, then N1–N11 in parallel (worktrees), then N12 final sweep.
  - N12 deletes `NOTICE` and every `Modified for Tenkai` header.
  - It adds `scripts/loka-audit.sh` (fails CI if `git blame` attributes any HEAD line to the LOKA authors), removes LOKA from About, and keeps the README credits line (courtesy, no longer required).
- **Wire compatibility (Q3):**
  - Specifying LOKA's existing protocol is allowed: an interface is functional and not protected expression.
  - A new protocol and port is simpler to specify and ends the UDP 53318 clash with LOKA, but every device must run the new build.
- **After N12:** `NOTICE` can be deleted. `LICENSE` and `THIRD-PARTY-LICENSES` stay. Git history keeps LOKA's commits under Apache-2.0, which is fine.

---

## 7. Pieces for parallel executor threads

Sizes: **light** is under 2 hours, **medium** is half a day to a day, **substantial** is more than a day. "WT" means run in its own git worktree; anything building in parallel with another Rust piece should use one, to avoid `target/` lock fights and half-finished states.

### Phase 1: prep on the Tauri app (main stays shippable)

| ID | Piece | Touches / creates | Needs first | Verify | Size | Parallel |
|---|---|---|---|---|---|---|
| P1 | Remove Android, simulator, Linux | Delete `src-tauri/gen/android`, `icons/android`, `platform/android.rs`, `platform/linux.rs`, `sim.rs`, `headless.rs`, `src/Mobile.tsx`, `Control.tsx`, `PhoneView.tsx`, the `sim` npm script, android, linux and `#[cfg(mobile)]` code and deps in `lib.rs`, `platform/mod.rs`, `Cargo.toml`; route cleanup in `main.tsx`; delete `codemagic.yaml` | none | `cargo test` + `npm run build` on CI for macOS and Windows; app launches, pairs, crosses | medium | with P2 |
| P2 | De-fork docs + credits line | `README.md`, `README.id.md` (rewrite + credits line at the end), `CHANGES.md` intro, `CONTRIBUTING.md` rewrite, `NOTICE` Tenkai block trimmed (LOKA block untouched), `PLAN.md` + `P5-drag-hang.md` → `docs/archive/`, `About.tsx` link | none | Read-through; `grep -ri loka` leaves only NOTICE, the credits lines, carried-over file headers and archive | light | with P1 |
| L1a | Oka references out | `CHANGES.md:215`, `source.svg` redraw (blank-file rewrite of the same design), archived PLAN row | P2 (same READMEs) | `grep -rwi oka` is empty outside git history | light | after P2 |

### Phase 2: extract `tenkai-core` (Tauri still ships)

| ID | Piece | Touches / creates | Needs first | Verify | Size | Parallel |
|---|---|---|---|---|---|---|
| C1 | Workspace + core crate, moved files | Root `Cargo.toml`; `git mv` of `kvm.rs`, `network/`, `platform/`, `settings.rs`, `journal.rs` into `crates/tenkai-core`; `src-tauri` depends on it | P1 | `cargo test --workspace` on both OSes; Tauri app runs | medium | alone |
| C2.0 | Split `lib.rs` by domain (mechanical, no behaviour change) | `src-tauri/src/{device,pairing,portals,session,transfers,remote,checks,tray,overlay}.rs` | C1 | Same tests; the diff shows moves only | medium | alone |
| C2a | Core API: sessions + KVM glue | Moves `session.rs` into `tenkai-core/src/api/session.rs`, `Event` enum, `Core` struct + runtime; Tauri wrappers become one-liners | C2.0 | Tests + manual crossing both ways | substantial | WT; C2a first, then the others |
| C2b | Core API: pairing, peers, portals | `api/pairing.rs`, `api/portals.rs`, `api/device.rs` | C2a (Core and Event exist) | Pair/unpair, place portal, peers list | medium | WT, with C2c, C2d, C3 |
| C2c | Core API: transfers, outbox, clip, shell, share, audio, notify | `api/transfers.rs`, `api/remote.rs`; `clip.rs`, `shell.rs`, `share.rs`, `audio.rs`, `notify.rs`, `carry.rs` moved, `tauri::async_runtime` → Core runtime | C2a | Send files, terminal, share, listen | substantial | WT, with C2b, C2d, C3 |
| C2d | Core API: checks, diagnostics, troubleshoot, firewall, lock screen, `open_url` | `api/checks.rs` | C2a | Connection check, troubleshoot steps, firewall on Windows | medium | WT, with C2b, C2c, C3 |
| C3 | Raw window handles in the platform layer | `platform/{mod,macos,windows,vdrag_*}.rs`, `carry.rs` signatures → `raw-window-handle` 0.6; Tauri passes `window.window_handle()` | C1 | Overlays click-through, file drag out on both OSes | medium | WT, with C2b, C2c, C2d |
| R0 | Ship 0.9.13 on the extracted core (optional) | `CHANGES.md`, versions | C2*, C3 | Normal release | light | n/a |

#### C2a deviations (as landed)

- `carry.rs` moved into `tenkai-core` in C2a (the table puts it in C2c): the shared state `Core` owns holds a `Carry`, so the type has to live next to it.
- The event channel is a `tokio::sync::mpsc` channel, not `async_channel`: tokio is already a dependency and the UI needs the same single point to drain.
- Domains still in `src-tauri` and called from sessions go through a temporary `tenkai_core::Host` trait (windows, tray, pairing prompts, portals, remote services, drags). C2b–C2d and C3 delete those methods as each domain moves into `Core`.
- `watch_controllable` (this computer's `controllable` flag) moved into `Core` with the receiver, and `PROBE` / `LAST_CROSSING` moved with the tracker; `checks.rs` reads them from `tenkai_core`.
- Session events (device, kvm, lock, portal edge, hover, spatial, notifications) now flow through `Event`. Peers, pairing prompts, transfers and the updater still `app.emit` from `src-tauri` until C2b–C2d move them onto the same channel.

### Phase 3: GPUI app, built alongside (not released)

| ID | Piece | Touches / creates | Needs first | Verify | Size | Parallel |
|---|---|---|---|---|---|---|
| A0 | **Spike + skeleton (go/no-go)** | `crates/tenkai-app`: `gpui =0.3.0`; main window (transparent, custom title area, close-to-hide); a PopUp overlay on a screen edge (click-through via C3 API, on the second monitor); `tray-icon` + `muda` in the GPUI loop; `global-hotkey`; `prompt_for_paths`; `muda` context menu; native drag-out from a GPUI window | C1 (C3 can be stubbed) | Screenshots on macOS + the Windows two-monitor PC; written go/no-go note | substantial | Starts with Phase 2 (own crate); WT |
| A1 | Theme, fonts, sound, widget kit | `theme.rs`, `fonts.rs`, `sound.rs`, `ui/*` (8 widgets), `assets/fonts/Outfit-*.ttf` + OFL | A0 | A `cargo run --example gallery` window with every widget, light + dark | substantial | WT, with A2, I1–I3, U1, R1 |
| A2 | App state bridge + view stubs | `state.rs` (Event drain → `Entity<AppState>`), `views/mod.rs` with **stub files for every screen**, navigation, settings `look` and `sound` fields | A0, C2a–d | App shows live peers from the network | medium | WT, with A1, I1–I3, U1, R1 |
| I1 | Tray + menu + window lifecycle | `tray.rs`: device list, Control…, Disconnect, About, Quit, active icon; close-to-tray; show on click | A0, A2 | Tray matches 0.9.12 on both OSes | medium | WT |
| I2 | Single instance, Send To / Open With, Ctrl+Alt+V, autostart | `instance.rs`, `hotkey.rs`, `autostart.rs`, `on_open_urls` | A0, A2 | Second launch with files → Outbox; hotkey pastes; login item survives upgrade | medium | WT |
| I3 | Notifications | `notify.rs` (app side): `notify-rust` on macOS, WinRT on Windows; mirroring hooks | A2 | Pair request + mirrored notification shown on both OSes | light | WT |
| U1 | Updater + packaging | `updater.rs` (`ureq`, `minisign-verify`, install + relaunch), packager config, `entitlements.plist`, Info.plist keys, `cargo-about` config | A0 | Local `latest.json` → update from a test build to a newer test build on both OSes | substantial | WT |
| R1 | CI for the workspace | `.github/workflows/ci.yml` | C1, A0 | Green on both OSes | light | with any |
| S1 | Title bar | `views/title_bar.rs` | A1, A2 | Drag, double-click maximize, Windows Snap Layouts, sound toggle | light | WT, all S* in parallel |
| S2 | Home + device list + add-by-IP | `views/home.rs`, `devices.rs`, `add_host.rs` | A1, A2 | All device states, context menu actions, add/remove host | substantial | WT |
| S3 | Marks + mascot slot | `views/mark.rs`, `assets/mascot/README.md` (= L1b) | A1 | Every mood and state, light and dark; mascot falls back to Lingkar | medium | WT |
| S4 | Pairing prompt, badges, notes, checks, troubleshoot | `views/pairing.rs`, `views/checks.rs` | A1, A2 | Pair two machines; decline; troubleshoot steps | medium | WT |
| S5 | Calibrate desk map | `views/calibrate.rs` | A1, A2 | Drag a device to each edge on 1 and 2 monitors; keyboard placement | substantial | WT |
| S6 | Overlay windows + portal glow | `windows/overlay.rs`, `views/portal.rs` (band, `portal-*`, blocked reason, transfer pulse, drop files on portal) | A0, A1, A2, C3 | Cross both ways; offline fade; drop a file onto the portal; mixed DPI | substantial | WT |
| S7 | Transfers | `views/transfers.rs` | A1, A2 | Send a large file both ways; cancel; reveal | medium | WT |
| S8 | Sharing + Pointer panels | `views/sharing.rs`, `views/pointer.rs` | A1, A2 | Toggles persist; folder picker; scroll speed applies | medium | WT |
| S9 | Outbox + clip history | `views/outbox.rs`, `views/clip_history.rs` | A1, A2, I2 | Send To → pick device; restore a clip | light | WT |
| S10 | Remote panel | `views/remote.rs` | A1, A2 | Open share, listen, mic, mirror on/off, stopped events | medium | WT |
| T1 | Terminal view | `views/terminal.rs`, `terminal/model.rs` (`alacritty_terminal`) | A1, A2 | `vim`, `htop`, `less`, colours, resize, paste, selection copy against a paired Mac and Windows | substantial | WT |
| S11 | About + update prompt | `views/about.rs`, `views/update_prompt.rs` | A1, A2, U1 | Notes list, permission fixes, diagnostics copy, licences page, update install | medium | WT |
| L1b | Mascot slot (= part of S3) | `assets/mascot/` | S3 | see S3 | light | merged into S3 |

### Phase 4: release switch

| ID | Piece | Touches / creates | Needs first | Verify | Size | Parallel |
|---|---|---|---|---|---|---|
| X1 | Parity QA | Checklist from §4 + feature list in README, Mac ↔ Windows two-monitor | All of Phase 3 | Signed-off checklist page with screenshots | substantial | alone |
| R2 | Release workflow on `cargo-packager` | `release.yml` (version check, build, minisign, `latest.json`, NSIS install-dir/registry parity, bundled `NOTICE` + third-party licences) | U1, X1 | Draft release; 0.9.12 install updates into it on both OSes | medium | with R3, R4 |
| R3 | macOS Developer ID + notarization (if Q4 = A) | `release.yml`, `entitlements.plist` | R2, user's Apple account | `spctl -a -vv`, `stapler validate` | medium | with R4 |
| R4 | Windows signing (if Q5 = A) | `release.yml` | R2, Azure account | `signtool verify /pa` | light | with R3 |
| X2 | Switch-over | Delete `src/`, `src-tauri/`, npm, Vite, Tailwind, `index.html`, `tsconfig.json`; move WebView cleanup into the app; CHANGES 0.10.0 | X1, R2 | Tag 0.10.0; update from 0.9.12 in the field | medium | alone |

### Phase 5: NOTICE removal (optional, Q2)

| ID | Piece | Needs first | Verify | Size |
|---|---|---|---|---|
| N0 | Behaviour + wire specs for every carried-over module (`docs/spec/*.md`, test vectors) | X2, Q3 answered | Implementers can work from the spec alone | substantial |
| N1 | `network/secure.rs` | N0 | Pair with a spec-vector peer; TLS pinning tests | substantial |
| N2 | `network/discovery.rs`, `telemetry.rs`, `mod.rs` | N0 | Discovery between two machines | medium |
| N3 | `network/transfer.rs`, `carry.rs`, `vdrag_macos.rs`, `vdrag_windows.rs` | N0 | Transfers + drag-carry both ways | substantial |
| N4a | `kvm.rs`: receiver geometry (multi-monitor, gaps, edges) | N0 | Geometry test suite from the spec | substantial |
| N4b | `kvm.rs`: protocol + session | N0, N4a | Crossing both ways, end-session paths | substantial |
| N5 | `platform/mod.rs` + `macos.rs` | N0 | Capture, inject, cursor hide/show balance on macOS | substantial |
| N6 | `platform/windows.rs` + `lockscreen.rs` | N0 | Inject on two monitors, mixed DPI, lock screen service | substantial |
| N7 | `audio.rs` | N0 | Listen + mic both ways | medium |
| N8 | `clip.rs` + `notify.rs` | N0 | Clipboard sync + history; mirroring | medium |
| N9 | `shell.rs` + `share.rs` | N0 | Terminal + WebDAV share | medium |
| N10 | `settings.rs` + `journal.rs` (keep the data-dir layout) | N0 | Upgrade keeps pairings and settings | medium |
| N11 | `api/*` (the orchestration that came from `lib.rs`) | N1–N10 | Full parity checklist (X1 again) | substantial |
| N12 | Delete `NOTICE` + every `Modified for Tenkai` header, add `scripts/loka-audit.sh` to CI, About credits | N1–N11 | Audit prints 0 LOKA lines in HEAD | light |

N1–N10 run in parallel, each in its own worktree with the old file deleted.

### Waves at a glance

1. P1 ‖ P2, then L1a
2. C1
3. C2.0
4. C2a, then (C2b ‖ C2c ‖ C2d ‖ C3); A0 runs from wave 2 onward
5. A1 ‖ A2 ‖ I1 ‖ I2 ‖ I3 ‖ U1 ‖ R1
6. S1–S11 ‖ T1 (A2's stubs mean each piece edits only its own file)
7. X1, then R2 ‖ R3 ‖ R4
8. X2
9. (optional) N0, then N1–N10 in parallel, then N11, then N12

---

## 8. Risks

1. **Linux is dropped with this plan.** `platform/linux.rs` and `--headless` (a Linux server driven over the network) go with "macOS and Windows only". Anyone using a Linux box as a driven target loses it.
2. **GPUI 0.3.0 is one day old on crates.io**, and the standalone repo is new. Expect API churn and missing docs. The exact pin and a single upgrade piece contain it. A0 is a real go/no-go gate: if PopUp overlays cannot be made click-through and correctly placed on mixed-DPI Windows monitors, stop and rethink before building screens.
3. **Overlays and coordinates:** KVM maths uses physical pixels; GPUI uses logical pixels per display. Every overlay placement converts using the display's scale factor, which needs testing at 100% + 150% on Windows.
4. **No text rotation in GPUI:** the blocked-reason pill on side edges changes to a small horizontal popup. This is a visual change from 0.9.x.
5. **Accessibility:** GPUI's screen-reader support is thinner than a WebView's. VoiceOver and Narrator users may lose labels.
6. **Native drag-out on macOS** (`vdrag_macos`) needs the current mouse `NSEvent` from inside GPUI's view. A0 tests it; the fallback is a tiny AppKit shim.
7. **Installer continuity on Windows:** if `cargo-packager`'s NSIS installer does not match Tauri's install dir and uninstall key, users get two installs. R2 proves it before X2.
8. **macOS permission re-grant** after the switch (ad-hoc signing), unless Q4 = Developer ID from the switch release on.
9. **Phase 5 is close to a second migration** (~9.3k lines through spec and rewrite), and clean-room is good faith, not a guarantee.

## 9. Questions for the user

- **Q1. New mascot art (replaces Oka's slot)**
  - A. You supply the art: SVG, one per state (ready, waiting, paired, offline, searching).
  - B. **(recommended)** An agent drafts 2–3 simple vector mascots from a short brief in Tenkai's Cakrawala style; you pick one on a Live page.
  - C. No mascot: the Lingkar rings mark fills the slot; a mascot can come later.
- **Q2. Deleting NOTICE**
  - A. **(recommended)** Yes: run Phase 5 (clean-room rewrite of ~9.3k lines) after the GPUI switch ships; delete NOTICE when the audit is clean.
  - B. No: keep the LOKA block in NOTICE (legal minimum) with the README credits line; no rewrite.
  - C. Partly: rewrite the small modules (audio, clip, notify, shell, share, settings, journal) now, and decide on kvm, platform and network later.
- **Q3. Network protocol in the rewrite**
  - A. Stay compatible with Tenkai 0.9.x (and LOKA), UDP 53318.
  - B. **(recommended)** A new protocol version and a new UDP port: simpler spec, no clash with LOKA; every device must update.
- **Q4. macOS signing**
  - A. **(recommended)** Apple Developer ID + notarization (US$99/year): no Gatekeeper warning, and the Accessibility grant survives updates.
  - B. Stay ad-hoc as today.
- **Q5. Windows signing**
  - A. Azure Artifact Signing (about US$10/month, identity check).
  - B. **(recommended for now)** Stay unsigned as today (SmartScreen warning).

### Decisions (2026-12-10)

- **Mascot (Q1):** an agent drafts new mascot options for the user to pick before the slot is filled; the Lingkar mark stays the fallback until one is chosen.
- **NOTICE (Q2):** run the clean-room rewrite after the GPUI switch ships, then delete NOTICE when the audit is clean.
- **Network (Q3):** the rewrite gets a new protocol and a new UDP port; no 0.9.x compatibility.
- **macOS signing (Q4):** stay ad-hoc signed.
- **Windows signing (Q5):** stay unsigned.

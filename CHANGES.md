# Changes in Tenkai

What changed in each released version of Tenkai, newest first. The release workflow reads the version
headings, so keep their format.

## 0.12.5 — Edge glow follows the pointer on the destination device

- **The edge glow appears as soon as the pointer arrives.** In 0.12.4 the glow on the device the
  pointer moves to showed up late and then stayed lit. Now it lights at once when the pointer
  arrives and fades as the pointer moves back off the edge.
- **The glow clears when the session ends, however it ends.** It disappears when the session ends,
  including when it ends because of a pause or a lost connection, not only on a normal return.

## 0.12.4 — Edge glow on the device the pointer arrives on

- **The edge glow is back on the device the pointer arrives on.** 0.12.3 hid it on both devices
  by mistake; now it lights at the edge where the pointer enters, for as long as the session lasts.
- **The device the pointer leaves from stays dark.** Nothing glows there, and the arriving
  device's glow clears when the session ends.

## 0.12.3 — Edge glow only on the device the pointer arrives on

- **The edge glow now shows only on the destination device.** The device the pointer moves to
  lights up at the edge; the device it leaves from shows nothing there.
- **The glow no longer lights up again by itself.** It stays off on the source side instead of
  re-triggering on hover, crossing or repeated ticks.
- **The source edge no longer shows a hint where to push.** The crossing area itself still works
  as before.

## 0.12.2 — Pauses itself when a paired device cannot be controlled

- **Tenkai pauses itself when a paired device sleeps or cannot be controlled.** If the device is
  asleep, its screen is off, it is paused, it has no input permission, or it cannot be reached,
  Tenkai pauses. It resumes by itself when a paired device can be controlled again.
- **A manual pause is never lifted for you.** Wake up lifts only this automatic pause; a pause you
  set stays until you resume it. A paired device that cannot be controlled now shows as
  unavailable instead of Ready.
- **Older devices still work.** A device on an older version counts as available while it answers.
  If it sleeps while still answering discovery, that is only noticed once it goes quiet.

## 0.12.1 — Mute local speakers while sharing sound

- **The sharing computer is now muted while a paired device plays its sound.** On macOS and Windows,
  local output is silenced for as long as another device is listening and restored automatically
  once playback ends.
- **Turning sound sharing off or unpairing a device stops active streams right away**, restoring
  local output without waiting for the other computer to disconnect.

## 0.12.0 — Two-finger history swipes and per-device sound volume

- **Two-finger swipe left or right on a Mac trackpad goes back or forward in the browser on the
  Windows client.** This replaces the three-finger history swipe, so three-finger horizontal swipes
  switch desktops again, and vertical swipes keep opening Mission Control, App Exposé and Show
  Desktop.
- **Each paired device has its own shared sound volume.** Sharing has a slider per device, from 0%
  (Muted) to 100%. Changes apply at once to sound already playing and are remembered between
  launches; 100% stays the default, and unpairing a device clears its saved volume.

## 0.11.0 — Away from home, updates, and history gestures

- **Tenkai pauses by itself when no paired device is nearby.** Turn it on under Feel; when your
  paired computer goes away Tenkai pauses, and it resumes automatically when the device returns.
  A manual Resume while away stays put until the device comes back.
- **Tenkai checks for updates at launch and every 6 hours.** When a new version is out, a prompt
  appears without opening About. Choosing Later keeps that version quiet until a newer release.
- **Microphone sharing can install its virtual cable for you.** On macOS it offers BlackHole, on
  Windows VB-CABLE, with download progress, checksum verification and the normal admin or UAC
  prompt, then the mic starts.
- **A permission checklist shows what Tenkai needs before sharing.** Home and About show each OS
  permission and link to the right settings; the same checklist appears before enabling sound, mic
  or notification sharing.
- **Three-finger swipe left or right on a Mac trackpad goes back or forward in the browser on the
  Windows client.** Both computers need this version: the network protocol adds gesture values 8
  and 9, so mixed versions do not exchange these gestures.
- **Download buttons on the website get the latest stable release directly.** The macOS and
  Windows buttons now download `Tenkai_aarch64.dmg` and `Tenkai_x64-setup.exe` from the latest
  release instead of opening a release page.

## 0.10.6 — Clicks pass through on Windows

- **On Windows, apps under a portal's edge strip can be clicked again.** A sidebar or anything else
  sitting at the edge of the screen no longer swallows clicks.
- **Pausing Tenkai removes its portal windows entirely.** Nothing at the edge catches clicks while
  Tenkai is paused, and the portals come back when you resume.

## 0.10.5 — Sliders that reach the end

- **The portal Size slider reaches Full.** Its end now shows Full instead of a percentage, the
  percentage along the way is the share of the edge, and the last bit snaps to full size.
- **The Size range shrinks when another portal shares the edge.** The slider stops where the free
  space ends, so both portals still fit.
- **Windows no longer closes when a portal is set to full size.**
- **Every slider's handle keeps following the mouse while you drag**, even when the pointer leaves
  the row.

## 0.10.4 — Edge clicks, cleaner glow, Accessibility check

- **The solid line at the portal edge is gone.** Only the edge light remains, so a portal glows
  softly instead of drawing a hard line next to it.
- **The edge light rests while you're on the other computer.** It no longer glows at the edge of a
  desktop you are not looking at, and comes back when you return.
- **Buttons and apps near a portal edge can be clicked again after dragging a file across.** The
  portal no longer keeps catching clicks once the drag ends.
- **macOS checks Accessibility on every launch.** After an update, Tenkai clears the stale entry and
  asks again, and a card links straight to System Settings if access is still missing.
- **A newly paired device is placed on the right edge with a full-height portal**, so it is ready to
  use without resizing.
- **About links to the full changelog** instead of showing a What's new list.

## 0.10.3 — Pairing works again, and text fits

- **Pairing, remote control, Send files, Add by IP and Wake work again.** In 0.10.0–0.10.2 these
  actions ran on the interface's own thread instead of the app's network runtime, so they failed as
  soon as you used them. They now run where the network lives, as the connection check already did.
- **A failed pairing now says why, in plain words**: for example "The computer did not answer" or
  "The code did not match", with a hint about the firewall or local network when that is the likely
  cause. The technical cause is written to the support log.
- **Re-pairing a reinstalled computer replaces its old entry** instead of leaving a duplicate. This
  happens only after you accept the pairing, and only when the new computer has the same name and
  hardware address; a different computer at that address is never dropped.
- **Wake-on-LAN works for 0.10.x computers again.** The app announces its hardware address again,
  and placeholder addresses that some adapters report (like `02:00:00:00:00:00`) are ignored, so
  Wake never targets a computer that does not exist.
- **Text no longer overflows the screen.** Long computer names, Windows fonts and small windows now
  wrap or shorten text instead of painting over buttons and cards, on every tab, sheet, dialog and
  overlay.

## 0.10.2 — Windows in-app updates finish

- **Windows: updates no longer stop at "Failed to kill Tenkai".** The installer's
  process check raced the app's own exit: the updater starts the setup and quits at once,
  and the bundled nsis-tauri-utils 0.2.1 reports failure when the process is gone by the
  time it looks (Tauri issue #12309). The same check also aborted when the optional
  lock-screen service's SYSTEM `tenkai.exe` could not be killed. The installer now ignores
  a failed kill, waits briefly for the app's own `Tenkai.exe` to become writable, and
  installs; a genuinely running app still fails safely.
- **Windows: update attempts are written to the support log**, so a failed update can be diagnosed
  from `%APPDATA%\id.haonlabs.tenkai\logs\tenkai.log` instead of only from the dialog.

## 0.10.1 — So early test builds can update

- **No app changes.** This release is version 0.10.0's redesign, published under a new number. Early
  test builds of the native app already called themselves 0.10.0, so their updater saw the 0.10.0
  release as "not newer" and stayed put. 0.10.1 is newer than those builds: it lets them update.

## 0.10.0 — Native app, no more WebView

- **Rewritten from the ground up on GPUI**: the interface is now drawn natively in Rust instead of
  Tauri 2 + React in a WebView. Same tray, overlays, pairing, updates and terminal; no Node, npm,
  Vite or Tailwind in the build, and no WebView2 dependency on Windows.
- **No WebView, no Node**: Tenkai is one native binary, with no WebView2 runtime to install on
  Windows and no browser engine inside the app. (It is not smaller: the app is around 30 MB against
  24 MB for 0.9.12, because GPUI bundles its own font and the native libraries.)
- **New layout: no sidebar.** Devices, Feel and Sharing are now three tabs across the top. A computer
  opens in a panel on the Devices tab (where it sits, its remote controls, a connection check), the
  pointer and edge-light settings live in Feel, clipboard and transfers in Sharing, and About,
  Update and Send to open as sheets over the window. The terminal takes the whole window.
- **macOS and Windows only.** The Android app, the phone simulator, and the Linux desktop and
  `--headless` code are gone.
- **Still works with your 0.9.x computers.** The network protocol and ports are unchanged (UDP 53318),
  so a 0.10.0 computer pairs with and crosses to a 0.9.x one. A new protocol comes later, in the
  Phase 5 clean-room release.
- **Updates as usual.** 0.9.12 finds 0.10.0 through the same release feed it has always used and
  installs it in place, so there is nothing to download by hand.
- **Pause, including for games.** One Pause switch (in the header, the tray menu and Feel) stops
  portals, the edge glow and mouse/keyboard input in both directions; clipboard and file transfers
  keep running. It stays paused until you turn it back on. **Auto-pause during full-screen games** is
  on by default: when a game has covered the screen for two seconds Tenkai pauses itself, and it
  resumes when the game closes; it never overrides a pause you set. Turn it off in Feel.
- **Windows: the MSI is gone.** Releases ship the NSIS `Tenkai_<version>_x64-setup.exe` only, from the
  same install folder and uninstall entry as before, so 0.9.x installs update into it.
- **Windows: no more cursor ping-pong after a session.** When a session ended some other way than the
  Return key (Ctrl+Alt+Esc, a dropped connection, the lock screen, another driver), the pointer left
  at the portal could pass for your own mouse and cross straight back, swallowing clicks near the
  edge; in a game it could even take the game's keys to the other computer. The leftover cursor is
  now cleared however the session ends, and a hidden or clipped game pointer can no longer start a
  crossing.
- **Windows: a deleted Desktop shortcut stays deleted.** Updates from 0.10.0 onward install with NSIS
  `/NS`, so they no longer recreate the Desktop or Start-menu shortcut the way 0.9.x did; make your
  own if you want one.
- **One-time preference reset**: the accent colour and the click sound go back to their defaults,
  because the old WebView kept them in browser storage. Pairings, portals, the device identity and
  every other setting carry over untouched.
- **Dock and close still hide to the menu bar.** Closing the window, `Cmd+W`, `Cmd+Q` or the Dock's
  Quit keeps sharing running in the menu bar; only Quit in the menu-bar menu exits. Logout, restart
  and shutdown are never intercepted.
- **One-time WebView cleanup**: the folders the old app's WebView left behind
  (`~/Library/WebKit/id.haonlabs.tenkai`, `~/Library/Caches/id.haonlabs.tenkai`,
  `%LOCALAPPDATA%\id.haonlabs.tenkai\EBWebView`) are removed on the first launch. The settings and
  data folder itself is never touched.

**macOS:** open `Tenkai_0.10.0_aarch64.dmg` and drag Tenkai to Applications. The app is unsigned:
first launch, right-click → **Open** (or System Settings → Privacy & Security → **Open Anyway**).
Allow Accessibility and Local Network. **After every update, macOS asks for Accessibility again:**
Tenkai → About → Allow Accessibility (remove Tenkai from the list with − and turn it on again).
**Windows:** run `Tenkai_0.10.0_x64-setup.exe`; SmartScreen → **More info → Run anyway**.

## 0.9.12 — Mac cursor stays hidden while driving another computer

- **Fix**: while a Mac drove another computer, its own cursor could come back (two cursors, clicks still went
  to the other computer). The hide is now re-asserted a few times a second while a session runs, because
  macOS/another app redraws the cursor on app switches, Dock, notifications and Mission Control
  (`SetsCursorInBackground` is set on the main and capture connections too). `CGDisplayHideCursor`/`ShowCursor`
  are counted: an unbalanced extra show made the next session's single hide a no-op. Hides and shows are now
  balanced one-for-one, so returning to the Mac shows the cursor exactly once.

## 0.9.11 — Safer updates and old-data cleanup

- **Release pipeline hardening**: repository permissions are read-only except in the job that publishes the
  release; signing secrets live in a `release` environment that only `v*` tags can use; a `v*` tag must match
  the version in `tauri.conf.json`, `Cargo.toml` and `package.json` before anything is built; every checkout
  keeps no credentials and every action is pinned to a commit; assets and `latest.json` go to a draft release
  that is published only after every upload succeeds.
- **Atomic migration**: the one-time copy from the old `dev.tenkai.app` folder is written to
  `id.haonlabs.tenkai.migrating` and renamed into place, so an interrupted copy never leaves a half-filled
  data folder. Migration and cleanup failures are written to the app journal.
- **Old data cleanup**: after a successful migration — or on a 0.9.10+ install whose new folder already has
  `identity.key` — the old `dev.tenkai.app` folders are removed on macOS (Application Support, Caches, WebKit)
  and Windows (`%APPDATA%`, `%LOCALAPPDATA%` including EBWebView data). If the new folder has no
  `identity.key`, the old data is kept.

## 0.9.10 — In-app updates

- **In-app updates**: Tenkai now updates itself, from this version on. It checks the signed `latest.json` on
  the latest [Tenkai release](https://github.com/haonlabs/tenkai/releases/latest), verifies the signature
  against the public key in `tauri.conf.json`, installs in place and relaunches (Windows: passive installer).
  The updater endpoint and signing key are Tenkai's own only.
- **Bundle id**: now `id.haonlabs.tenkai` (desktop and Android). On the first start after 0.9.9, the old
  `dev.tenkai.app` data folder is copied once, so pairings, settings and the device identity survive; the old
  folder is kept. macOS asks for Accessibility again, and Windows treats it as a new app id.
- **Fix**: the macOS menu-bar (tray) icon showed as a plain white square: `tray.png`, `tray@2x.png`,
  `tray-active.png` and `tray-active@2x.png` were fully opaque, and a macOS template image uses alpha only.
  They are re-rendered from `tray.svg`/`tray-active.svg` as a black glyph on a transparent background.
- The Windows tray `tray.ico`/`tray-active.ico` are re-rendered from `tray-win.svg`/`tray-win-active.svg`
  (the active variant was stale), keeping transparency around the badge at every size.
- `tray_icons::both_variants_decode` now fails if either tray image has no transparent or no opaque pixels.

**Windows:** uninstall the old app first, then run `Tenkai_0.9.10_x64-setup.exe` (or the `.msi`). SmartScreen:
choose **More info → Run anyway**. After this version, use **Update now** in About.
**macOS:** open `Tenkai_0.9.10_aarch64.dmg` and drag Tenkai to Applications. The app is
unsigned: first launch, click **Done**, then System Settings → Privacy & Security → **Open Anyway** (macOS 14
and older: right-click → **Open**). If it says "damaged", run `xattr -dr com.apple.quarantine /Applications/Tenkai.app`.
Allow Accessibility and Local Network. **After every update, macOS asks for Accessibility again:** Tenkai →
About → Allow Accessibility (remove Tenkai from the list with − and turn it on again).

## P0 — Rebrand and setup

- New bundle id `dev.tenkai.app` (fresh data folder; pair again): `tauri.conf.json`, `notify.rs`,
  `headless.rs`, Android `build.gradle.kts` / `AndroidManifest.xml` / Kotlin package.
- Windows lock-screen service and Send To entry renamed: `TenkaiSecureInput`, `Tenkai Secure Input\tenkai.exe`,
  `tenkai-secure-*`, `Tenkai.lnk` (`platform/lockscreen.rs`, `lib.rs`).
- Runtime file names and local keys renamed: journal `tenkai.log`, temp prefixes, localStorage keys,
  Linux udev file names, CSS `tenkai-range` class.
- **Auto-update disabled, then restored for Tenkai in 0.9.10**: P0 removed the previous updater endpoint and
  signing key, `tauri-plugin-updater` and the releases feed; 0.9.10 adds them back pointed only at
  `haonlabs/tenkai` and its own signing key (see the 0.9.10 section above).
- Kept the wire protocol identifiers unchanged for interoperability with older installs: ALPN `loka/2`,
  certificate name `loka`, UDP 53318, and the wire format (`network/secure.rs` documents why).
- Notices and docs: appended a Tenkai section to `NOTICE`; rewrote `README.md` and `README.id.md`;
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

## S5 — Hang watchdog restart and menu, Mac wheel scroll, leftover headers

- Windows hang watchdog restart: the relaunch command is now passed to `cmd.exe` with `CommandExt::raw_arg`,
  so the executable path's quotes reach `cmd` verbatim. Before, `.args()` escaped them as `\"`, `start`
  got no program and the app stayed closed after a detected hang. Command building is `restart_command` with
  two unit tests: `lib.rs`.
- Windows hang watchdog and native menus: the main-thread liveness ping is now `SendMessageTimeoutW(WM_NULL)`
  to the main window instead of a posted `run_on_main_thread` closure. A tray menu or device right-click menu
  runs a modal loop that answers window messages but leaves posted closures queued, so a menu left open for
  10 s killed a healthy app; it no longer does: `lib.rs`.
- Mac cursor watchdog: the 2 s re-show only runs when Tenkai itself hid the cursor (`cursor_hidden`), so a
  full-screen video or game that hides the pointer is no longer fought, and the log no longer fills with
  retries: `lib.rs`, `platform/macos.rs`, `platform/mod.rs`.
- Mac wheel scrolling: discrete wheel events use the integer line field while continuous (trackpad) events
  keep the fixed-point fraction. An accelerated wheel's fixed-point delta (~0.1 per slow notch) made it
  scroll ~10x too slowly on the other computer; `scroll_speed` 1.0 now matches native for both: added
  `scroll_delta` and two tests: `platform/macos.rs`.
- Added the `Modified for Tenkai (2026)` header to the two modified adaptive-icon files:
  `gen/android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml`, `ic_launcher_round.xml`.
### P5 follow-up — Windows drag review fixes (2026-12-09)

- Session and drag cleanup no longer injects bare button-ups: Windows tracks the buttons Tenkai itself pressed
  and lifts only those still down (`GetAsyncKeyState`), so no stray right mouse-up opens a context menu after
  a session or drag: `platform/windows.rs`.
- Cursor moves on the Windows lock screen/secure desktop use the absolute virtual-desktop `SendInput` again
  (the lock-screen helper replays it); normal desktops keep the physical-pixel `SetCursorPos` path:
  `platform/windows.rs`.
- Complete-file drags offer `CF_HDROP` with the real paths instead of virtual file descriptors, so a folder
  root arrives as a folder (not a 0-byte file) and apps that only take real paths accept the drop:
  `platform/vdrag_windows.rs` (unit test for the `DROPFILE` list).
- The Windows virtual drag thread attaches to the UI thread's input queue for the length of the OLE drag
  (`AttachThreadInput`), so `DoDragDrop` sees the button the UI thread received; the drag still runs on its
  own thread, so the main thread and tray never block for the drag: `platform/vdrag_windows.rs`,
  `platform/windows.rs` (`main_thread`), `platform/mod.rs`.
- A quick release that races the posts of a file drag's synthetic button-down is noticed and the button is
  lifted again, instead of staying stuck: `lib.rs` (`DRIVER_UPS`, test).
- Still needs the real Windows PC: one Mac→Windows file drag (folder and files), a drag during the lock
  screen, and a 10 s session end to confirm no context menu appears.

## P1 — Mac Retina edge and slow trackpad (upstream PRs #3 and #4, by albarmuzaqi)

Cherry-picked with authorship kept (original commits `4d5ad76` and `baf6b7f`):

- **Retina right edge never crosses** (PR #3): `Portal::sample` now treats up to 1 px past the last pixel as
  the edge, and macOS `scale_at` looks a point inward when the cursor sits exactly on a display's right/bottom
  bound. New test `retina_cursor_a_fraction_past_the_last_pixel_is_on_the_edge`.
  Files: `platform/mod.rs`, `platform/macos.rs`.
- **Slow trackpad strokes don't move the other cursor** (PR #4): `tap_callback` reads the double motion
  deltas and carries the sub-point remainder in `MOTION`, which `release()` resets. File: `platform/macos.rs`.
- No protocol change.

## P3 — Adjustable scroll speed and fine-grained Mac scroll capture

- **Scroll speed** (both directions, set on the driving computer): new `scroll_speed` preference
  (default 1.0, clamped 0.25–4), applied by `Tune::shape` to `Wheel` deltas with a carried
  sub-notch remainder so slow/small steps are never dropped. Slider in "How it feels over there",
  type in `src/Pairing.tsx`. Files: `settings.rs`, `kvm.rs` (plus test), `lib.rs`, `src/Pairing.tsx`,
  `src/Pointer.tsx`.
- **Mac scroll capture**: `platform/macos.rs` `tap_callback` now reads the fixed-point scroll deltas
  (fields 93/94) with a carried remainder, so a slow two-finger trackpad scroll is no longer read as 0
  and dropped. Falls back to the integer fields for a wheel that only fills those; `release()` resets
  the remainder. File: `platform/macos.rs`.
- Old settings JSON without `scrollSpeed` still loads (default 1.0); test
  `cursor_prefs_without_scroll_speed_still_load`.
- No protocol change. Smooth scrolling is a separate piece (P4).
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

## P4 — Smooth scrolling (both directions)

- **Setting**: new `smooth_scroll` preference (default **on**); old settings JSON without it still loads
  and keeps smooth scrolling on. Switch next to the scroll speed slider in "How it feels over there",
  type in `src/Pairing.tsx`. Files: `settings.rs` (plus test), `lib.rs`, `src/Pairing.tsx`, `src/Pointer.tsx`.
- **Sender side** (`kvm.rs` `send_session`): when smooth is on, a whole wheel notch (|d| ≥ 120 and a
  multiple of 120 on one axis, i.e. a real wheel) is split into 6 steps over ~90 ms, paced by the existing
  `select!` loop; new notches join what is pending so a fast spin never queues up lag. Trackpad deltas
  (already fine) pass through unchanged, and the wire format is untouched. New unit test
  `smooth_splitter_sums_to_the_notch_and_finishes_within_the_burst` checks that the steps add up exactly
  and that the frame count and burst time stay bounded.
- **Mac receiver** (`platform/macos.rs` `Injected::Wheel`): injects in pixel units with
  `kCGScrollWheelEventIsContinuous`, carrying the sub-pixel remainder, so apps scroll as finely as they are
  driven instead of rounding every partial tick up to a whole line. `PX_PER_NOTCH` (40 px) is a calibration
  constant to tune on a real Mac. Windows and Linux receivers already accept partial/hi-res wheel input.
- No protocol change.
## Design foundation — direction C "Cakrawala"

- New palette tokens in `src/index.css`: dark and light (follows `prefers-color-scheme`), radii for the
  20 px card / 16 px device tile / pill, calm shadows and calmer motion (no overshoot). Existing Tailwind
  names (`bg-ink`, `text-fg`, `text-accent`, …) now resolve to these tokens, so screens pick the palette up
  without being rewritten.
- Replaced Bricolage Grotesque with **Outfit**, bundled through `@fontsource-variable/outfit` (no CDN);
  removed the Bricolage package.
- Rewrote `src/Face.tsx` (the old mascot) as the Cakrawala device mark: a screen with an amber light
  rising over one edge. The exported API (`seed`, `size`, `mood`, `look`, `label`) and `Mood` type are
  unchanged, so all nine call sites still work; the moods now read as one status dot plus a one-word title
  (`ready`, `waiting`, `paired`, `offline`, `searching`).
- `src/look.ts`: the default glow colour is Amber and the runtime accent now feeds `--tk-accent`, from which
  the readable text amber is derived for both appearances.
## P2 — Tenkai identity: app icon and tray icon (direction A "Lingkar")

The chosen visual direction is C "Cakrawala"; its logo was swapped for A's expanding rings, drawn in C's
night-and-amber palette (original artwork, no third-party or anime assets).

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
- **In-app device mark** (`src/Face.tsx`): the screen-with-a-glowing-edge is replaced by the same Lingkar rings
  (centre dot, solid ring, broken ring, cursor dot) in the `--tk-accent` tokens. Props are unchanged, and the
  mood still rides a status dot plus the one-word title: `happy` closes the boundary like the tray's active
  glyph, `waiting` pulses the cursor dot, `sad` fades to `--tk-faint`, `searching` spreads rings from the centre.
- The Lingkar rings now mark only this computer: `src/Face.tsx` gains an optional `self` prop (default off) that keeps the screen-with-a-glowing-edge device mark for every other device, and `src/Home.tsx` / `src/Pairing.tsx` pass it where they show this computer.


## S1 — Home: three areas, a visible device panel, one connection check

- Split `src/Home.tsx` into three labelled areas: **Devices** (device list, action panel, screen layout),
  **Feel** (pointer preferences and the selected device's remote toggles) and **Sharing** (shared services,
  clipboard history, transfers).
- Every device tile now shows a one-word status (Paired, Waiting, Needs setup, Offline, Declined, …) with a
  colour dot, so the state no longer depends on the mascot's expression.
- Selecting a device opens a visible panel with **Control**, **Send files…**, **Take off screens**, **Wake up**
  and **Unpair**; the same actions still work in the right-click menu.
- The two diagnostic buttons became one **Check connection** that runs both the QUIC probes and the portal
  walk, and lists only the checks that failed.
- Add-by-IP is behind a "Not showing up?" disclosure under the device list.
- The phone simulator link renders only in dev builds (`import.meta.env.DEV`).
- Hard-coded `bg-white/…`, arbitrary radii and the old spring/scale motion in this file now use the Cakrawala
  tokens and calm easing; wording drops the mascot-era phrasing ("glowing edge", "Looking around…").
## Pairing, placement and the edge overlay — Cakrawala pass (S2)

- `src/Pairing.tsx`: the pairing sheet, status note, badge and the two shared buttons move onto the palette
  tokens (`rounded-card`, `shadow-pop`, `bg-fg/*` instead of white overlays); the pairing code takes the amber
  accent and the press-bounce is gone. `primaryButton`/`quietButton` keep their exports, so every screen that
  reuses them gets the calm pill too. `CursorPrefs` and the invoke()/event contract are untouched.
- `src/Calibrate.tsx`: after pairing, the map now opens an explicit guided step — "Paired · place it — where
  does <device> sit?" with one button per side (disabled when that edge is full) that places the device and
  syncs the other one; it disappears once the device has a side. The tray says "Needs a side" for paired
  devices, and the rounded tiles/radii follow `rounded-card`/`rounded-node`. Settings rows drop the
  mascot-era wording and bounce ("Edge light", "Visible", "Motion"); the selected edge light uses the user's glow colour.
- `src/BezelPortal.tsx`: the blocked-reason pill on the edge now reads `--tk-ink`/`--tk-fg` at draw time
  (refreshed on an appearance change) with a hairline, so it stays legible over a light window instead of
  being a fixed dark pill.
## S4 — Overlays, phone screens and docs

- Moved the remaining hard-coded surfaces onto the Cakrawala tokens: toggles in `src/Sharing.tsx`, transfer and
  outbox cards, clipboard rows, remote/terminal panels, the update sheet and the Android screens in
  `src/Mobile.tsx`/`src/PhoneView.tsx` now use `bg-raised`, `bg-fg/…` tracks and hovers, `line` rings, 20 px
  `card` / 16 px `node` radii, and the calm easing instead of the old spring.
- Dropped the last mascot-era motion and wording: the update sheet no longer hops, and the phone simulator says
  "past the edge" instead of the old "glowing edge".
- Docs: `docs/icon.png` (the file README links to) is now the Tenkai Lingkar app icon, copied from the
  generated `src-tauri/icons/128x128@2x.png`, and the unreferenced old screenshots and setup images were
  removed (`docs/screenshots/*`, `docs/og.png`, `docs/android-setup.*`).

## S3 — Pointer, Control, About and the title bar

- Moved the remaining hard-coded colours in `src/Pointer.tsx`, `src/Control.tsx`, `src/About.tsx` and
  `src/TitleBar.tsx` onto the Cakrawala tokens (`bg-fg/…` instead of `bg-white/…`, `text-ink` on the red
  window close hover, `rounded-card` / `rounded-node` instead of arbitrary radii), so dark and light both
  read correctly. The scroll-speed slider and the smooth-scroll switch keep working unchanged.
- Dropped the last bouncy motion and mascot-era wording: the Pointer heading is now "Pointer and scrolling" and
  the switches/sheet use `--ease-calm` instead of `--ease-spring`.
- The smooth and shortcut switches take the `--tk-knob` token and its ring, so the knob stays visible on
  the off track in light mode instead of vanishing into a white overlay.
- `About` and the phone's `Control` legend pass `self` to `Face`, so this device shows the Lingkar rings;
  the other computer in the Control legend keeps the Cakrawala device mark.
- Native window background is now transparent in `tauri.conf.json` / `tauri.macos.conf.json` (was a
  hard-coded `#05060c`), so a light window shows no dark fringe; the page paints `--tk-ink` in both
  appearances.

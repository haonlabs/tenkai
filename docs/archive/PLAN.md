# Tenkai: fork plan

Tenkai is a fork of [LOKA](https://github.com/fanrsd/LOKA) by Aufa Nirsad (Apache-2.0), cloned at upstream `8aeaeb6` (0.9.9) on branch `fork-main`. Nothing is pushed and there is no GitHub fork yet.

Goals:
1. On a Windows PC with two monitors, the cursor must reach the second monitor.
2. Make scroll speed adjustable and add smooth scrolling, in both directions (Mac→Windows and Windows→Mac).
3. Take the two Mac fixes from closed upstream PRs #3 and #4.
4. Rename to Tenkai and keep full credit to LOKA.

This document is a plan only. No code has changed yet.

---

## 1. Problem 1: the cursor never enters the second Windows monitor

### How Windows geometry flows today

| Step | Where | What it does |
|---|---|---|
| List screens | `src-tauri/src/lib.rs:1760` `screens()` | `app.available_monitors()` (tao → `EnumDisplayMonitors`/`GetMonitorInfoW`), one `Rect` per monitor in global **physical** px. |
| Being driven: session start | `lib.rs:1885-1908` (`make`, desktop) | Snapshots `screens()` into `EngineSink.screens`. The "way back" band is `Portal { monitor: kvm::bounds(&screens), .. }`, the bounding box of **all** monitors. |
| Entering | `kvm.rs:434` `Receiver::enter` | Enters on the edge of the bounding box opposite the driver's edge, then `nearest()` snaps the point onto a real screen. |
| Moving | `kvm.rs:444` `Receiver::apply` | `x += dx`, `y += dy`, then `nearest(&screens, ..)` (`kvm.rs:424`) clamps to the closest monitor. Gaps are skipped and every monitor is reachable. The cursor only returns when it is pushed past the **bounding box's** entry edge. |
| Injecting | `platform/windows.rs:337-343` `WindowsEngine::inject`, `Injected::MoveTo` | `SendInput` with `MOUSEEVENTF_ABSOLUTE \| MOUSEEVENTF_VIRTUALDESK`, normalised against `GetSystemMetrics(SM_X/Y/CX/CYVIRTUALSCREEN)`. |
| Tracking while driven | `lib.rs:2143` `track()`, block near `lib.rs:2265` | If the real cursor (`GetCursorPos`) is on the band edge and more than 3 px from `PLACED` (where the driver put it), the code assumes Windows' **own** mouse is pushing back and calls `kvm::end_sessions()`. |
| At home: portals | `platform/mod.rs:419` `free_spans`, `:450` `fit`; `lib.rs:1764` `mirror_portal`; screen-change handler at `lib.rs:2083-2120` | `free_spans` will not place a portal on an edge that touches another monitor. That check only runs **when a portal is placed**. |

The receiver logic in `kvm.rs` already covers the whole virtual desktop, not just the primary monitor, and the unit test `receiver_spans_every_monitor_but_never_their_gaps` (`kvm.rs:1419`) checks that. So the bug is in one of the platform-specific steps, not in the edge maths. Two defects can be read straight from the code, and one likely cause needs a log line to confirm.

### Root cause A (most likely): `MoveTo` is injected as absolute virtual-desktop input

- **Code:** `platform/windows.rs:337-343`.
- **Mechanism:** Positions are computed in physical px from tao's monitor rects. They are then turned into 0..65535 "normalised" units against `SM_*VIRTUALSCREEN` and sent with `MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`. When the two monitors use different scaling (for example 100% and 150%), the two sides may not use the same coordinate space. tao's monitor rects are physical only if the process is per-monitor-v2 DPI aware, and Windows' mapping of absolute normalised input on a mixed-DPI virtual desktop is a known trouble spot for KVM tools (Barrier, Input Leap and Mouse Without Borders all had "can't reach the second monitor" bugs from this). Either way, the cursor lands short of the target or snaps back onto the primary.
- **Feedback loop:** `track()` then sees `GetCursorPos` more than 3 px away from `PLACED` near the band edge and decides "this computer's own mouse pushed the way back" (`lib.rs` ~2265). That can also end the session, so the cursor looks like it bounces off the second monitor.
- **Confirm:** The fix piece logs `GetCursorPos` right after each `MoveTo`. Today's journal already prints `driven by …, entering at the … edge of [screens]` and `screens: [...]` (`%APPDATA%\dev.loka.app\logs\loka.log`). If two rects appear there, the receiver knows about both monitors and injection is the culprit.

### Root cause B (concrete): a saved portal can sit on the edge between the two monitors

- **Code:** `lib.rs:2083-2120`, the screen-change handler.
- **Mechanism:** The handler only calls `platform::refit` (when a monitor's rect changed) and `off_corners`. If the second monitor was plugged in **after** the Mac was placed on the primary's right (or left) edge, the primary's rect is unchanged. `refit` returns `None`, and the portal stays on the edge that now leads into monitor 2. `mirror_portal` (`lib.rs:1778`, `Some(e) if … p.edge == e => return true`) also keeps an existing portal as-is.
- **Effect:** When Windows is at home, moving toward monitor 2 hits the Mac's portal. With edge delay 0, or with any pause near the edge, the cursor jumps to the Mac instead of entering monitor 2. The calibration UI (`src/Calibrate.tsx:69`) shows it on the inner edge too.

### Hardening C (small): the band is the bounding box

The band (`lib.rs:1892`, `monitor: kvm::bounds(&screens)`) and `Receiver.area` span the bounding box. With monitors of different heights, parts of the entry edge are not on any screen. `nearest()` already handles that, so this is not the bug. Keep it in mind when testing a layout with a vertical offset.

### Fix

- **A:** In `Injected::MoveTo`, move with `SetCursorPos(x, y)` (physical px, the same space as tao's rects and `GetCursorPos`). Then send one relative `SendInput(MOUSEEVENTF_MOVE, 0, 0)` tagged `TAG`, so apps still get a hover/move. Explicitly make the process per-monitor-v2 DPI aware before the first monitor query, to remove the dependency on tao's internals: `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`, ignoring "already set", in `WindowsEngine` init or `keep_running()`. Log `screens` plus the post-inject `GetCursorPos` on the first move of a session, so a mismatch shows up in the journal.
- **B:** In the screen-change handler, after `refit`/`off_corners`, re-check each portal whose span overlaps another screen's touching edge. A small helper in `platform/mod.rs` reuses `free_spans` (if the portal's `[start,end]` is not inside a free span, move it with `fit(&screens, p.edge, &others)`). Journal `portal to X moved off the edge shared with screen N`. Add a unit test next to `portals_follow_their_screen_when_the_screens_change`.

---

## 2. Scroll speed and smooth scrolling

### How wheel input flows today

| Direction | Capture (driver) | Shaping | Inject (receiver) |
|---|---|---|---|
| Mac → Windows | `platform/macos.rs:526`: `SCROLL` reads the **integer** line delta (`SCROLL_AXIS1/2`, fields 11/12) × 120. A trackpad's slow scroll reads 0 and is dropped, and fast scroll comes in whole-line jumps (the same bug class as PR #4 for moves). | `kvm.rs:672` `Tune::shape`: `Wheel` passes through unchanged. | `windows.rs:359-371`: `MOUSEEVENTF_WHEEL/HWHEEL` with `mouseData = dy`. Sub-120 values are allowed (hi-res wheel). |
| Windows → Mac | `windows.rs:482-483`: `WM_MOUSEWHEEL/HWHEEL` `hiword` (120 per notch on a mouse, small values on a precision touchpad). | same | `macos.rs:408-412`: `CGEventCreateScrollWheelEvent(.., SCROLL_UNIT_LINE, ..)`, where `lines()` rounds any partial tick **up to a whole line**. Every small precision-touchpad step becomes a full line, so the scroll is too fast and coarse. |

The wire format already carries wheel input in 1/120-notch units (`InputEvent::Wheel`, `platform/mod.rs:32`), so **no protocol change** is needed.

### Where the setting lives

It goes on the **driver**, next to pointer speed: the hands are on the driver, and `Tune` is created there for every session (`lib.rs:1998`). That covers both directions on its own: when the Mac drives, the Mac's settings apply, and when Windows drives, Windows' settings apply.

- `src-tauri/src/settings.rs` `CursorPrefs`: add `scroll_speed: f32` (default 1.0, clamp 0.25–4) and `smooth_scroll: bool` (default **true**). The struct already has `#[serde(default)]`, so old settings files load unchanged.
- `src/Pairing.tsx` (the `CursorPrefs` TS type) and `src/Pointer.tsx` ("How it feels over there"): add a **Scroll speed** slider (0.25–4, log-ish steps, same `loka-range` style as Speed) and a **Smooth scrolling** switch (same switch markup as Shortcuts). Both save through the existing `set_cursor_prefs` and apply from the next crossing, like Speed.

### How it applies

- **Speed (both directions):** `Tune::new` takes `scroll_speed`. `Tune::shape` scales `Wheel { dx, dy }` with a carried remainder, exactly like `Move` (add a `wheel_rest: (f32, f32)` field). Unit test: 0.5× of two 120 notches gives 60+60, and the remainder is kept.
- **Mac capture fix (needed for both features):** `macos.rs:526` reads `kCGScrollWheelEventFixedPtDeltaAxis1/2` (fields 93/94, via `CGEventGetDoubleValueField`) × 120, carrying the fraction the way PR #4 does for moves. Trackpad scroll then arrives as fine hi-res units, and Windows scrolls smoothly from a Mac trackpad on its own.
- **Smooth, sender side (Windows mouse → Mac, Mac mouse → Windows):** When `smooth_scroll` is on and a wheel event is a whole-notch step from a real wheel (|d| ≥ 120 and a multiple of 120; trackpad deltas are already fine and pass through as they are), `send_session` (`kvm.rs:709`) splits it into ~6 frames over ~90 ms with ease-out. Use a `tokio::time::interval` branch in the existing `select!` that drains a pending-wheel accumulator. New notches add to what is pending, so fast spins never queue up lag. This keeps the receiver dumb, so a peer still on upstream LOKA benefits too.
- **Smooth, receiver side on the Mac:** `macos.rs` `Injected::Wheel` switches to `kCGScrollEventUnitPixel` (0), with `px = units × PX_PER_NOTCH / 120` and a carried remainder, and sets `kCGScrollWheelEventIsContinuous` (field 88) = 1 so apps treat it like trackpad scrolling. `PX_PER_NOTCH` is a calibration const (start around 40 px) with a `ponytail:` note. This also fixes Windows precision-touchpad → Mac being too fast.
- **Windows receiver:** no change. Sub-120 `mouseData` is already passed through. Caveat: a few legacy Win32 apps ignore partial notches until they add up to 120. Most apps (browsers, Office, Explorer) scroll smoothly.
- **Linux receiver:** already hi-res (`linux.rs:149-159`); nothing to do.

---

## 3. Mac fixes from upstream PRs #3 and #4 (closed, not merged)

Both are by **albarmuzaqi**, are small, include tests, and change no protocol.

- **#3** (`4d5ad76`): a Retina right edge never crosses. `Portal::sample` accepts up to 1 px past the last pixel (`platform/mod.rs:383`), and `scale_at` looks a point inward (`macos.rs:617`). Adds the test `retina_cursor_a_fraction_past_the_last_pixel_is_on_the_edge`.
- **#4** (`baf6b7f`): slow trackpad strokes don't move the cursor. `tap_callback` reads double deltas and carries the remainder (`macos.rs:517`), and `release()` resets it.

Take them with authorship kept: `git fetch origin pull/3/head:pr3 pull/4/head:pr4`, then `git cherry-pick 4d5ad76 baf6b7f`. If the PR branches have several commits, cherry-pick the range, or squash and add a `Co-authored-by: albarmuzaqi <…>` trailer. Credit them by name in NOTICE and README (below).

---

## 4. Attribution and rename to Tenkai (Apache-2.0)

Apache-2.0 §4 requires keeping LICENSE, keeping NOTICE, marking changed files, and keeping existing copyright notices. Upstream's NOTICE also asks for visible credit ("Based on LOKA by Aufa Nirsad (https://github.com/fanrsd/LOKA)"). §6 grants no trademark rights, which is why renaming is the right call.

**Keep as they are**
- `LICENSE`: unchanged.
- `NOTICE`: keep upstream's text **verbatim** and append:
  ```
  ----
  Tenkai
  Copyright 2026 <your name>
  Tenkai is a modified version of LOKA by Aufa Nirsad (https://github.com/fanrsd/LOKA),
  forked from LOKA 0.9.9 (commit 8aeaeb6). Includes fixes by albarmuzaqi
  (LOKA PRs #3 and #4). Changes are listed in CHANGES.md and marked in each modified file.
  ```
- `Cargo.toml`: keep `license = "Apache-2.0"` and set `repository` to the fork's URL once it exists.

**Mark modified files**
- Every file Tenkai changes gets one line at the top: `// Modified for Tenkai (2026): <what>. Original: LOKA by Aufa Nirsad.` Use `//` for Rust and TS/TSX, and `<!-- -->` for HTML and Markdown. JSON can't hold comments, so it is covered by `CHANGES.md`.
- Add a short `CHANGES.md`: one line per change and the files it touches.

**Rename to Tenkai**

| Thing | From | To |
|---|---|---|
| App name | `productName` / window `title` `LOKA` (`tauri.conf.json:3,14`) | `Tenkai` |
| Bundle id | `dev.loka.app` (`tauri.conf.json:5`) | `dev.tenkai.app` (default; any reverse-DNS you own works) |
| Binary / crate | `name = "loka"`, `loka_lib` (`Cargo.toml`), `package.json` `"name": "loka"` | `tenkai`, `tenkai_lib`, `"tenkai"` (update `main.rs` `loka_lib::run()`) |
| User-facing strings | about 220 "LOKA" mentions in `src/*.tsx`, notifications and journal text in `src-tauri/src/*.rs`, tray menu | "Tenkai", except where text credits LOKA |
| Windows lock-screen service | `LokaSecureInput`, `LOKA Secure Input\loka.exe`, pipe `loka-secure-*` (`platform/lockscreen.rs:48-66`) | `TenkaiSecureInput`, `Tenkai Secure Input\tenkai.exe`, `tenkai-secure-*` |
| Send To / Open With | `SendTo\LOKA.lnk` (`lib.rs` `install_send_to`), `Info.plist` | `Tenkai.lnk`, plist names |
| README | upstream README | new README with "**Tenkai** is based on [LOKA](https://github.com/fanrsd/LOKA) by Aufa Nirsad" near the top and a "Credits" section (LOKA, albarmuzaqi). Same for `README.id.md`. |
| Website | `docs/CNAME` (`loka.margingroup.id`), `docs/index.html` | delete `docs/CNAME`; don't publish the upstream site |
| Icon "Oka" | `src-tauri/icons/*` | Apache-2.0 allows keeping it, but a fork with its own name should have its own icon (optional, later) |

**Keep the same on purpose (compatibility)**
- ALPN `b"loka/2"` and the cert SAN `"loka"` (`network/secure.rs:38,124,280`), and the discovery port 53318 / wire format.
- Changing these would stop Tenkai from talking to an upstream LOKA peer. They are protocol identifiers, not branding. Add a comment saying why they stay.

**Must change, or upstream overwrites the fork**
- **Auto-update:** `tauri.conf.json:24-26` points the updater at **upstream's** `latest.json`, signed with upstream's key. A Tenkai build would "update" itself back to LOKA.
- Remove that endpoint and pubkey (or point them at your own releases and key later).
- Make `About.tsx`'s `REPO` and its releases fetch point at the fork, or hide that block.
- Drop `codemagic.yaml` and `scripts/release.mjs`, or retarget them.

**Side effects to know**
- A new bundle id means a new data folder: pairings, layout and identity start fresh, so pair Tenkai↔Tenkai again.
- Both apps bind UDP 53318, so **uninstall LOKA** on both machines before installing Tenkai.

---

## 5. Work pieces

Order: **P0 first** (it touches names in many files, so later pieces rebase cleanly on top of it). P1, P2 and P3 are independent of each other after P0. P4 comes after P3 (same files).

Toolchain note: this Mac has **no Rust toolchain** yet (`cargo` not found). Windows-only code (`platform/windows.rs`, `lockscreen.rs`) cannot be fully built on the Mac. Build and run it on the Windows PC (rustup, VS Build Tools and WebView2), or push the fork to a private GitHub repo so the existing `.github/workflows/ci.yml` (windows-latest: `npm run build` + `cargo test`) runs.

### P0: Setup and rebrand to Tenkai
- **Files:** `tauri.conf.json`, `Cargo.toml`, `Cargo.lock` (regenerated), `main.rs`, `package.json`, `package-lock.json`, `index.html`, `Info.plist`, `src/*.tsx` (strings, `About.tsx` REPO/updater UI), `src-tauri/src/*.rs` (strings, `lockscreen.rs` service names, `lib.rs` Send To), `NOTICE` (append), `README.md` / `README.id.md` (rewrite with credit), new `CHANGES.md`, delete `docs/CNAME`, drop or retarget `codemagic.yaml` and `scripts/release.mjs`.
- **Also:** disable the updater endpoint, and add a comment on the kept protocol ids.
- **Before:** install rustup and Xcode CLT on the Mac.
- **Verify:**
  - `npm ci && npm run build`, `cargo test --manifest-path src-tauri/Cargo.toml` (Mac).
  - `npm run tauri build` makes `Tenkai.app`. It launches, shows "Tenkai", and About doesn't offer a LOKA update.
  - `grep -ri loka` leaves only credits and protocol ids.
  - On the Windows PC: build and launch once.
- **Needs real hardware:** no (one smoke launch per OS).

### P1: Mac Retina edge and slow trackpad (upstream PRs #3 and #4)
- **Files:** `platform/macos.rs`, `platform/mod.rs`, plus a header mark, `CHANGES.md` and the NOTICE credit.
- **Before:** P0.
- **Verify:**
  - `cargo test` (includes the PR's new test).
  - On the real Mac + PC: push the Mac cursor into a right-edge portal on a Retina display with the trackpad and confirm it crosses repeatedly. Slow trackpad strokes move the PC cursor.
- **Needs real hardware:** Mac with Retina + Windows.
- Both PRs are merged into one piece because each is under 10 minutes.

### P2: Windows dual-monitor fix (problem 1)
- **Files:** `platform/windows.rs` (`MoveTo` via `SetCursorPos` + zero relative move, explicit PMv2 DPI awareness, one-line post-inject journal), `lib.rs` (screen-change handler re-validates inner-edge portals), `platform/mod.rs` (helper + unit test), `Cargo.toml` (`windows-sys` feature `Win32_UI_HiDpi` if needed).
- **Before:** P0. Ideally also get the current `loka.log` from the Windows PC first (see ❓ in the report) to confirm A vs B.
- **Verify:**
  - `cargo test` (new portal-on-shared-edge test).
  - Windows CI or a local build.
  - **Real setup:** Mac + Windows with 2 monitors, ideally at different scaling. Mac drives: the cursor goes from primary into monitor 2 and back, then across the far edge back to the Mac. Repeat with monitor 2 on the left and on the right, and with a vertical offset. Windows at home: moving into monitor 2 never jumps to the Mac. Unplug and replug monitor 2 and check the journal shows the portal being moved off the shared edge.
- **Needs real hardware:** yes, this one can't be verified without it.

### P3: Adjustable scroll speed + Mac scroll capture fix
- **Files:** `settings.rs` (`scroll_speed`), `kvm.rs` (`Tune` scales `Wheel` with remainder, plus a unit test), `lib.rs:1998` (pass it to `Tune::new`), `platform/macos.rs:526` (fixed-point scroll deltas), `src/Pairing.tsx` (type), `src/Pointer.tsx` (slider).
- **Before:** P0. Independent of P1 and P2, though P1 also touches `macos.rs`, in a different function.
- **Verify:**
  - `cargo test` (wheel scaling test, and old settings JSON still loads).
  - `npm run build`.
  - Real: in each direction, set 0.5× and 2× and compare scrolling a long page. A slow two-finger trackpad scroll on the Mac now moves Windows pages.
- **Needs real hardware:** Mac + Windows for the feel; the logic is unit-tested.

### P4: Smooth scrolling (both directions)
- **Files:** `settings.rs` (`smooth_scroll`), `kvm.rs` `send_session` (notch splitter with interval drain, plus a unit test on the splitter), `platform/macos.rs` `Injected::Wheel` (pixel units, continuous flag, `PX_PER_NOTCH`), `src/Pairing.tsx` and `src/Pointer.tsx` (switch).
- **Before:** P3.
- **Verify:**
  - `cargo test` (a splitter test: the sum of the frames equals the input, and the frame count and timing are bounded).
  - Real:
    - Windows mouse wheel → Mac: smooth, not line jumps, and speed is still adjustable.
    - Windows precision touchpad → Mac: no longer too fast.
    - Mac mouse wheel → Windows: smooth in Chrome and Explorer.
    - Toggle off: back to notch steps.
  - Tune `PX_PER_NOTCH` on the real Mac.
- **Needs real hardware:** yes.

| Piece | After | Hardware needed |
|---|---|---|
| P0 Rebrand + setup | – | smoke launch only |
| P1 PRs #3/#4 | P0 | Retina Mac + PC |
| P2 Dual monitor | P0 | Mac + 2-monitor PC |
| P3 Scroll speed | P0 | Mac + PC (feel) |
| P4 Smooth scroll | P3 | Mac + PC |

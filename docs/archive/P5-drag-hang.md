# P5: Windows hang and hidden cursors (diagnosis, 2026-12-09)

No code was changed. Line numbers are from the working tree during the rename, so they may drift a few lines. Paths are under `src-tauri/src/`.

## Bottom line

- **The trigger of today's hang is not proven.** The file drag may not be it (see "The new Windows log").
- **Proven from code:** the Mac cannot tell a stuck Windows app from a healthy one while QUIC still answers, so it keeps the cursor hidden and the input captured.
- **Proven from code and library source:** a file drag arriving on Windows stops the tray (Quit included) and can pile up blocked background tasks for as long as the drag lasts.
- P5 should therefore fix both of those, and add hang detection that logs which thread stopped.

## Timeline (UTC, Windows clock is about 0.55 s ahead of the Mac)

| Time | Mac log | Windows log |
|---|---|---|
| 02:19:09 | driving | monitor 2 hot-plugged during a driven session |
| 02:20:38 to 02:23:00 | 4 more sessions | all logged normally with both screens |
| 02:23:08 | crossing | `driven by` (02:23:09) |
| 02:23:27 / 31 | nothing | `lost` Mac, then `heard` again. **Last line** |
| 02:23:59 | `sending stopped by peer: error 0` | nothing |
| 02:24:26 to 40 | crossing, `back` | nothing |
| 02:24:47 | crossing with a file drag | nothing |
| ~02:25:09 | last discovery packet heard | |
| 02:25:12 | `timed out` | |
| 02:25:21 to 02:27:17 | retries, all `HostUnreachable` (handshake never completes) | |
| 02:27:37 | `driven by the Windows PC` (Windows drives the Mac) | nothing |

## The new Windows log

The log ends at 02:23:31. Two readings:

**A. Windows was already stuck before the drag.** Fits: no line for the 02:23:08 session ending, none for 02:24:26 or 02:24:47. `back from the Windows PC` at 02:24:40 does not contradict this: the Mac logs `back` for any clean end, including Ctrl+Alt+Esc and double Ctrl, with no answer from Windows (`kvm.rs:710-836`).

**B. The pasted text is an older snapshot or cut short.** Fits better on two points:
- At 02:27:37 Windows drove the Mac, so LOKA was running again on Windows. A complete log would show that restart and a `crossing to` line. It shows neither.
- `sending stopped by peer` at 02:23:59 means Windows dropped the session stream. The code that drops it logs `kvm: driven session ended` right after.

**Needed to decide:** a fresh copy of `%APPDATA%\dev.loka.app\logs\loka.log` and `loka.1.log`, copied from disk now.

### Could the screen change or the discovery flap block anything?

- **Hot-plug (02:19:09):** no sign of it. Six sessions worked afterwards. It leaves stale `screens` in the running session (PLAN.md cause B, piece P2).
- **Discovery lost/heard:** no. It only writes log lines and emits a non-blocking event (`lib.rs:2066-2077`, `1386-1405`). It does suggest flaky Wi-Fi or multicast.

### What could stop the session loop, the logger and the tray together

1. **A blocked log write.** `journal.rs:46-62`: `eprintln!` and a global `LOG` mutex. Tray Quit logs **before** it exits (`lib.rs:1643-1645`), and session setup logs while holding the app state lock (`lib.rs:1894-1899`). One stuck write would stall all three. I found nothing that makes the write block; this is possible, not shown.
2. **App state lock held across a main-thread call.** `report()` takes the lock (`lib.rs:176`) and then calls `outer_position()` (`lib.rs:195`), which waits for the main thread. If the main thread wants the same lock, both wait forever. Real deadlock, but only when a diagnostics report is requested (for example by the Mac).
3. **Network or whole-machine stall.** A stuck app cannot stop ping, because Windows answers ping itself. Either Windows Firewall blocks ping anyway (the default on many PCs; test while healthy) or the network dropped around 02:25:09. A dropped network alone explains `timed out`, `lost` and `HostUnreachable`, but not the dead tray.

## 1. File drag onto Windows: path and block candidates

Path: Mac `lib.rs:1536` `hand_off_drag` → `Msg::Drag` → Windows `kvm.rs:1297` → `lib.rs:1081` → `hold_drag` `lib.rs:1562` → `carry.rs` → `carry_out` `lib.rs:1595-1601` → `run_on_main_thread` → `platform/vdrag_windows.rs:32` `SHDoDragDrop`. Files arrive on separate connections (`network/transfer.rs`).

| # | Candidate | Where | Confidence |
|---|---|---|---|
| 1 | `SHDoDragDrop` runs on the Tauri main thread, **inside** tao's event handler. tao buffers every later main-thread request until the handler returns, so tray menu events and `run_on_main_thread` wait for the drag to end. | `vdrag_windows.rs:32`, `lib.rs:1598-1601` (also `drag::start_drag` `lib.rs:1590`); tao 0.37.2 `event_loop/runner.rs:216-222` | Confirmed in source |
| 1b | The drag may never end: the injected button-down lands on a non-activating overlay whose input window belongs to WebView2, so the drag loop may never see the button-up. | `lib.rs:1562-1568` | Guess, needs Windows |
| 2 | While 1 is running, background tasks that ask the main thread a question wait with **no timeout**: watchdog `screens()`, tracker and `hold_drag` `window.hwnd()`, and `refresh_tray` when a session ends (which also stops new sessions being accepted). | `lib.rs:2084`; `platform/windows.rs:153` (from `lib.rs:2320`, `1565`); `lib.rs:1049` → `1731-1735` | Confirmed (tauri-runtime-wry `getter!` is a plain `recv()`) |
| 3 | State lock held across a main-thread call. | `lib.rs:176-195` | Confirmed, rare trigger |
| 4 | Virtual file `Read` runs on the UI thread and waits for network bytes (pumping messages, up to 30 s per stall). Slow, not permanent. | `vdrag_windows.rs:195-225`, `carry.rs` `STALL` | Confirmed, minor |
| 5 | Synchronous clipboard calls inside the session loop can wait on another hung app. | `kvm.rs:1162`, `platform/mod.rs:230-250` | Possible |

I found no lock held across a network write, and KVM writes have a 1 s timeout (`kvm.rs:828`). Candidates 1 and 2 block only a handful of tokio workers, so they do not by themselves explain QUIC and discovery going silent.

## 2. Why the Mac kept its cursor hidden

**a. While the session was "alive" (confirmed).** `kvm.rs:710-836` `send_session` ends only on a frame from the peer, a failed write, or the 3 s QUIC idle timeout (`network/secure.rs:43`). QUIC keep-alives are answered by the network task, not by the Windows session loop. Writes of 9-byte frames just fill the buffer. So a stuck Windows app holds the Mac: cursor hidden (`platform/macos.rs:225-241`), input swallowed. This also covers a new session whose `Enter` is queued but never picked up.

**b. After `timed out` at 02:25:12 (not explained).** The code does call `stop_capture` (`kvm.rs:835` → `platform/macos.rs:370`, `243`) before logging that line. The repeated crossings show the mouse was free again. If the cursor stayed invisible, `CGDisplayShowCursor` did not take effect. The Mac logs nothing there and never checks the result (`macos.rs:237`).

**The Windows cursor.** LOKA blanks Windows cursors only while Windows is *driving* (`platform/windows.rs` `start_capture` → `hide_cursors`). The Mac log shows no such session in this window, so LOKA's hide does not explain it. A stuck OLE drag controlling the cursor is a guess.

## 3. Why tray Quit did nothing

The menu click is delivered as an event to the main thread (`lib.rs:1643-1646`). If the main thread is inside a drag, the event is buffered (candidate 1), and `app.exit(0)` would be queued the same way. The same symptom follows from a deadlocked state lock (candidate 3) or a stuck log write. **Check:** no `quit from the tray` line in the Windows log means the handler never ran.

## 4. Fixes (piece P5, after P0)

In order of value.

| Fix | Change | Files |
|---|---|---|
| **F1. App-level heartbeat** | The driven session sends a frame on every 1 s tick (the first tick is immediate); the driver ends the session if none arrives for 3 s. Reuse `Msg::Lock { on: false }`, which drivers already ignore, so no new wire tag. Both computers need the P5 build. Add a test: a peer that accepts and then says nothing releases capture within 3 s. | `kvm.rs` |
| **F2. Mac cursor restore** | In `release()`, show until `CGCursorIsVisible()` (capped), and log `capture stopped, cursor visible: …`. The 2 s watchdog re-shows it if not driving and still hidden. | `platform/macos.rs`, `lib.rs` |
| **F3. Never wait on the main thread from tokio** | Post `refresh_tray` and `set_click_through` bodies with `run_on_main_thread`; get screens in the watchdog without blocking its loop; in `report()` read window geometry before taking the lock. | `lib.rs`, `platform/windows.rs` |
| **F4. Drag off the main thread** | Run the Windows drag (both paths) on its own STA thread with its own small window under the cursor, kept pumping until the copy ends. Give it an `IDropSource` that cancels once the driven session is gone and the button is up. This also fixes tray Quit during a drag. | `platform/vdrag_windows.rs`, `carry.rs`, `lib.rs` |
| **F5. Watchdog (Windows)** | A plain `std::thread` (not tokio) pings the tokio runtime and the main thread every 2 s with a 10 s limit. On failure: write `HANG: runtime` or `HANG: main` to a separate `hang.log` (so a stuck logger cannot block it), restore cursors, release held buttons, start a new copy of the app and exit. Needs F4 first, or a normal long drag looks like a hang. | `lib.rs`, `platform/windows.rs` |

Together: F1 + F2 mean a stalled peer cannot keep the Mac cursor; F5 means a stalled Windows app cannot keep its own.

If only one thing ships first: F1, plus the `HANG:` logging part of F5, because that names the real trigger next time.

## What the Windows log would confirm

| Line | Meaning |
|---|---|
| Anything after 02:23:31, or a startup around 02:27 | Reading B: not stuck at 02:23:30 |
| `kvm: driven session ended…` near 02:23:59 | Session loop was alive then |
| `no longer driven by` followed by no further sessions | Stuck in `refresh_tray` (candidate 2) |
| `drag:`, `streamed drag:`, `drag manifest:` | The drag code actually ran |
| No `quit from the tray` | Main thread never handled the click |
| `heard` / `lost` lines after 02:25 | Process alive, network is the problem |
| `watchdog: cleared the session` | Session loop stalled but the watchdog survived |
| `capture stopped…`, `dead-man switch`, `crossing to` | Windows was driving, which would explain its hidden cursor |
| `this computer's own mouse pushed the way back`, `lock screen or administrator prompt` | Why Windows ended the 02:22:10 and 02:23:59 sessions (the `error 0` on the Mac is likely a harmless race with the `Return` frame) |

Also useful: Windows Event Viewer → Application, "Application Hang" entry for LOKA around 02:25.

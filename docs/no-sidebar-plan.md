# No-sidebar plan: Tenkai GPUI app in the LOKA layout

Status: plan only, no code yet. Base commit: `058f083` on `main`.

## The design

- The design source is the FigCraft file `~/Documents/workspace/uiux/tenkai/tenkai.figcraft`, page **Screens** (saved Dec 11 04:32).
- PNG exports of each screen are in [`docs/no-sidebar-design/`](no-sidebar-design/). Component specs are in [`docs/no-sidebar-design/components/`](no-sidebar-design/components/).
- Every piece below names the PNG it must match. Open it before writing code.

| PNG | What it shows |
|---|---|
| `a01-first-run.png` | Devices tab with no device yet: "Looking for other computers…" card and the open add-by-IP form |
| `a02-devices.png` / `a02-devices-light.png` | Devices tab with one device selected: tiles, then the device panel |
| `a03-pairing-waiting.png` | Devices tab while a pair request is out: hint line with the code, a tile reading "Waiting", the transfer card |
| `a04-feel.png` / `a04-feel-light.png` | Feel tab: Pointer and scrolling card, Edge light card |
| `a05-sharing.png` / `a05-sharing-light.png` | Sharing tab: This computer shares card, Recent clipboard card, the transfer card |
| `a07-pair-request.png` | Incoming pair request sheet |
| `a08-about.png` | About sheet |
| `a09-update-prompt.png` | Update sheet |
| `a10-send-to.png` | Outbox ("Send 2 items to…") sheet |
| `a11-terminal.png` | Terminal, full window |
| `a12-using-another-device.png` | The "Using HAONBOOK · ⌃⌥Esc to return" pill |
| `a13-tray-menu-*.png` | Tray menu, unchanged. No piece needed. |

### How navigation works

- There is no sidebar.
- One centred 704 px column holds a header row: this computer's mark and name on the left, three pill tabs (**Devices · Feel · Sharing**) in the middle, and an **About** text button on the right.
- Everything a sidebar route used to show now lives in one of three places:
  - Inside one of the three tabs.
  - Inside the selected device's panel on the Devices tab.
  - In a sheet over the window: About, Update, Outbox, Pair request.
- Terminal takes over the whole window and has a Close button.
- Two things float over every tab: the transfer card (bottom right) and the "Using … / Locked" pill (bottom centre).

### Where each old route goes

| Old `Route` | New place |
|---|---|
| Home, Devices | Devices tab |
| AddHost | "Not showing up?" disclosure on the Devices tab |
| Calibrate | "Where it sits" in the device panel. The look controls move to Feel → Edge light. |
| Remote | "From <device>" in the device panel |
| Checks | "Check connection" in the panel footer. Permissions move to About. |
| Pairing | The tile reads "Waiting" and the hint line shows the code. The incoming request is a sheet. |
| Portal (page) | Feel → Edge light. The doorway list is dropped: the panel shows the placement. |
| Pointer | Feel tab |
| Sharing, ClipHistory | Sharing tab |
| Transfers | Floating transfer card |
| Outbox, About, UpdatePrompt | Sheets |
| Terminal | Full-window screen |
| Mark | Debug-only screen, reached with `TENKAI_ROUTE=marks`. Never linked from the UI. |

## Tokens every piece uses

`crates/tenkai-app/src/theme.rs` already holds the design's palette, so do not add colours. Read them from `Theme`; never hard-code hex values.

| Token | Dark | Light | `Theme` field |
|---|---|---|---|
| Window background | `#070A12` | `#F4F6FA` | `ink` |
| Card / tile surface | `#0F1420` | `#FFFFFF` | `raised` |
| Text | `#E8EDF7` | `#101522` | `fg` |
| Secondary text | `#8B96AB` | `#5A6378` | `muted` |
| Captions, notes | `#6B7488` | `#7B8396` | `faint` |
| 1 px borders, dividers | `#E8EDF7` at 8% | `#101522` at 10% | `line` |
| Accent (toggle on, slider fill, glow) | `#FFB23E` (follows the chosen edge-light colour) | same | `accent` |
| Accent text (pair code, rings) | `#FFC978` | darker mix | `accent_text` |
| Danger | `#FF8C7A` | `#B3261E` | `danger` |
| Hover / quiet fill | | | `wash(0.06)` and `wash(0.08)` |
| Shadows | | | `card_shadow` for cards, `pop_shadow` for sheets, the transfer card and the pill |

**Type:**
- Display font is `tenkai_app::fonts::DISPLAY` (Outfit):
  - 34 bold: pair code.
  - 26 bold: sheet titles.
  - 24 bold: card titles on Feel and Sharing.
  - 19 semibold: area headings.
  - 17 semibold: device names in the panel and header.
- Text uses the system font:
  - 15: hint line.
  - 14: body and controls.
  - 12: notes, status and captions.
- Mono only for IP addresses and the terminal.

**Shape:**
- Radius 16 for tiles and rows (`theme.node_radius()`).
- Radius 20 for cards and sheets (`theme.card_radius()`).
- Full radius for buttons, pills and tabs.
- A card is `raised` + 1 px `line` border + `card_shadow`, with 20–28 px padding.
- A sheet is `pop_shadow` over a scrim of `ink` at 70%. GPUI has no backdrop blur, so skip the blur.

**Buttons** (`components/buttons.png`), all built from `tenkai_app::ui::Button`:
- Primary: `fg` fill, `ink` text.
- Secondary: 1 px `line` ring, `fg` text.
- Quiet: text only, `muted` colour.

**Pills** (tabs, edge picker, Visible/Motion choices; see `components/radio-pills.png` and `components/tabs-new-same-pills.png`):
- Selected: `fg` fill, `ink` text.
- Unselected: `wash(0.06)` fill, `muted` text.
- Height 32, padding 14.

**Other components:**
- Toggle: `ui::Toggle` (`components/toggle.png`).
- Slider: `ui::Slider` (`components/slider.png`).
- Key caps: `components/key.png`.
- Status dot + word: `components/status.png`.

**Window geometry** (from the design file):
- Window 1100×720, title bar 28.
- Content column 704 wide, centred, 24 px top padding.
- Header row is 40 tall, with 20 px below it.
- Two-card rows have a 16 px gap: Feel uses 332 + 356, Sharing uses 400 + 288.

## How to verify (every piece)

- Run `cargo build -p tenkai-app`.
- Run `cargo clippy -p tenkai-app -- -D warnings`.
- Run `cargo test -p tenkai-app`.
- Launch a debug build with `TENKAI_APPEARANCE=dark|light` and `TENKAI_ROUTE=<name>`. After P1 the names are `devices`, `feel`, `sharing`, `about`, `update`, `outbox`, `terminal` and `marks`.
- Screenshot your screen in both appearances and compare it with its PNG.
- Change only the files your piece lists. If another file has to change, stop and say so.

## Pieces

Order:

```
P1 (alone, first)
 └─► P2 ─ P3 ─ P4 ─ P5 ─ P6 ─ P7 ─ P8 ─ P9   (all parallel: no two share a file)
      └─► P10 cleanup (alone, last, after all of P2–P9 have landed)
```

| Piece | What | Files (all under `crates/tenkai-app/src/`) | Needs | Parallel with |
|---|---|---|---|---|
| P1 | Shell, tabs, navigation model | `state.rs`, `main.rs`, `windows/overlay.rs`, `views/mod.rs`, `views/home.rs`, plus one-line call-site edits in `views/{about,outbox,update_prompt,terminal,devices,remote,portal}.rs` and stubs in `views/{calibrate,remote,checks}.rs` | — | nothing (runs alone) |
| P2 | Devices tab: tiles, empty state, add by IP, panel frame | `views/devices.rs`, `views/add_host.rs` | P1 | P3–P9 |
| P3 | Panel: "Where it sits" | `views/calibrate.rs` | P1 | P2, P4–P9 |
| P4 | Panel: "From <device>" | `views/remote.rs` | P1 | P2, P3, P5–P9 |
| P5 | Panel: Check connection, plus the pair-request sheet | `views/checks.rs`, `views/pairing.rs` | P1 | P2–P4, P6–P9 |
| P6 | Feel tab | `views/pointer.rs`, `views/portal.rs` | P1 | P2–P5, P7–P9 |
| P7 | Sharing tab and the transfer card | `views/sharing.rs`, `views/clip_history.rs`, `views/transfers.rs` | P1 | P2–P6, P8, P9 |
| P8 | About and Update sheets | `views/about.rs`, `views/update_prompt.rs` | P1 | P2–P7, P9 |
| P9 | Outbox sheet and Terminal screen | `views/outbox.rs`, `views/terminal.rs` | P1 | P2–P8 |
| P10 | Cleanup: dead pages, tests, final screenshots | any of the above (deletions only), `state.rs` tests | P2–P9 | nothing (runs alone) |

The title bar (`views/title_bar.rs`) and tray already match the design, so they have no piece.

---

### P1: Shell, tabs, navigation model

**Match:** the header row and column of `a02-devices.png`; the sheet scrim of `a08-about.png`; the pill of `a12-using-another-device.png`.

**Files:**
- `state.rs`, `main.rs`, `windows/overlay.rs`, `views/mod.rs`, `views/home.rs`.
- One-line call-site edits in `views/{about,outbox,update_prompt,terminal,devices,remote,portal}.rs`.
- New stub functions in `views/{calibrate,remote,checks}.rs`.

**Needs:** nothing. **Runs alone.** Every other piece starts from its commit.

**Brief:**

1. **Navigation state** (`state.rs`): replace the 17-variant `Route` with two enums.
   - `pub enum Tab { Devices, Feel, Sharing }`.
   - `pub enum Sheet { About, Update, Outbox, Terminal, #[cfg(debug_assertions)] Marks }`.
   - On `AppState`, add `tab: Tab` (default `Devices`) and `sheet: Option<Sheet>`. Remove `route`.
   - Add methods `show(tab)` (also closes the sheet), `open(sheet)` and `close_sheet()`.
   - Keep a `parse(name)` for `TENKAI_ROUTE` that returns either a tab or a sheet. Map old names onto new places so existing scripts keep working:
     - `home`, `devices`, `pairing`, `checks`, `calibrate`, `add-by-ip`, `remote` → Devices.
     - `pointer`, `portal` → Feel.
     - `sharing`, `clip-history`, `transfers` → Sharing.
     - `about`; `update` / `update-prompt`; `outbox`; `terminal`; `marks` → the sheet of the same name.
   - `Event::Outbox` → `open(Sheet::Outbox)`. A launch with files in the outbox also starts on that sheet.
   - `Event::PairRequest` no longer changes the route: the pair-request modal already covers the window.
   - Update the tests in `state.rs` to match. The prompt test should now assert that a prompt was queued.
2. **Call sites** (one-line edits; nothing else in those files):
   - `go(Route::Home)` → `close_sheet()`.
   - `go(About)` → `open(Sheet::About)`.
   - `go(UpdatePrompt)` → `open(Sheet::Update)`.
   - `go(Terminal)` → `open(Sheet::Terminal)`.
   - `go(Pairing)` / `go(Checks)` / `go(Calibrate)` → `show(Tab::Devices)`.
   - `windows/overlay.rs`'s demo `Route::Portal` → `show(Tab::Feel)`.
   - `main.rs`'s tray "About" → `open(Sheet::About)`.
   - The `TENKAI_ROUTE` / `TENKAI_TERMINAL_DEMO` hooks → the new `parse`.
3. **Shell** (`views/mod.rs`):
   - Delete `sidebar`, `section_label`, `nav_item` and the 24 px status footer.
   - Render the title bar first. Then:
     - If `sheet == Some(Terminal)`: the terminal view fills the rest of the window.
     - Otherwise: a scroll area (`overflow_y_scroll`, background `ink`) holding a 704 px column centred with `mx_auto`, with 24 px top and 32 px bottom padding. In it go `home::render(...)` and three overlays.
   - The three overlays, all `absolute`:
     - (a) `transfers::render` pinned 20 px from the bottom-right of the window, so it floats over every tab.
     - (b) The kvm/lock/notice pill (move `kvm_strip` from home.rs here or keep it in home.rs and export it), centred 20 px from the bottom.
     - (c) Sheets: About/Update/Outbox/Marks render inside a sheet frame:
       - A full-window scrim of `ink` at 70%; clicking it or pressing Esc calls `close_sheet()`, except for Update.
       - A centred card: `raised`, radius 20, `pop_shadow`, 1 px `line` border, `max_h` 650 with its own scroll.
       - Width 448 for About, 384 for Update and Outbox, 760 for Marks.
       - The sheet content draws its own title and Close.
   - `pairing::prompt_modal` stays the last child, as now.
4. **Header and tabs** (`views/home.rs`): rewrite the file. The header row is 40 tall with a 12 px gap:
   - `devices::self_mark` at 34 px.
   - Name (Outfit 15 semibold, `fg`) over "This computer" (12, `muted`).
   - A flexible spacer.
   - Three pill tabs, centred in the row: selected = `fg` fill + `ink` text, others = `wash(0.06)` + `muted` text, 32 tall, 14 px padding, 14 px text.
   - A spacer, then **About** as a quiet button that opens `Sheet::About`. Show a 6 px `accent` dot on it while an update is available (`state.update` / the about snapshot).
   - 20 px below the header comes the tab body:
     - **Devices:** `devices::devices_section(...)` then `add_host::disclosure(...)`.
     - **Feel:** a row with `pointer::render` then `portal::render`.
     - **Sharing:** a row with `sharing::render` then `clip_history::render`.
   - Delete the 12 pill links and `panel_link`.
5. **Stubs for the panel slots** (so P2–P5 can work at the same time):
   - Add to `views/calibrate.rs`: `pub fn placement(state: &Entity<AppState>, fingerprint: &str, window: &Window, cx: &Context<Shell>) -> AnyElement`.
   - Add to `views/remote.rs`: `pub fn controls(state: &Entity<AppState>, fingerprint: &str, cx: &Context<Shell>) -> AnyElement`.
   - Add to `views/checks.rs`: `pub fn connection(state: &Entity<AppState>, fingerprint: &str, cx: &Context<Shell>) -> AnyElement`.
   - Each stub returns `div().into_any_element()`.
   - Leave the old page `render` functions alone (later pieces delete them).
   - It is fine if `devices_section` does not call the stubs yet: P2 does that.

**Done when:**
- No sidebar and no footer.
- The tabs switch.
- About opens as a sheet and closes with Esc and with a scrim click.
- Every `TENKAI_ROUTE` name above opens the right place.
- Build, clippy and tests pass.

---

### P2: Devices tab (tiles, empty state, add by IP, panel frame)

**Match:** `a01-first-run.png`, `a02-devices.png` (+ light), `a03-pairing-waiting.png`, `components/device-tile.png`.

**Files:** `views/devices.rs`, `views/add_host.rs`.

**Needs:** P1. **Parallel with** P3–P9.

**Brief:**

1. **`devices_section`:**
   - At the top, the 15 px `muted` hint line (max ~56 characters wide). Keep the text `intro_text` already chooses, for example "Check that the other device shows 482 913, then accept there." in `a03`. Hide it when nothing is happening and a device is selected (as in `a02`).
2. **Tiles** (`peer_tile`, `offline_tile`):
   - 120 wide, 16 px radius, mark 68 px, name 14 semibold, then a status dot and word at 12 px (`components/status.png`).
   - The selected tile gets a `raised` background and an `accent` 2 px ring around the mark (`a02`, HAONBOOK).
   - Tiles wrap with a 16 px gap.
   - Right-click keeps the existing in-window `context_menu`.
3. **Empty state** (`empty_state`): one card per `a01`: `raised`, radius 20, padding 24. Inside: self mark at 56 with the searching mood, "Looking for other computers…" (Outfit 17 semibold), and "Open Tenkai on the other computer. Every computer running it shows up here." (14, `muted`).
4. **"Not showing up?"** (`add_host.rs`):
   - With devices present, it is a quiet text button right-aligned under the tiles (`a02`) that toggles the form.
   - With no devices, the form shows open under the empty card (`a01`): a 12 px `faint` explanation, a mono IP field (pill, `wash(0.06)`), a secondary "Add" button, and "This device's address: <ips>" with the IPs in mono `fg`.
   - Delete `add_host::render` (the old page).
5. **Panel** (`selected_panel`): a card (`raised`, radius 20, 1 px `line`, padding 20) 12 px under the tiles.
   - **Header row:**
     - Mark at 44, the name in Outfit 17 semibold, and "Windows · ● Paired" at 12 `muted`.
     - On the right: **Control** (primary, disabled until it can control), **Send files…** (secondary), **Terminal** (secondary: `state.remote.select(fp)` then `open(Sheet::Terminal)`), and **⋯** (secondary, round). **⋯** opens the existing `context_menu` with Wake up / Take off screens / Unpair.
     - For an unpaired device the panel shows only **Pair…**.
   - A 1 px `line` divider.
   - **Body:** two columns split by a 1 px vertical `line`, with 24 px padding inside each.
     - Left: a "Where it sits" label (12 `faint`) over `calibrate::placement(state, fp, window, cx)`.
     - Right: a "From <alias>" label over `remote::controls(state, fp, cx)`.
     - Pass `window` down; change `devices_section`'s signature if needed and update its one caller in `home.rs`. That one-line edit is allowed.
   - A 1 px divider.
   - **Footer:** `checks::connection(state, fp, cx)`, then the hint "Move the pointer past the right edge to use HAONBOOK. ⌃⌥Esc brings it back." (12 `faint`; the edge and key come from the portal and the OS).
   - Offline or setup notes (`state_reason`) sit above the footer as they do now.
6. **Delete** `devices::render` (the old Devices page), `heading` and the `Route` import.

**Done when:** the four PNGs match in dark and light, with no device, one waiting, and one selected and paired.

---

### P3: Panel "Where it sits"

**Match:** the left column of the panel in `a02-devices.png`; `components/radio-pills.png`; `components/slider.png`.

**Files:** `views/calibrate.rs` only.

**Needs:** P1. **Parallel with** P2, P4–P9.

**Brief:** implement the `placement(state, fingerprint, window, cx)` stub P1 left. Reuse what the file already has: `layout`, `slot`, `first_fit`, `snap`, `put`, `run_portal`, `pair_then_place`, `map_screen`, `placed_tile`.

- **A mini desk map**, about 300×80:
  - This computer's screens drawn to scale: rounded 8, `wash(0.04)` fill, 1 px `line`, the screen number centred in 11 `faint`.
  - The selected device as a 48×48 chip (radius 10, `accent` 1 px ring, the device mark inside) beside the edge it sits on.
  - A 3 px `accent` bar on that edge, the length of its reach.
  - Dragging the chip along or around the map may stay (reuse the existing drag) but is not required.
- **Under the map:** four pills, **Left · Top · Bottom · Right**. The selected pill is `fg`/`ink`; the others are `wash(0.06)`/`muted`. Clicking one moves the portal to that edge with `first_fit`, then `put`.
- **Then "Size"** (12 `muted`) with a `ui::Slider` over the portal's reach along the edge. Save it the way the old resize handles do.
- **A device with no place yet:** the map shows no chip and the pills are all unselected. Clicking one places the device.
- **Unpaired devices:** return nothing (P2 shows only Pair…).
- Leave the old `render` and `look_screen` in place: P6 copies the look controls from `look_screen`, and P10 deletes both.

**Done when:** the four pills and the slider move the real glow on the screen edge, and the map follows.

---

### P4: Panel "From <device>"

**Match:** the right column of the panel in `a02-devices.png`; `components/toggle.png`.

**Files:** `views/remote.rs` only.

**Needs:** P1. **Parallel with** P2, P3, P5–P9.

**Brief:** implement the `controls(state, fingerprint, cx)` stub. Port the body of `render`, acting on `fingerprint` instead of `target_device` / `device_picker`. The column holds, with a 14 px gap:

- **Toggle rows** (`ui::Toggle`, 14 `fg` label, 12 `faint` caption):
  - "Play its sound here".
  - "Use its microphone", with the caption 'In your call app, pick "BlackHole 2ch" as the microphone' on macOS only.
  - "Show its notifications here".
- **A secondary "Open its shared folder" button.**
- **When the other device does not share a thing:** disable its row and use the existing note as the caption.
- **Stop reasons** (`remote.audio_stopped` and so on) show as a 12 `danger` caption under their row.
- **Delete** `device_picker`, `target_device`, the page `render`, the Terminal button (Terminal moved to the panel header), and the `page_heading` / `link` imports.

**Done when:** the three toggles and the folder button work for the selected device, and switching tiles switches the device they act on.

---

### P5: Check connection, plus the pair-request sheet

**Match:** the panel footer in `a02-devices.png`; `a07-pair-request.png`.

**Files:** `views/checks.rs`, `views/pairing.rs`.

**Needs:** P1. **Parallel with** P2–P4, P6–P9.

**Brief:**

1. **`checks::connection(state, fingerprint, cx)`:**
   - A secondary button **Check connection** ("Checking…" while busy, with "The pointer visits <alias> for a moment and comes back." beside it in 12 `faint`).
   - Under it, the result. Show only what failed, in 12 `danger`: a list made from the probes in `pairing.rs`'s diagnose cache plus the failed troubleshoot steps (`steps_list`). If nothing failed, show "Mouse and keyboard and file transfer both reached <alias>." in 12 `muted`.
   - The button and hint share one row with the panel's footer hint; P2 places the row.
2. **Delete from `checks.rs`:** the page `render` and `page_heading`. The permission cards (`own_permissions`, `windows_firewall`, `windows_lock_screen`) go too: About already has `fix_card` / `lock_screen_card` and the Windows firewall fix.
3. **`pairing.rs`:** delete the Pairing page `render` and its `page_heading`. Keep the badges, notes and the diagnose cache that `checks.rs` uses.
4. **Restyle `prompt_modal` per `a07`:**
   - Card width 384, radius 20, padding 28, centred over a 70% `ink` scrim.
   - The other device's mark (44), three 4 px `accent` dots, and this computer's self mark (44).
   - "Pair with <alias>?" in Outfit 26 bold.
   - The body (14 `muted`, centred): "<alias> (<OS>, <addr>) will be able to use this device's mouse and keyboard and send it files. Pair only if it shows the same code:".
   - The code in Outfit 34 bold `accent_text`, as "482 913" with a space.
   - A full-width primary **Pair** and a quiet **Not now**.

**Done when:** the check runs from the panel and reports only failures, and an incoming request looks like `a07`.

---

### P6: Feel tab

**Match:** `a04-feel.png` and `a04-feel-light.png`; `components/edge-light-swatches.png`, `components/slider.png`, `components/radio-pills.png`, `components/key.png`.

**Files:** `views/pointer.rs`, `views/portal.rs`.

**Needs:** P1. **Parallel with** P2–P5, P7–P9.

**Brief:** P1's Feel tab calls `pointer::render` and `portal::render` side by side. Make each one return one card, 332 and 356 wide (`flex_none`), with a 16 px gap:

- Card: `raised`, radius 20, 1 px `line`, padding 28.
- Title in Outfit 24 bold.
- Rows of label (14 `muted`, 100 px column) and control, with 16 px between rows.

1. **`pointer::render`** ("Pointer and scrolling"):
   - Speed slider with "1.15×".
   - Scroll speed slider with "1.00×".
   - Smooth toggle, "Scroll in small steps".
   - Edge delay slider with "250 ms", plus its 12 `faint` caption.
   - Shortcuts toggle, "⌘ acts as Ctrl on a PC" (the Windows wording on Windows).
   - A closing 12 `faint` paragraph with key caps (F14, ⌃, ⌃⌥Esc; Scroll Lock / Ctrl Alt Esc on Windows).
   - Keep the existing `change` / `speed_at` / `scroll_at` logic. Drop the page heading.
2. **`portal::render`** ("Edge light"), with the subtitle "The light at the edge of each screen." in 14 `muted`:
   - **Edge light:** six 28 px colour swatches from `theme::SWATCHES`, plus a rainbow swatch only if `LookColor` has one. The selected swatch gets a 2 px `fg` ring. Choosing one also calls `theme::set_accent`.
   - **Opacity:** slider, shown as "100%".
   - **Thickness:** slider over ×0.5–2, shown as "1.0×".
   - **Visible:** pills **Always** / **When near** (`look.auto_hide`).
   - **Motion:** pills **Ripple** / **Pulse** / **Calm** (`look.motion`).
   - Copy the read and save code from `calibrate.rs`'s `look_screen` (Core's look setter and the accent update). Do not edit `calibrate.rs`.
   - Delete the old doorway list and `calibrate_link` from the Portal page. Do not touch the overlay drawing code in `portal.rs`, which draws the real glow.

**Done when:** both cards match `a04` in dark and light, and every control changes the real glow on the screen edge.

---

### P7: Sharing tab and the transfer card

**Match:** `a05-sharing.png` and `a05-sharing-light.png`, `a03-pairing-waiting.png` (transfer card), `components/transfer.png`, `components/toggle.png`.

**Files:** `views/sharing.rs`, `views/clip_history.rs`, `views/transfers.rs`.

**Needs:** P1. **Parallel with** P2–P6, P8, P9.

**Brief:**

1. **`sharing::render`:** one card, 400 wide.
   - Title "This computer shares" in Outfit 24 bold, subtitle "Only with paired devices, over their encrypted link." in 14 `muted`.
   - Five toggle rows (14 `fg` title, 12 `faint` caption):
     - A folder, with a quiet "Change…" on the right.
     - Its sound.
     - Its microphone.
     - Its notifications.
     - A terminal.
   - A 1 px divider, then "Received files go to <folder name>" with quiet **Change…** and **Downloads**.
   - Then the paste hint with key caps (⌃⌥V).
   - Keep `share_toggle` and `pick_folder`. Drop the page heading.
2. **`clip_history::render`:** one card, 288 wide.
   - Title "Recent clipboard" in Outfit 19 bold.
   - One row per entry: radius 16, 1 px `line`, padding 12, 14 `fg` text that wraps to 3 lines at most. Picture entries show the thumbnail, radius 6.
   - Clicking a row copies it back, as now.
   - Show at most 6 entries. With no entries, "Copy something and it shows up here." in 12 `faint`.
3. **`transfers::render`:** P1 pins it 20 px from the bottom-right over every tab. Return nothing when no transfer is running or finished in the last few seconds. Otherwise a 320-wide card:
   - `raised`, radius 16, 1 px `line`, `pop_shadow`, padding 14, stacking at most 3 rows.
   - Each row: the name (14 semibold) with a quiet **Cancel** on the right, a 4 px `accent` bar on a `wash(0.08)` track, and "Receiving 37% · 26 MB/s · 3 s left" (12 `muted`).
   - A finished row shows **Show in folder** and fades out (about 3 s; keep `keep_clock` for the one-second repaint).

**Done when:** `a05` matches, and a transfer started from any tab shows the floating card.

---

### P8: About and Update sheets

**Match:** `a08-about.png` and `a09-update-prompt.png`.

**Files:** `views/about.rs`, `views/update_prompt.rs`.

**Needs:** P1. **Parallel with** P2–P7, P9.

**Brief:** P1 draws the sheet frame (scrim and card); these files draw only what goes inside it.

1. **`about::render`** (inside a 448-wide sheet, padding 28, scrolling):
   - **Header row:** self mark at 44, "Tenkai" in Outfit 26 bold over "Version x.y.z" (14 `muted`), and a quiet **Close** on the right that calls `close_sheet()`.
   - **An update row card** (`wash(0.04)`, radius 16, padding 16): "You have the latest version." with a quiet **Check again**. When an update exists, show the new version with **Update…**, which calls `open(Sheet::Update)`.
   - **Small headings** (12 `faint`) over 14 `muted` paragraphs:
     - **Mouse and keyboard:** the Accessibility explanation, a secondary **Allow Accessibility**, and the state ("Allowed") in 12 `fg`. Keep the Windows variants from `fix_card` / `lock_screen_card` and the Windows firewall fix already in about.rs.
     - **Troubleshooting:** a secondary **Copy diagnostics**.
     - **What's new:** each release as "Tenkai 0.9.12" (Outfit 17 semibold) with the date on the right (12 `faint`) and its notes.
     - At the bottom, the links, licences and the one-line LOKA credit, as now.
   - Drop any page heading and full-page background.
2. **`update_prompt::render`** (inside a 384-wide sheet, centred text):
   - The self mark at 64 inside two thin `accent` rings (96 / 150 px, `accent` at 30% and 15%).
   - A pill reading "New version" (`accent` at 20% fill, 12 `accent_text`).
   - "Tenkai <new> is here" in Outfit 26 bold, then "You have <current>." in 14 `muted`.
   - A "What's new" box (`wash(0.04)`, radius 16, padding 16, scrolling, at most ~190 tall) holding the notes as text and bullets.
   - At the bottom: quiet **Later** (`close_sheet()`) and primary **Update now**. While updating, show the progress bar and the state text the file already shows.

**Done when:** both sheets match their PNGs. About closes with Close, Esc and a scrim click; Update closes with Later.

---

### P9: Outbox sheet and Terminal screen

**Match:** `a10-send-to.png` and `a11-terminal.png`.

**Files:** `views/outbox.rs`, `views/terminal.rs`.

**Needs:** P1. **Parallel with** P2–P8.

**Brief:**

1. **`outbox::render`** (inside a 384-wide sheet, padding 28):
   - "Send N items to…" in Outfit 26 bold ("1 item" when there is one).
   - One row per paired online device: radius 16, padding 12, the device mark at 32, and the name in 15 semibold, with a `wash(0.06)` hover. Clicking a row sends the batch and calls `close_sheet()`, as now.
   - With no paired device online: "No paired device is online. Open Tenkai on the other computer." in 14 `muted`.
   - A centred quiet **Cancel** that drops the batch and calls `close_sheet()`.
2. **`terminal.rs`:** P1 shows it full-window under the title bar when `sheet == Terminal`. Draw:
   - A header row (padding 24 sides, 16 top): the device alias in Outfit 24 bold over "Terminal" (14 `muted`), and a quiet **Close** on the right. Close ends the session and calls `close_sheet()`.
   - Below it, the grid inside a card (`raised`, radius 16, 1 px `line`, inset 16 px from the window sides and bottom, padding 12).
   - Leave the grid painting, keys and PTY code alone. Replace old `Route` uses with `close_sheet()` / `show(Tab::Devices)` where P1 did not already.

**Done when:** `a10` and `a11` match, and Close and Cancel go back to the tab that was open.

---

### P10: Cleanup and final check

**Files:** deletions across `views/*.rs`, `views/mod.rs`, `state.rs`.

**Needs:** all of P2–P9. **Runs alone.**

**Brief:**

1. **Delete what nothing calls any more:**
   - `calibrate::render` and `look_screen` (plus their helpers that turn unused).
   - `portal`'s page leftovers.
   - `mod.rs`'s `page_heading`, `link`, `card` and the `page` dispatch.
   - Any `Route` remains.
   - `mark::render` stays, reached only through `Sheet::Marks` in debug builds.
2. **Run** `cargo build`, `cargo clippy -p tenkai-app -- -D warnings`, `cargo test -p tenkai-app` and `cargo test -p tenkai-core`.
3. **Take screenshots** in dark and light of `devices` (no device, waiting, selected), `feel`, `sharing`, `about`, `update`, `outbox`, `terminal`, the pair request, and the using-another-device pill.
4. **Put the screenshots side by side** with their PNGs from `docs/no-sidebar-design/` on one page, and report each difference you could not close.

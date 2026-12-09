<!-- Modified for Tenkai (2026): rewritten for the fork. Original: LOKA by Aufa Nirsad. -->

<div align="center">

<img src="docs/icon.png" width="96" alt="Tenkai icon: concentric Lingkar rings in amber on a night sky">

# Tenkai

**One mouse and keyboard for every computer on your desk.**

**Tenkai** shares one mouse, keyboard, clipboard and files across the computers on your desk.

Source and test builds: **https://github.com/haonlabs/tenkai**

</div>

## Install

Download the latest unsigned build from the [Releases page](https://github.com/haonlabs/tenkai/releases/latest) — no GitHub account needed:

- **macOS (Apple Silicon):** `Tenkai_<version>_aarch64.dmg`
- **Windows (x64):** `Tenkai_<version>_x64-setup.exe` (NSIS) or `Tenkai_<version>_x64_en-US.msi`

Each release also ships `SHA256SUMS.txt`.

Because the builds are unsigned, macOS blocks the first launch: right-click the app → **Open**, or allow it under System Settings › Privacy & Security. On Windows, SmartScreen shows **More info → Run anyway**.

## What it does

- **Shared mouse and keyboard, any direction.** Computers running Tenkai can drive each other: push the cursor through a glowing edge of your screen and it lands on the computer next to it.
- **The Bezel Portal.** Pick the stretch of screen edge where the other computer sits. Push the cursor into it to move over, push past the far side to come home. **Ctrl+Alt+Esc** or a double tap of **Ctrl** always brings it back.
- **Keyboard, clipboard and files follow the cursor.** Typing goes to the computer under the cursor. Copy on one, paste on the other. Drag files across the edge, or drop them on it; they arrive in `Downloads/Tenkai`.
- **Local network only.** Pairing shows the same 6-digit code on both screens. Every link is QUIC over TLS 1.3, pinned to each device's certificate fingerprint. No account, no server.
- **Lives in the tray.** Closing the window keeps it sharing in the background.

Also included: Android, folder/sound/notification/mic sharing, the terminal and the phone simulator.

## Build and run

Needs Node 22+, Rust stable and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm ci
npm run tauri dev        # run the app
npm run sim              # run with a simulated phone client
npm run tauri build      # installers/Tenkai.app in src-tauri/target/release/bundle
```

Tests:

```sh
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

## Updates

From 0.9.10 on, Tenkai updates itself: **About → Check again** (or the prompt on launch) downloads the signed
update from the [latest Tenkai release](https://github.com/haonlabs/tenkai/releases/latest), verifies it, installs
and relaunches. On macOS, allow Accessibility again after each update (Tenkai → About → Allow Accessibility).

## License

[Apache License 2.0](LICENSE). Modified files carry a "Modified for Tenkai" header; all changes are listed in [CHANGES.md](CHANGES.md).

## Credits

Tenkai is based on [LOKA](https://github.com/fanrsd/LOKA) by **Aufa Nirsad**, Apache-2.0. Both apps use UDP 53318, so uninstall LOKA before installing Tenkai. Mac fixes from LOKA pull requests #3 and #4 by **albarmuzaqi**; the "Oka" mascot comes from LOKA.

<!-- Modified for Tenkai (2026): rewritten for the fork. Original: LOKA by Aufa Nirsad. -->

<div align="center">

<img src="docs/icon.png" width="96" alt="Tenkai icon: concentric Lingkar rings in amber on a night sky">

# Tenkai

**One mouse and keyboard for every computer on your desk.**

**Tenkai** is based on [LOKA](https://github.com/fanrsd/LOKA) by **Aufa Nirsad**, used under the Apache License 2.0. It is an independent fork, not affiliated with or endorsed by the LOKA project.

This fork starts from LOKA 0.9.9 and focuses on multi-monitor Windows support, adjustable and smooth scrolling, and two Mac fixes from LOKA pull requests #3 and #4 (by **albarmuzaqi**). See [CHANGES.md](CHANGES.md) for what has changed so far.

Source and test builds: **https://github.com/haonlabs/tenkai**

</div>

## Install

Tenkai is not on an app store yet. Download an unsigned test build from GitHub Actions:

1. Open [Build installers](https://github.com/haonlabs/tenkai/actions/workflows/ci.yml) and pick the newest green run.
2. Download the artifact for your computer, expand it, and run the installer inside:
   - **macOS (Apple Silicon):** `tenkai-macos-arm64` → `Tenkai_0.9.9_aarch64.dmg`
   - **Windows (x64):** `tenkai-windows-x64` → `Tenkai_0.9.9_x64-setup.exe` (NSIS) or `Tenkai_0.9.9_x64_en-US.msi`

Because the builds are unsigned, macOS blocks the first launch: right-click the app → **Open**, or allow it under System Settings › Privacy & Security. On Windows, SmartScreen shows **More info → Run anyway**. Signed builds may move to Releases later.

**Uninstall LOKA first.** Both apps use UDP 53318 for discovery, so they cannot run side by side on one machine.

## What it does

- **Shared mouse and keyboard, any direction.** Computers running Tenkai (or LOKA) can drive each other: push the cursor through a glowing edge of your screen and it lands on the computer next to it.
- **The Bezel Portal.** Pick the stretch of screen edge where the other computer sits. Push the cursor into it to move over, push past the far side to come home. **Ctrl+Alt+Esc** or a double tap of **Ctrl** always brings it back.
- **Keyboard, clipboard and files follow the cursor.** Typing goes to the computer under the cursor. Copy on one, paste on the other. Drag files across the edge, or drop them on it; they arrive in `Downloads/Tenkai`.
- **Local network only.** Pairing shows the same 6-digit code on both screens. Every link is QUIC over TLS 1.3, pinned to each device's certificate fingerprint. No account, no server.
- **Lives in the tray.** Closing the window keeps it sharing in the background.

The rest of the LOKA feature set — Android, folder/sound/notification/mic sharing, the terminal, the phone simulator — is still here; see the [LOKA documentation](https://github.com/fanrsd/LOKA) for how it works.

## Compatibility with LOKA

Tenkai deliberately keeps LOKA's network protocol identifiers (`loka/2` ALPN, the `loka` certificate name, UDP 53318 discovery, and the wire format) so a Tenkai computer can still pair with one running LOKA. These are protocol identifiers, not branding.

Both apps bind UDP 53318, so **uninstall LOKA before installing Tenkai** on a machine. Tenkai uses a new bundle id (`dev.tenkai.app`), so its data folder starts fresh: pair your computers again.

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

In-app auto-update is **disabled** in Tenkai: LOKA's updater endpoint and signing key would install LOKA over the fork. Install new Tenkai builds from the [Actions artifacts](https://github.com/haonlabs/tenkai/actions/workflows/ci.yml) for now; Releases may follow.

## Credits

- [LOKA](https://github.com/fanrsd/LOKA) by **Aufa Nirsad**, the original project. Tenkai is a modified version of LOKA 0.9.9 (commit `8aeaeb6`).
- **albarmuzaqi** for the Mac fixes in LOKA pull requests #3 and #4.
- The "Oka" mascot and artwork come from LOKA.

## License

[Apache License 2.0](LICENSE). The upstream [NOTICE](NOTICE) is kept verbatim and a Tenkai section is appended. Modified files carry a "Modified for Tenkai" header; all changes are listed in [CHANGES.md](CHANGES.md).

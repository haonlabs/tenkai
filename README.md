<div align="center">

<img src="docs/icon.png" width="96" alt="Tenkai icon: concentric Lingkar rings in amber on a night sky">

# Tenkai

**One mouse and keyboard for every computer on your desk.**

Tenkai puts the computers on your desk on one set of controls: a single mouse, keyboard, clipboard and set of files, shared across every machine.

Source and test builds: **https://github.com/haonlabs/tenkai**

</div>

## Install

Tenkai runs on macOS (Apple Silicon) and Windows (x64). Download the latest build from the [Releases page](https://github.com/haonlabs/tenkai/releases/latest) — no GitHub account needed:

- **macOS (Apple Silicon):** `Tenkai_<version>_aarch64.dmg`
- **Windows (x64):** `Tenkai_<version>_x64-setup.exe` (NSIS)

Each release also ships `SHA256SUMS.txt`.

https://github.com/user-attachments/assets/4e1de01d-dd21-44ca-b412-d858af6bbcf6

Full walkthrough: [docs/demo/tenkai-installation.mp4](docs/demo/tenkai-installation.mp4)

The builds are unsigned, so macOS blocks the first launch: right-click the app → **Open**, or allow it under System Settings › Privacy & Security. On Windows, SmartScreen shows **More info → Run anyway**.

## What it does

- **One desk, one pointer.** Move the cursor to the edge of a screen and it carries on to the next computer, in any direction. The keyboard follows, so typing lands wherever the cursor is.
- **Bezel Portal.** Choose the stretch of screen edge that faces the other computer. Push the cursor into it to cross, push past the far side to come back. **Ctrl+Alt+Esc** or a double tap of **Ctrl** always brings the cursor home.
- **Clipboard and files come along.** Copy on one computer and paste on another. Drag a file across the edge, or drop it on the edge, and it arrives in `Downloads/Tenkai` on the other machine.
- **Paired locally, never through a server.** Both screens show the same 6-digit code to pair. Every link is QUIC over TLS 1.3, pinned to each device's certificate fingerprint. No account and no cloud.
- **Waits in the tray.** Closing the window keeps sharing running in the background.

Also included: folder sharing, sound forwarding, notification mirroring, microphone sharing and a built-in terminal.

## Build and run

Tenkai is a pure-Rust desktop app on [GPUI](https://github.com/zed-industries/gpui) (the native framework behind Zed): no WebView, no Node and no npm. You need Rust stable, Xcode command-line tools on macOS, and the MSVC build tools on Windows.

```sh
cargo run -p tenkai-app                 # run the app
cargo packager --release -p tenkai-app  # Tenkai.app/.dmg or the NSIS .exe in target/release/bundle
```

Install the packager once with `cargo install cargo-packager --version 0.11.8 --locked`.

Tests:

```sh
cargo test --workspace
```

## Updates

From 0.9.10 on, Tenkai updates itself: **About → Check again** (or the prompt on launch) downloads the signed update from the [latest Tenkai release](https://github.com/haonlabs/tenkai/releases/latest), verifies it, installs and relaunches. On macOS, allow Accessibility again after each update (Tenkai → About → Allow Accessibility).

## Troubleshooting

Tenkai uses UDP port 53318. Run only one mouse-sharing app at a time; a second one on the same port cannot see the network.

## License

[Apache License 2.0](LICENSE). Third-party attribution is in [NOTICE](NOTICE). Every change is listed in [CHANGES.md](CHANGES.md).

Inspired by [LOKA](https://github.com/fanrsd/LOKA) by Aufa Nirsad.

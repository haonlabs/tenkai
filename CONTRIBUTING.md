# Contributing to Tenkai

Thanks for helping. Bug reports, fixes and small features are all welcome.

## Before you start

- **Bugs:** open an issue with your OS, the Tenkai version from About, which computer was Main and which was Client, and the steps that led to the problem.
- **Bigger changes:** open an issue first so we can agree on the approach before you spend time on it.
- **Targets:** macOS and Windows only. Builds and bug reports for other platforms are out of scope.

## Setup

You need Node 22+, Rust stable and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```sh
npm install
npm run tauri dev   # run the app
```

With two computers on the same network you can pair them and test the whole flow; a single machine still exercises the UI and the local parts.

## Before opening a pull request

```sh
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

CI runs the same two commands on every pull request.

- Keep a pull request to one change, and say how you tested it (which OSes, one or two machines).
- OS-specific code stays in `src-tauri/src/platform/` behind `cfg`, so both targets still compile.
- Changing the network protocol (`kvm.rs`, `discovery.rs`, `telemetry.rs`, `transfer.rs`) breaks older versions on the other computer: mention it in the pull request.

By contributing you agree your work is licensed under [Apache 2.0](LICENSE).

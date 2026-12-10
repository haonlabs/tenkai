# Contributing to Tenkai

Thanks for helping. Bug reports, fixes and small features are all welcome.

## Before you start

- **Bugs:** open an issue with your OS, the Tenkai version from About, which computer was Main and which was Client, and the steps that led to the problem.
- **Bigger changes:** open an issue first so we can agree on the approach before you spend time on it.
- **Targets:** macOS and Windows only. Builds and bug reports for other platforms are out of scope.

## Setup

You need Rust stable, Xcode command-line tools on macOS, and the MSVC build tools on Windows. There is no Node, npm or other JavaScript tooling: Tenkai is pure Rust on GPUI.

```sh
cargo run -p tenkai-app   # run the app
```

With two computers on the same network you can pair them and test the whole flow; a single machine still exercises the UI and the local parts.

## Before opening a pull request

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI runs the same commands on macOS and Windows for every pull request.

- Keep a pull request to one change, and say how you tested it (which OSes, one or two machines).
- OS-specific code stays in `crates/tenkai-core/src/platform/` behind `cfg`, so both targets still compile.
- The GPUI app lives in `crates/tenkai-app` (`views/` per screen); the logic and networking live in `crates/tenkai-core`.
- Changing the network protocol (`kvm.rs`, `discovery.rs`, `telemetry.rs`, `transfer.rs`) breaks older versions on the other computer: mention it in the pull request.

By contributing you agree your work is licensed under [Apache 2.0](LICENSE).

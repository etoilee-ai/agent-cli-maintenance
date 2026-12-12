# Contributing

The supported targets are macOS arm64, macOS x64 and Windows x64. Install the pinned Rust toolchain with rustup and Node.js 20 or 24 for wrapper checks. The release workflow publishes both Rust crates to crates.io; unreleased revisions can be consumed from Git. The npm tarball contains all three native executables.

Run from the repository root:

```sh
cargo fmt --all -- --check
rustfmt --edition 2024 --check tests/fixtures/cli.rs
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
cargo doc --workspace --all-features --no-deps --locked
cargo build --locked --bin agent-cli-maintenance --example maintenance
node --test tests/npm.test.mjs
node --test tests/release-tools.test.mjs
node --test tests/client.test.mjs tests/demo.test.mjs
python3 -B scripts/test_publish_crates.py
```

CI additionally treats rustdoc warnings as errors. On Unix, exercise terminal login output using `python3 scripts/terminal_login.py target/debug/agent-cli-maintenance`. The test uses a local provider fixture; it does not open a real login session.

## Regression fixtures

Tests must use temporary homes and fake providers, with no access to a developer's real installation or credentials. `tests/native.rs` compiles `tests/fixtures/cli.rs` into a small native executable using rustc, so login, selection, environment and update behavior can run on both supported OSes. Unix-specific launcher/group tests remain in `tests/maintenance.rs` and `tests/login.rs`; Windows job and npm shim tests cover native process ownership separately.

`tests/demo.test.mjs` runs the actual Rust and Node example entry points against that native fixture, including cancellation, cleanup and recovery. It requires the debug binary and example built above, plus `rustc` on PATH. See [the runnable caller guide](docs/examples.md).

Avoid copying protected OS executables as fixtures: a copied system shell can be terminated by macOS before the scenario under test runs. Use the native fixture interpreter for permission-repair tests. Give process tests finite deadlines and keep child ownership through cleanup. Do not hide timing or process errors with automatic test retries.

The independent desktop application has its own Cargo workspace and lockfile. Run its formatting, strict clippy, controller tests and native-window smoke test as described in [examples/desktop](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/desktop). GUI dependencies must stay in that application and out of both published crates. Desktop checks are part of the required candidate gate on macOS and Windows.

## Reviewing changes

Add a regression for a behavior change and explain its trigger, expected outcome and native-OS evidence. Preserve target binding, environment isolation, manual decisions and explicit exit confirmation. Update the protocol reference and examples when changing public JSON or Rust behavior. Use a protocol version change for incompatible JSON changes. Keep authorization, user confirmation and minimum-version policy in the caller; the library checks target identity and executes explicitly requested operations.

The release workflow contains an additional networked rehearsal using a pinned old Claude Code npm tarball and a real update in an isolated runner prefix. Unit and fixture integration tests do not install or update real providers. A passing fixture suite is not evidence that a changed upstream bootstrap works; exercise affected installer pins on their supported OS as described in [the design](docs/design.md).

The separate upstream compatibility workflow performs real first installation and native upgrades for both providers on disposable macOS/Windows runners. It checks bootstrap hashes before execution and records before/after versions. Use that workflow for native upstream evidence; its local CLI guard prevents accidental installation from a developer's machine. See [docs/releasing.md](docs/releasing.md) for scheduling, baselines and public registry verification.

Release, crates.io credentials and npm trusted-publishing setup are documented in the [release guide](docs/releasing.md#configure-publication). The candidate tarball tested on all three targets is the artifact published for a matching version tag. CI also packages the Rust workspace with `cargo package --workspace --locked` and publishes those tested archives in dependency order.

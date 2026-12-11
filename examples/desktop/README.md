# Desktop maintenance host

A small independent Rust/egui application using the public maintenance facade. Rendering uses wgpu, including DirectX on Windows. The library has no GUI or application-specific dependencies. This application is a separate Cargo workspace, is not published, and is excluded from the library's crate archive.

From the repository root, with the pinned Rust toolchain:

```sh
cargo run --locked --manifest-path examples/desktop/Cargo.toml
cargo run --locked --manifest-path examples/desktop/Cargo.toml -- --claude
```

The default provider is Codex. `--claude` selects Claude Code. The application snapshots the current environment once. Inspection does not install, update or log in. Leave the optional minimum empty for no floor, or enter the version your application requires.

Click **Plan installation** or **Plan update**, review the displayed plan and captured requirements, then explicitly confirm. Editing the minimum after preparation does not alter that plan; prepare again to change it. Manual plans are displayed but not executed. Login is a separate caller decision; this small example reports authentication without launching login automatically. Native `PlannedUpdate` prevents changing requirements or target between confirmation and execution. Installation currently retains its distinct planning/execution API.

**Cancel operation** requests cooperative cleanup and waits for the result. Closing the window refuses new work and requests client shutdown while the window continues to repaint. The native close event is cancelled until cleanup is confirmed. If cleanup times out or cannot be confirmed, the window stays open and offers another wait; it does not claim that killing the process would roll back maintenance. Recovery requires a fresh inspect/plan and explicit user action. No operation retries automatically.

`src/lib.rs` is the UI controller: only the UI thread changes its state, and blocking workers report progress/results over a channel. `src/main.rs` is the small native-window adapter. The controller demonstrates both direct operations and prepared updates; it relies on the client's unified shutdown rather than implementing child-process management.

## Validation

```sh
cargo fmt --manifest-path examples/desktop/Cargo.toml -- --check
cargo clippy --manifest-path examples/desktop/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path examples/desktop/Cargo.toml --locked
cargo build --manifest-path examples/desktop/Cargo.toml --locked
node --test tests/desktop.test.mjs
```

Controller tests cover explicit installation/update, progress, unmet requirements, changed-target failure without retry, duplicate actions, cancellation, repeated close requests, process-tree exit, cleanup timeouts and unconfirmed cleanup. They use the shared native fake provider and temporary homes, with no real provider downloads or credentials. Use `--no-default-features` for controller-only tests on a headless machine.

The last command opens a real desktop window with an isolated provider fixture and checks its normal close/cleanup handshake. It needs a graphical desktop; CI runs it on both supported operating systems. `--smoke-test` is reserved for this test and performs inspection only. An application's own packaging, permissions and host-wide admission policy still need integration testing.

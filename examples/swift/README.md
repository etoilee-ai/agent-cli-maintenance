# Swift desktop host

This UI-free example uses Foundation and the public JSON executable. It runs on Apple silicon macOS. The host and maintenance executable require no Node runtime. A selected npm CLI may have its own Node dependency.

## Build and run

From the repository root, compile with the Swift compiler included in Xcode. Point the host at a trusted build of the executable.

```sh
swiftc examples/swift/*.swift -o /tmp/maintenance-demo
tool="$PWD/node_modules/@etoilee-ai/agent-cli-maintenance/native/darwin-arm64/agent-cli-maintenance"
/tmp/maintenance-demo "$tool" codex
/tmp/maintenance-demo "$tool" claude-code --minimum 2.1.90 --update
```

The first call is read-only. The second asks for `yes` before updating. The version is an example of caller policy. To use a source checkout, run `cargo build --locked` and set `tool="$PWD/target/debug/agent-cli-maintenance"`. The example requires protocol 2 with `capabilities` and `check`. The original 0.3.0 executable lacks these extensions. Treat a missing capability or incompatible protocol as a reason to replace the bundled tool.

## Multiple installations

On first use only, pass `--first-working` to opt into probing all discovered installations. The demo chooses the first reproducible launcher with a successful version probe and reports the search directory and launcher on stderr. It returns the inventory with exit 1 if none is usable. It never changes an existing pin. Save the chosen directory and executable in the host. On later launches supply both instead of `--first-working`.

```sh
/tmp/maintenance-demo "$tool" codex --first-working
/tmp/maintenance-demo "$tool" codex --search-dir "$HOME/.local/bin" --remembered-launcher "$HOME/.local/bin/codex" --update
```

The second line uses example paths. The demo forwards the search order through planning, the confirmed bound update and reinspection. A missing saved launcher stops the operation.

## Embed

1. At build time copy the matching native file into the app bundle, preserving its executable bit. Use a trusted absolute URL from the bundle. The app owns signing, entitlements and distribution.
2. Supply a consistent environment snapshot for every maintenance call. Run blocking work off the UI thread. For the next launch, check `launch.problem` and use `launch.executable` with `launch.path_prepend` prepended to the host PATH. Keep version compliance, authentication and task eligibility separate.
3. To restore a selection, pass `--remembered-launcher` with the saved absolute executable. On `target_changed` show the mismatch and let the user choose. Never persist the update key. Coordinate active tasks before confirming an update.
4. Read one JSON result on stdout and progress on stderr. A successful check can report a manual update or a needed repair. An update can exit 1 with valid facts. This demo checks again after either completed update outcome and preserves the exit status.
5. Ctrl-C or SIGTERM requests cancellation over stdin. In a GUI, use a fresh cancellation object per operation and call its cancel method directly from the UI. Wait for completion. On `shutdown` with `reason` equal to `unconfirmed`, or on transport loss, stop and establish cleanup before retrying. On a failed or cancelled update, inspect again before any new plan.

Run `python3 tests/swift_demo.py "$tool"` to compile and exercise this host against isolated Rust fixtures. The test copies only the native binary into a temporary directory and runs the example with a minimal environment. No credentials or upstream downloads are needed.

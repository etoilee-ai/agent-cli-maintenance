# Swift desktop host

This UI-free example depends on the repository’s SwiftPM product and runs the public JSON executable. It runs on Apple silicon and Intel Macs. The host and maintenance executable require no Node runtime. A selected npm CLI may have its own Node dependency.

The build also type-checks [ClaudeSelection.swift](ClaudeSelection.swift), a settings
panel example using only the helper-free `AgentCLIDiscovery` product. The command-line
demo never invokes it. See [cancelling long signature scans](../../docs/examples.md#cancelling-long-signature-scans)
for task ownership, repeated requests and selection changes.

## Build and run

From the repository root, compile with the Swift compiler included in Xcode. Point the host at a trusted build of the executable.

```sh
swift build --package-path examples/swift
demo="$(swift build --package-path examples/swift --show-bin-path)/MaintenanceDemo"
case "$(uname -m)" in
  arm64) target=darwin-arm64 ;;
  x86_64) target=darwin-x64 ;;
  *) exit 1 ;;
esac
tool="$PWD/node_modules/@etoilee-ai/agent-cli-maintenance/native/$target/agent-cli-maintenance"
"$demo" "$tool" codex
"$demo" "$tool" claude-code --minimum 2.1.90 --update
```

This example chooses a binary for the current shell. For cross-builds, select the app's target architecture explicitly. The first call is read-only. The second asks for `yes` before updating. The version is an example of caller policy. To use a source checkout, run `cargo build --locked` and set `tool="$PWD/target/debug/agent-cli-maintenance"`. The example requires protocol 2 with `capabilities` and `check`. Use the matching npm package or [Swift release assets](../swift-app/README.md) starting with 0.4.0. Treat a missing capability or incompatible protocol as a reason to replace the bundled tool.

## Multiple installations

On first use only, pass `--first-working` to opt into probing all discovered installations. The demo chooses the first reproducible launcher with a successful version probe and reports the search directory and launcher on stderr. It returns the inventory with exit 1 if none is usable. It never changes an existing pin. Save the chosen directory and executable in the host. On later launches supply both instead of `--first-working`.

```sh
"$demo" "$tool" codex --first-working
"$demo" "$tool" codex --search-dir "$HOME/.local/bin" --remembered-launcher "$HOME/.local/bin/codex" --update
```

The second line uses example paths. The demo forwards the search order through planning, the confirmed bound update and reinspection. A missing saved launcher stops the operation.

### Save a choice and check it after restart

For an ordinary unpinned candidate, store the provider, the entire ordered search list and
the absolute launcher together. Keep the original environment policy. Here the host has
already shown the inventory and the user picked a usable Codex candidate.

```swift
import Foundation
import AgentCLIMaintenance

struct SavedCodex: Codable {
    let directories: [String]
    let launcher: String

    static func save(_ choice: Candidate, searchDirs: [String], to file: URL) throws {
        guard !choice.requiresPin, choice.launch.problem == nil else {
            throw MaintenanceError.invalidRequest
        }
        let selected = try Selection(.codex, candidate: choice, searchDirs: searchDirs)
        guard let path = selected.rememberedLauncher else { throw MaintenanceError.invalidRequest }
        let record = SavedCodex(directories: selected.searchDirs, launcher: path)
        try JSONEncoder().encode(record).write(to: file, options: .atomic)
    }

    static func restore(from file: URL, client: MaintenanceClient,
                        minimum: String) async throws -> (Selection, Check) {
        let record = try JSONDecoder().decode(Self.self, from: Data(contentsOf: file))
        let selected = Selection(.codex, searchDirs: record.directories,
                                 rememberedLauncher: record.launcher)
        let result = try await client.check(selected, requirements: .init(minimum: minimum))
        return (selected, result.value)
    }
}
```

Use a private, provider-specific file. On restart call `SavedCodex.restore` with a fresh
client. Check `launch.problem`, `verification?.meetsMinimum` and `action` even on exit 0.
A missing verification is inconclusive. Check authentication separately and call
`resolve` with that selection immediately before launching. On
`MaintenanceError.native` with `error.error == .targetChanged`, show the available
`launcherChange?.reason` (missing or mismatch) and ask the user to choose again.
Never retry without the guard. A pin also needs its original explicit override.

Passing a saved selection to `inspect`, `verify`, `installPlan` or `install` throws
`MaintenanceError.unsupportedRememberedLauncher` with the operation before starting
the tool. Use `check` for guarded version checks. Use `updatePlan` and a fresh
approved automatic plan for updates. Never save a target key.

## Host-owned login

Use the library's managed `login` when its built-in interaction works for the app. To try an external browser-based flow with a trusted CLI and a tool advertising `login-plan` and `auth-status`, run one of these commands:

```sh
"$demo" "$tool" codex --external-login
"$demo" "$tool" claude-code --external-login --login-timeout-ms 180000 \
  --search-dir "$HOME/.local/bin" --remembered-launcher "$HOME/.local/bin/claude"
```

This mode runs separately from installation selection, minimum-version checks and updates. It can start a real sign-in after you enter `yes`. Use the fixture test below for a local simulation.

- `Login.swift` requests a [login plan](../../docs/protocol.md#host-owned-login). It skips authenticated installations and declines to run uncertain or unavailable ones. Replace the confirmation prompt and phase messages with app UI. After approval the host checks the saved launcher and login key again, then proceeds only if sign-in is still required.
- `LoginCommand.swift` executes the plan with literal arguments and the specified working directory and PATH. It redirects all three standard streams to the null device. The official CLI must be able to open a browser and finish without input. If a link or code is needed, cancel and offer terminal login. Product-specific interaction belongs in this host layer. Keep links, codes and raw output out of logs.
- The host owns the new process group. Ctrl-C, SIGTERM or the child timeout (default 300000 ms, range 1 to 86400000 ms) triggers cleanup. The example reaps the leader and checks the group for up to five seconds. Independently detached processes such as browsers are outside its control. Stop on `shutdown` with `unconfirmed` and investigate before retrying.
- After normal cleanup the host rechecks authentication on the **same** target even if the command failed. Only `authenticated` confirms login. Declining returns the original `required` status with exit 0. A completed attempt that still needs login returns exit 1. A changed selection invalidates the plan.
- Keep the same environment and serialize maintenance in the host. The library cannot hold its cross-process lock across external execution. The last status check and process creation are separate operations. Use managed login if you need lock coverage.

## Client contract

For a separate checkout add `.package(path: "../agent-cli-maintenance")` to your dependencies and `.product(name: "AgentCLIMaintenance", package: "agent-cli-maintenance")` to your target. A remote dependency can use a pinned revision of the repository. Match that revision to the bundled executable. The package does not download or execute the tool at build time.

- Construct `MaintenanceClient(executable:environment:)` with a trusted local file URL and an environment snapshot. By default, every operation checks protocol and provider capabilities. Methods run off the caller's executor. Progress callbacks run on a background thread and must return promptly.
- For install progress, read `event.step` when available and use `event.phase` as a fallback. `event.transfer` describes an individual download attempt. Only the final result confirms installation. See [progress and cancellation](../../docs/protocol.md#progress-and-cancellation).
- Pass `Selection` to check, resolve, plan updates, plan login, read status and request managed login. For a candidate requiring a new explicit pin, configure the override first and use its absolute remembered launcher. Operations without a launcher guard (inspect, verify, installPlan and install) reject saved selections. Use check to verify a saved launcher. Update requires the approved automatic plan and passes the opaque key under lock.
- For check and discover read `.value` and optionally `.json`. For verify, update and login also check `.succeeded` or `.exitCode`. A negative result can carry valid facts. Treat raw JSON as private. Structured failures throw `MaintenanceError.native` with a typed response and the original JSON.
- Use positive `Timeouts` in milliseconds for supported native operations. The total covers the native operation after preflight. Cleanup has its own allowance. Before launch cancellation can throw `CancellationError`. Once launched the task waits for native cleanup and preserves its result, including unconfirmed shutdown. Transport loss cannot confirm cleanup.
- The client supplies no UI or persistence. The host owns consent and external sign-in. See the [protocol](../../docs/protocol.md) for operation-specific parameters.

## Reuse preflight for frequent resolution

Keep a client alive when a host resolves a saved launcher before each task. The default
policy is `.always`. Opt in for a trusted, bundled helper with stable capabilities.

```swift
let client = MaintenanceClient(executable: toolURL, environment: environment,
                               preflightPolicy: .reuseForResolve)
let launch = try await client.resolve(selection)
```

The first resolution runs `--version`, `capabilities` and `resolve`. Subsequent resolutions
of that provider run only `resolve`. Another provider gets a separate capability check.
Each call still passes its own search directories and remembered launcher. Handle
`launch.problem` and `target_changed` exactly as before. Explicit `capabilities`, `check`,
login, update and all other operations always perform their normal checks.

- Client copies share successful preflight results in memory. Construct a new client to
  reset them or change the environment. Failed probes are never stored.
- Concurrent callers share each pending probe. Cancelling one waiter leaves the others
  running. The last waiter cancels the probe and waits for native cleanup.
- A changed helper path, device, inode, size, modification time or status change time
  triggers fresh checks. An unreadable identity or a change observed during a successful
  operation throws `MaintenanceError.transport`. Metadata checks cannot establish trust
  or prevent changes after a check. Continue verifying the helper when embedding it.

To measure both policies on your own signed tool, run this from the SDK root with
`tool` set to an absolute path. The test uses an isolated temporary launcher.

```sh
MAINTENANCE_EMBEDDED_TOOL="$tool" swift test -c release --filter embeddedToolResolution
```

## Embed

See the [minimal app build](../swift-app) for pinned release downloads, architecture checks and nested signing.

1. At build time copy the matching native file into the app bundle, preserving its executable bit. Use a trusted absolute URL from the bundle. The app owns signing, entitlements and distribution.
2. Supply a consistent environment snapshot for every maintenance call. Run blocking work off the UI thread. For the next launch, check `launch.problem` and use `launch.executable` with `launch.path_prepend` prepended to the host PATH. Keep version compliance, authentication and task eligibility separate.
3. To restore a selection, pass `--remembered-launcher` with the saved absolute executable. On `target_changed` show the mismatch and let the user choose. Never persist the update key. Coordinate active tasks before confirming an update.
4. Read one JSON result on stdout and progress on stderr. A successful check can report a manual update or a needed repair. An update can exit 1 with valid facts. This demo checks again after either completed update outcome and preserves the exit status.
5. Ctrl-C or SIGTERM requests cancellation over stdin. In a GUI, call `cancel()` on the Swift task. Wait for completion. On `shutdown` with `reason` equal to `unconfirmed`, or on transport loss, stop and establish cleanup before retrying. On a failed or cancelled update, inspect again before any new plan.

Run `python3 tests/swift_demo.py "$tool"` to compile and exercise this host against isolated Rust fixtures. The test copies only the native binary into a temporary directory and runs the example with a minimal environment. No credentials or upstream downloads are needed.

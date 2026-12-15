# Runnable caller examples

The [independent desktop host](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/desktop) demonstrates window-close handling, nonblocking progress, cancellation, explicit plan confirmation and cleanup failure presentation. Its controller has fixture-based regression tests, and CI opens/closes a real window on macOS and Windows. GUI dependencies belong only to that application.

These command-line hosts demonstrate integration through the public APIs:

- [Swift caller](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift) uses the SwiftPM client and the bundled executable. It checks a remembered launcher, confirms a bound update, reports progress, supports cooperative cancellation and reinspects the next launch. Its optional `--external-login` mode runs a confirmed [host-owned login](protocol.md#host-owned-login) and checks the same CLI before and after execution. See its build instructions for macOS.
- [Rust caller](https://github.com/etoilee-ai/agent-cli-maintenance/blob/main/examples/maintenance.rs): `MaintenanceClient`, blocking-pool work, typed requirements, target binding, cancellation and application shutdown.
- [Node caller](https://github.com/etoilee-ai/agent-cli-maintenance/blob/main/npm/examples/maintenance.mjs): the asynchronous `/client` API, progress, `AbortController`, structured native results and transport failures.

The examples own argument parsing, version policy, signal handlers and presentation. The library does not depend on them. These examples leave retries, sign-in, installation and updates to the caller. The Rust and Node examples default to inspecting Codex. Inspection runs the selected CLI's version command; it does not invoke maintenance or login.

## Run from a checkout

Use the pinned Rust toolchain and Node.js 20 or later. No npm dependency installation is needed to run these examples from the repository. Run commands below from its root.

```sh
cargo run --locked --example maintenance -- --agent claude-code
cargo run --locked --example maintenance -- --agent claude-code --action verify --minimum 2.1.90
```

Build the native transport once for the Node example:

```sh
cargo build --locked --bin agent-cli-maintenance
node npm/examples/maintenance.mjs --executable ./target/debug/agent-cli-maintenance --agent claude-code
```

On Windows use `--executable ./target/debug/agent-cli-maintenance.exe`. When running against an installed npm package on a supported platform, copy the Node example into your project, install `@etoilee-ai/agent-cli-maintenance`, and omit `--executable`; the client selects the bundled binary.

Both examples accept these options:

| Option | Meaning |
| --- | --- |
| `--agent codex` or `--agent claude-code` | Select a provider; defaults to Codex. |
| `--action inspect` | Report the selected executable and version; default action. |
| `--action verify` | Check caller-supplied version requirements. |
| `--action plan` / `--action install-plan` | Read a plan without executing it. |
| `--action update` | Plan, bind to the returned target key, execute, then verify. A manual plan stops the demo. |
| `--action install` | Show the installation plan and explicitly request installation. Existing installations are verified; login remains separate. |
| `--action auth-status` / `--action login` | Read authentication state or explicitly request the provider's login flow. |
| `--minimum VERSION` | Optional caller-owned version floor; none by default. |
| `--channel-version VERSION` | Optional authoritative channel version supplied by the caller. |
| `--cancel-after-ms N` | Request cancellation after this delay, including time spent planning. Useful for exercising shutdown. |
| `--cancel-stdin` | Request cancellation on the control message `cancel` followed by LF on stdin. EOF alone does not cancel. |
| `--help` | Print usage without starting work. |

For example, on a machine where you intend to update the selected installation:

```sh
cargo run --locked --example maintenance -- --agent claude-code --action update --minimum 2.1.90
node npm/examples/maintenance.mjs --executable ./target/debug/agent-cli-maintenance --agent claude-code --action update --minimum 2.1.90
```

The version above is an example of caller policy, not a library requirement. Use the version your application requires. Explicit path overrides (`AGENT_CLI_CODEX_PATH`, `AGENT_CLI_CLAUDE_PATH`) and provider configuration are inherited from your environment. A pinned path may require manual maintenance; the demo never executes recovery command text. The update key binds execution to the current plan, not to a plan stored by a previous demo invocation.

## Results, cancellation and recovery

Stdout contains one JSON result. Stderr contains progress and plan details. A successful request exits 0, an unmet requirement/operation failure/manual update exits 1, and invalid demo arguments exit 2. `--help` is plain text. These envelopes are example presentation, not a new library protocol. The Rust example uses JSON for readability; native applications can retain native path values and match `Error::root()` directly.

An unsuccessful verification still contains useful installation facts (`kind: response`, `ok: false`). A native failure has `kind: error` and a structured error. The Node example also reports a transport failure on stderr if no trustworthy native result exists. A manual update returns the plan (Node) or the library's manual-required error with its recovery plan (Rust).

Ctrl-C requests cancellation; Unix SIGTERM is also handled. Rust additionally handles Windows Ctrl-Break. The Rust host requests client shutdown, awaits the active operation, then awaits `shutdown(deadline)` to confirm cleanup. The Node host aborts its controller and awaits the client's promise, which waits for native cleanup. Neither host calls `process.exit` or abandons in-flight work. Windows process termination is not a cooperative signal: use the cancellation options or an `AbortController` in an embedded host. With `--cancel-stdin`, another process can write `cancel\n` to the example's stdin when it wants the host to shut down; the acceptance test uses this after the fake provider reports readiness.

When a request fails, inspect its error category/stage and any recovery plan. After a target change or an uncertain transport result, inspect and plan again. A real application decides whether to offer another attempt; the demo performs no automatic retries. An unconfirmed cleanup result must not be presented as a successfully completed shutdown.

Login invokes the provider's own flow and can open a browser. These examples use embedded APIs and do not supply an interactive provider terminal. If the provider requires pasted input or a browser fallback URL, cancel, run its terminal login command (`codex login` or `claude auth login`), then rerun `auth-status`. Never put credentials into demo arguments or fixtures.

## Automated acceptance and real integration

```sh
cargo build --locked --bin agent-cli-maintenance --example maintenance
node --test tests/demo.test.mjs
```

The same acceptance suite runs both executable examples on macOS and Windows. It compiles the shared Rust fake provider and uses temporary homes with isolated environments. It covers default inspection, caller requirements, a target-bound update and progress, manual decisions, installation of an already-present CLI, explicit login, failure without retries, caller-requested recovery, cancellation, process-tree exit and update-lock release. Unix also tests SIGTERM. No provider network requests or credentials are used. The npm packaging check includes the Node example and this guide.

Real first-install downloads are covered by the separate upstream compatibility workflow, not simulated by these fixture tests. Before releasing a host integration, manually exercise both providers in a disposable account on each supported OS: inspect, review an install plan, explicitly install, check/login, update, cancel and close the host. Verify how your application's environment, permissions and bundled binary path affect selection. The repository examples cannot validate a particular desktop application's lifecycle or packaging.

## Swift desktop inventory

The experimental SwiftPM product `AgentCLIDiscovery` requires Swift 6 and macOS 13 or later.
Linking only that product requires no helper binary. Inventory and verification run off
the calling actor and never launch any CLI. The prototype covers the two OpenAI desktop
layouts and Claude Desktop's fixed and downloaded slots with numeric x.y.z versions.

```swift
import AgentCLIDiscovery

func firstNative() async throws -> DesktopDiscovery.Verified? {
    let discovery = DesktopDiscovery()
    for candidate in try await discovery.discover(.codex) {
        if let evidence = try await DesktopDiscovery.verifyNative(candidate) {
            return evidence
        }
    }
    return nil
}
```

Use `.claudeCode` for Claude. Inventory contains untrusted path and version hints.
The host chooses the order, fallback and whether to remember a candidate.
Use `candidate.application` and `candidate.bundle` for display or sorting. The bundle
is the outer ChatGPT.app or Codex.app, or a Claude Code slot's own claude.app.
Read `Verified.managedBy` after verification for maintenance decisions.
Verification accepts native entries only. Wrapper links are layout information.
Missing, non-executable and redirected entries can be omitted from this narrow view.
A valid CLI signature alone does not prove the outer application's ownership.
A verified Claude slot identifies the maintenance channel even when the desktop app is absent.

By default Codex discovery looks under the supplied home's Applications directory
and /Applications. Pass local directory URLs to replace both roots. An empty
array disables Codex discovery. Claude slots still come from the supplied home.

```swift
let discovery = DesktopDiscovery(home: home, applications: [customApps])
let codex = try await discovery.discover(.codex)
let report = try await discovery.discoverDetailed(.claudeCode)
let unsupported = report.skipped.filter { $0.reason == .unsupportedVersion }
```

`discoverDetailed` returns the same ordered candidates as `discover` plus skipped
entries. A `redirectedEntry` identifies a redirected Claude group or a symbolic
link in a slot listing without following it to classify the destination.
An `unreadableDirectory` identifies a group that cannot be listed or whose
children cannot be inspected. Entries that disappear during listing are ignored.
An executable URL marks a failed file check, including a missing executable in
a Claude slot. A bundle URL identifies invalid metadata, an unexpected bundle
identifier or an unsupported version. Claude requires three canonical unsigned
integer components. A suffix such as `-beta.1` or `+build.7` yields
`unsupportedVersion`. Missing optional Codex layouts, absent Claude groups and
hidden slot names produce no diagnostic. Keep skipped URLs local. Only candidates
can proceed to native verification.

By default each call verifies the publisher. For a direct standalone Codex executable,
pass `reusing: evidence` to reuse its native signature check while the file is unchanged.
For Codex, verification still checks the outer application seal. The Claude maintenance
channel does not attest to an installed desktop app. Claude and nested Codex CLI
bundles receive fresh validation because they can seal additional resources.
Discard the evidence on replacement. File identity
checks are snapshots and cannot enforce a future launch. Use OS launch constraints in
the host. A signature cannot establish version output, login or task readiness.

Use `AgentCLIMaintenance` for full PATH discovery, alias handling, independent probes
and guarded operations. The macOS `desktopDiscoveryComparison` test compares both views
on the same disposable fixtures. Its timings include different work. The SDK also
checks its helper, scans other roots and verifies publishers. The benchmark has no
pass/fail timing budget. The real app check reports the combined time for native signature verification and the outer application seal.

### Cancelling long signature scans

`verifyNative` and `verifyNativeDetailed` share a queue with two workers.
Cancellation lets a caller stop waiting with `CancellationError`. A cancelled
operation still waiting in the queue skips validation. Once a worker has entered
a synchronous Security.framework call, it can stay occupied until the call
returns. The worker checks cancellation between the native and parent scans.
After two such cancellations a new selection may still wait for a worker.
An immediate retry can duplicate the same scan.

Use one task owner per settings panel. The [Swift selection example](https://github.com/etoilee-ai/agent-cli-maintenance/blob/main/examples/swift/ClaudeSelection.swift)
handles the following cases.

- On a selection event, call `select(savedPath)`. Repeated requests for the
  same exact path share the pending UI update. Avoid triggering verification
  on every redraw, audio event or timeout. Distinct paths remain distinct even
  when they report the same version. Compare UTF-8 bytes because Swift string
  equality treats canonically equivalent Unicode spellings as equal.
- On a different selection, cancel the old task and check the new path. Compare
  a fresh request ID before publishing a result or clearing pending state.
  A late completion for A must not overwrite a later choice of A after visiting B.
- Call `clear()` on dismissal, deselection or possible file replacement.
  Recheck after replacement even when the path stays the same. If several views
  share a task, let its owner decide when the last interested view has left.
- Treat the displayed status as a snapshot. The example keeps no launch evidence.
  The host decides when to preverify, how to display progress, how long to retain
  evidence and how to keep scanning off the audio path.

### Selecting Claude Desktop

Run inventory asynchronously, restore the user's exact path, then verify the
selected candidate in the background. Avoid waiting for a signature scan on a
latency-sensitive interaction. A large signed CLI can take several seconds
to verify, and each additional bundled program needs its own validation.

```swift
import AgentCLIDiscovery

func selectedClaude(savedPath: String) async throws -> DesktopDiscovery.Verified? {
    let slots = try await DesktopDiscovery().discover(.claudeCode)
    guard let selected = slots.first(where: { $0.executable.path.utf8.elementsEqual(savedPath.utf8) }),
          let evidence = try await DesktopDiscovery.verifyNative(selected),
          evidence.managedBy == .claude, evidence.isCurrent else { return nil }
    return evidence
}
```

Ask the user to choose again if a selection disappears. Keep paths separate even
when versions and file contents match. At use time check the selection again and
discard stale evidence. `isCurrent` only compares the executable and its main plist.
Repeat full verification when current bundle integrity matters. The host owns
safe process launch and any evidence lifetime. A declared version is metadata.

With the full Swift SDK, a verified maintenance channel can guide the UI even
if the legacy plan reason is `unknownInstallation`. For example, given an
`UpdatePlan` named `plan`, use the following condition for Claude Desktop.

```swift
let managedByClaude = plan.desktop?.claudeDesktop?.publisher == .anthropic
    && plan.desktop?.maintenance == .parentApplication
```

### Optional local Claude benchmark

On a Mac with signed Claude Desktop slots, explicitly opt in from a checkout.

```sh
CLAUDE_DESKTOP_BENCHMARK_HOME="$HOME" swift test -c release --filter localClaudeDesktopBenchmark
```

To include the matching helper, also set `CLAUDE_DESKTOP_BENCHMARK_TOOL` to its
trusted absolute path. This enables ordinary discovery including the static npm
prefix lookup and fallback roots, with a minimal PATH. The helper group includes
Swift transport and JSON decoding. The SDK group also performs normal preflight.
Neither requests probes, login or updates. The default benchmark only uses Swift
inventory and native verification. Ordinary CI needs no personal installation.

Each group prints microseconds for its first timed call and nearest-rank p50,
p95, minimum and maximum over 20 serial warm calls by default. Set
`CLAUDE_DESKTOP_BENCHMARK_SAMPLES` to an integer from 1 through 1000 for each
group. Small runs are useful for smoke tests. With 20 samples, p95 is the second
slowest call. Repeat longer runs to check how often a spike recurs.

Inventory runs once before
timing to identify the sample. First-call results can include OS cache effects.
Compare equivalent work on the same machine. There is no performance threshold.

Only the per-slot Swift verification group enables internal timing. Output uses
slot numbers and layouts, and omits paths. Read the p95 and max sample lines
first. Each pairs one observed end-to-end duration with its own phases. Separate
phase percentiles can come from different calls and should never be summed.

| Field | What it measures |
| --- | --- |
| `queue` | Operation submission setup through worker start, including scheduling and any backlog |
| `identity`, `pathGuard` | Executable identity and open file checks, then path guard setup |
| `metadata`, `plistGuard` | Bundle metadata lookup and plist guard setup |
| `codeCreation`, `requirementCreation`, `validity` | Security.framework code creation, requirement compilation and signature validation |
| `validityCalls` | Actual calls to `SecStaticCodeCheckValidity`. Expect one per successful Claude slot per pass, including identical copies at different paths |
| `version`, `finalChecks` | Declared version reread, then identity and path guard rechecks |

Total time includes uninstrumented work such as resuming the caller. This serial
run gives a baseline for queue delay under light load. It cannot measure
contention in a busy host. If validity dominates, compare repeated runs on the
same signed build before changing concurrency. The helper and SDK groups time
whole requests across candidates. Their percentiles cannot isolate transport
cost or identify which Security call was slow.

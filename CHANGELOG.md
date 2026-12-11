# Changelog

## 0.2.0

- Keep standard GitHub runners and mandatory PR candidate checks; limit real-provider downloads/upgrades to relevant changes, with full main/release and scheduled/manual coverage. Detect PR changes from the merge base and fail closed on detection errors.

- Add runnable Rust and Node caller demos with explicit maintenance actions, caller-owned version requirements, cancellation/shutdown, and shared native-fixture acceptance tests on macOS and Windows.

- Reject non-regular lock files without blocking; preserve non-Unicode environment names and values (`HostEnv.vars` now uses native strings).
- Add `MaintenanceClient`, operation options, cancellation handles, a Tokio blocking-pool adapter, configurable phase/total budgets, and separate cleanup allowance.
- Share owned-process containment, exit observation and bounded cleanup; separate executable identity from update planning.
- Centralize transport DTOs, generate JSON schema/TypeScript declarations, and add structured error categories/stages while retaining existing error codes.
- Add the optional asynchronous npm `/client` API with typed results, bounded output, progress and cooperative cross-platform stdin cancellation.
- Cache Rust builds, reuse native compatibility artifacts across providers, and cancel obsolete PR builds without cancelling publication.

- Accept caller-supplied minimum/channel versions during installation planning, matching execution; Rust planning now takes `&Requirements` and returns `Result`.
- Add `Maintenance::update` for target-bound updates with caller cancellation and final verification under one guard; track both version probes and phase callbacks with the caller's shutdown gate.
- Propagate caller cancellation to initial and final installation version probes as well as update probes.
- Include machine-readable `reason: stopping | unconfirmed` on JSON shutdown errors; recovery decisions remain with the caller.
- Report lock-inspection I/O failures as errors instead of a busy installation plan.

- Minimum versions are supplied only by callers through `Requirements.minimum` or `--minimum`; provider metadata has no default floor. Authorization and user confirmation are caller policies.

- **Breaking:** use the `agent-cli-maintenance` executable, `AGENT_CLI_CODEX_PATH` / `AGENT_CLI_CLAUDE_PATH` overrides and the `agent-cli-maintenance` lock namespace; no legacy aliases or state migration are provided. Stop older maintenance processes before upgrading.
- **Breaking:** JSON protocol 2 removes host-only installation-plan fields and policy values. Rust probe errors use `CliProbeError` through `Error::Probe`; unconfirmed owned work reports `WORK_EXIT_UNCONFIRMED`.

- Reject selection and known npm payload changes during version verification, including the final update check.
- Cancel owned Unix processes on SIGTERM as well as Ctrl-C across maintenance and status probes.
- Retain cancellation across synchronous progress callbacks and phase transitions; document permanent Tokio signal dispositions.
- Preserve completed results after late cancellation and report signal-terminated authentication commands as failures.
- Isolate version probes to the supplied environment, home and working directory.
- Replace protected-system-shell fixtures with a native fixture and add shared macOS/Windows integration regressions.
- Document blocking Rust/Tokio integration, JSON results and recovery, installer trust and contributor checks.
- Add JSON `--help`/`--version` metadata, strict CI checks and Node.js 20/24 wrapper coverage.
- Update withdrawn pin-project-lite and serde lockfile entries to supported patch versions.
- Verify published npm/crates.io archives against tested candidates and run fresh registry consumers on macOS and Windows.
- Exercise real first installation and guarded native upgrades for both providers, with bootstrap drift checks and isolated CI homes.
- Add a stable required-checks branch gate and reject release tags outside merged main history.

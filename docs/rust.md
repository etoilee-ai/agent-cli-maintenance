# Rust embedding

Add the library with `cargo add agent-cli-maintenance`; Cargo resolves `agent-cli-contract` transitively. Hosts that only need shared types can use `agent-cli-contract` directly. The workspace pins Rust 1.97.0.

For unreleased changes, depend on a reviewed Git revision. Replace `FULL_COMMIT_SHA` with the revision you reviewed:

```toml
[dependencies]
agent-cli-maintenance = { git = "https://github.com/etoilee-ai/agent-cli-maintenance", rev = "FULL_COMMIT_SHA" }
```

## Synchronous hosts

Create one `HostEnv` snapshot and keep it consistent with the environment used to launch the CLI. `HostEnv.home` must be absolute. Its variables are the complete child environment, not additions to the process environment; on Windows their names must be uppercase. Version probes, installers and authentication commands use that snapshot, normalize HOME and USERPROFILE to `home`, and run from `home`.

```no_run
use agent_cli_maintenance::{host_env_from_process, inspect, providers, Error};

fn main() -> Result<(), Error> {
    let host = host_env_from_process()?;
    let selected = inspect(&host, providers::CODEX)?;
    println!("{} at {}", selected.version, selected.executable.display());
    Ok(())
}
```

## Tokio hosts

All APIs that run a process are **blocking**. Calling them directly inside an async task can panic when Tokio's runtime is nested and also blocks the executor. Use `spawn_blocking` for the whole operation, including its verification; use ordinary APIs without `_interruptible` in an embedded host. This example is compiled as a doctest:

```no_run
use agent_cli_maintenance::{host_env_from_process, providers, verify, Requirements, Error};

async fn check() -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let host = host_env_from_process()?;
    let verified = tokio::task::spawn_blocking(move || {
        verify(&host, providers::CODEX, &Requirements::default())
    }).await??;
    Ok(verified.satisfies_requirements())
}
```

Dropping or aborting the async `JoinHandle` does not cancel the blocking operation. Keep it until cleanup completes. For host shutdown, keep a `Maintenance` guard and call its `update`, `install` or `sign_in` method with an `Arc<shutdown::Shutdown>` and a `tokio::sync::watch` receiver. Set that receiver to `true` and keep it true until the operation returns to cancel work. Closing the shutdown gate refuses new work; cancelling already running work also requires the receiver. Dropping the sender without sending true is not cancellation. The guard must outlive the worker and its verification. `auth_status_with_shutdown` registers read-only status work with the shutdown gate.

## Signal ownership

The `_interruptible` entry points and `interruptible: true` permanently install Tokio's process-wide signal handlers. On Unix, the original SIGINT/SIGTERM default dispositions are not restored when the operation returns. Their cancellation consumer spans the whole operation, including progress callbacks, and then stops. A caller that continues working afterwards must maintain its own signal handling. Embedded hosts should use the ordinary APIs with explicit shutdown; synchronous progress callbacks must return cooperatively before cancellation can finish.

## Target-bound updates

Obtain `plan_update(&host, target)`, apply your application's authorization policy, then pass its `target_key` to `update_with_expected_target`. Whether to ask a user is the caller's decision. A manual plan or a missing target key cannot be used for a target-bound automatic update. The `update` convenience API has no target binding; use it only when the caller intentionally requests a fresh automatic selection.

Use `Maintenance::update` when an embedded caller needs target binding, cancellation and final verification together. It keeps the same guard through all phases and registers the operation with the supplied shutdown gate, including progress callbacks. The low-level `run` method only runs an updater and does not provide this combined contract. The methods return verification facts; the host decides what requirements to supply and whether to retry.

```no_run
use std::sync::Arc;
use agent_cli_maintenance::{Error, HostEnv, Maintenance, Requirements, Update, providers, shutdown::Shutdown};
use tokio::sync::watch;

async fn update_selected(
    host: HostEnv,
    target_key: String,
    requirements: Requirements,
    shutdown: Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
) -> Result<Update, Box<dyn std::error::Error + Send + Sync>> {
    Ok(tokio::task::spawn_blocking(move || -> Result<Update, Error> {
        let mut maintenance = Maintenance::acquire(&host)?;
        maintenance.update(
            providers::CODEX, &requirements, Some(&target_key), &shutdown, stopping, |_| {},
        )
    }).await??)
}
```

`install_plan(&host, target, &requirements)` now returns `Result<CliInstallPlan, Error>` so a state-directory I/O failure is distinguishable from `CliInstallAction::Busy`. Pass the same `Requirements` to planning and installation. Use `Requirements::default()` when the caller has no version constraints. These are Rust API changes in the unreleased 0.2.0 line; the CLI flags and structured shutdown `reason` are additive to JSON protocol 2.

The maintenance lock serializes this library's installation, update and login operations per user. Its file is `agent-cli-maintenance/update.lock` under `Library/Application Support` in the supplied macOS home, absolute `LOCALAPPDATA` (or `AppData/Local` under the supplied home) on Windows, and absolute `XDG_STATE_HOME` (or `.local/state` under the supplied home) on other systems. Existing state in earlier namespaces is not read or migrated; stop earlier maintenance processes before upgrading.

The lock cannot stop existing CLI work or exclude external package managers. The caller must prevent conflicting CLI work and wait for it to exit before maintenance, through final verification. Application-specific admission policy belongs to that caller.

Inspect `Error::TargetChanged`, `Error::Busy`, `Error::Manual` and `Error::Probe(CliProbeError)` by variant. The shared contract exports `PROTOCOL_VERSION` for its JSON shapes. Installer success alone does not prove that requirements were met: inspect `Update.after.satisfies_requirements()`. Only `Requirements.minimum` sets a version floor. With `None`, verification reports `minimum: null` and `meets_minimum: null` and imposes no minimum; `channel_version` is the authoritative channel tip supplied by your host, not a network lookup by this library.

`Inspection`, `Verification` and plan types serialize to the [JSON protocol](https://github.com/etoilee-ai/agent-cli-maintenance/blob/main/docs/protocol.md). Authentication exposes only `Authenticated`, `Required` or `Unknown`; retain that distinction in your UI.

# Rust embedding

Add the library with `cargo add agent-cli-maintenance`; Cargo resolves `agent-cli-contract` transitively. Hosts that only need shared types can use `agent-cli-contract` directly. The workspace pins Rust 1.97.0.

## Recommended facade

`MaintenanceClient` owns the environment snapshot and admission gate. Its mutation methods acquire and retain the maintenance lock through cleanup and final verification. Supply `OperationOptions` for requirements, target binding, cancellation and timeouts. Low-level entry points are available for custom integrations.

```no_run
use agent_cli_maintenance::{MaintenanceClient, OperationOptions, providers};

async fn inspect_cli() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let client = MaintenanceClient::from_process()?;
    let operation = client.spawn(OperationOptions::default(), |client, options| {
        client.inspect(providers::CODEX, options)
    })?;
    let _cancel = operation.cancellation();
    // Keep `_cancel` wherever the host handles cancellation; call _cancel.cancel() if needed.
    let inspection = operation.wait().await?;
    println!("{}", inspection.version);
    Ok(())
}
```

Cancellation is one-way and belongs to an operation. Use fresh options for a new operation after cancellation. `OperationHandle::cancel` requests cancellation; `wait` observes completion after cleanup. Dropping a handle does not cancel its worker. Client clones share admission and cancellation scope, including submitted workers that have not started yet.

Call `client.shutdown(deadline).await` to refuse new work, cancel in-flight/queued operations and wait for confirmed cleanup. It requests cancellation immediately, even before its returned future is polled. Poll it in a Tokio runtime with time enabled. An expired deadline returns `ShutdownError::Unconfirmed`; it neither certifies exit nor forcibly unwinds callbacks. You can wait again for the same workers. A worker that panics or reports unconfirmed cleanup keeps the gate unconfirmed. Retain operation handles when you also need their individual results.

Synchronous hosts can call `request_shutdown()` followed by `wait_closed(deadline)` on a blocking thread. `close()` only refuses admission and leaves existing cancellation handles unchanged. User callbacks must return cooperatively.

To compose with a host's existing gate, use `MaintenanceClient::with_shutdown(host, host_gate.clone())`. Operations register with both gates. `host_gate.close()` also cancels this client's operations; shutting down the client never closes the host gate or cancels sibling clients. Keep each client's scope separate from the host's other work. The host still owns process-wide signals, window-close policy and coordination with other applications.

```no_run
use std::{sync::Arc, time::{Duration, Instant}};
use agent_cli_maintenance::{MaintenanceClient, OperationOptions, host_env_from_process, providers, shutdown::Shutdown};

async fn close_host() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let host_gate = Arc::new(Shutdown::default());
    let client = MaintenanceClient::with_shutdown(host_env_from_process()?, host_gate.clone());
    let operation = client.spawn(OperationOptions::default(), |client, options| client.inspect(providers::CODEX, options))?;
    host_gate.close();
    client.shutdown(Instant::now() + Duration::from_secs(10)).await?;
    let _result = operation.wait().await;
    Ok(())
}
```

### Prepared updates

`prepare_update` returns a single-use `PlannedUpdate` owning its target name and metadata, client environment snapshot, requirements and target key. It has no borrowed lifetime and is `Send + 'static`, so a host can store it between requests or move it to another task after the original runtime `String` has been dropped. `plan()` and `requirements()` expose read-only information for the host's authorization UI. No maintenance lock is held while the user considers the plan. `execute` and `spawn` accept only execution controls: they cannot replace the target or requirements. They acquire the lock and recheck target identity before updating. A changed target requires a new plan; there is no automatic retry. Manual plans can be displayed but cannot execute automatically.

```no_run
use agent_cli_maintenance::{MaintenanceClient, OperationOptions, ExecutionOptions, Target, providers};

async fn authorized_update(client: MaintenanceClient) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let prepared = client.spawn(OperationOptions::default(), |client, options| {
        let name = String::from("Runtime adapter");
        client.prepare_update(Target { name: &name, ..providers::CODEX }, options)
    })?.wait().await?;
    // Present prepared.plan() and prepared.requirements(), then apply the host's authorization policy.
    // Continue only after that policy permits execution.
    let updated = prepared.spawn(ExecutionOptions::default(), |phase| println!("{phase:?}"))?.wait().await?;
    println!("Requirements satisfied: {}", updated.after.satisfies_requirements());
    Ok(())
}
```

A plan is consumed on execution, including on failure. Planning budgets and cancellation apply to preparation; `ExecutionOptions` supplies fresh execution budgets and cancellation. Planning does not reserve files against external programs. Installation keeps its separate planning/execution API because an absent installation has different identity preconditions.

`Timeouts` supplies probe, authentication, update, installation, login and cleanup budgets. An optional `total` limits the whole operation, including time spent in synchronous progress callbacks. Callbacks must return cooperatively. Cleanup has a separate allowance, and failure to confirm exit remains `shutdown/unconfirmed`. Timeout budgets are scoped to the calling thread and its internal current-thread runtime, restored on return or panic, and never stored as global defaults. The blocking methods still require `spawn_blocking` when used inside Tokio; `client.spawn` handles that boundary.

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

`install_plan(&host, target, &requirements)` returns `Result<CliInstallPlan, Error>` so a state-directory I/O failure is distinguishable from `CliInstallAction::Busy`. Pass the same `Requirements` to planning and installation. Use `Requirements::default()` when the caller has no version constraints.

The maintenance lock serializes this library's installation, update and login operations per user. Its file is `agent-cli-maintenance/update.lock` under `Library/Application Support` in the supplied macOS home, absolute `LOCALAPPDATA` (or `AppData/Local` under the supplied home) on Windows, and absolute `XDG_STATE_HOME` (or `.local/state` under the supplied home) on other systems.

The lock cannot stop existing CLI work or exclude external package managers. The caller must prevent conflicting CLI work and wait for it to exit before maintenance, through final verification. Application-specific admission policy belongs to that caller.

For low-level APIs, inspect `Error::TargetChanged`, `Error::Busy`, `Error::Manual` and `Error::Probe(CliProbeError)` by variant. `MaintenanceClient` returns contextual errors: match those variants on `error.root()`, and use `error.response()` for the operation stage and diagnostic category. The shared contract exports `PROTOCOL_VERSION` for its JSON shapes. Installer success alone does not prove that requirements were met: inspect `Update.after.satisfies_requirements()`. Only `Requirements.minimum` sets a version floor. With `None`, verification reports `minimum: null` and `meets_minimum: null` and imposes no minimum; `channel_version` is the authoritative channel tip supplied by your host, not a network lookup by this library.

`Inspection`, `Verification` and plan types serialize to the [JSON protocol](https://github.com/etoilee-ai/agent-cli-maintenance/blob/main/docs/protocol.md). Authentication exposes only `Authenticated`, `Required` or `Unknown`; retain that distinction in your UI.

`HostEnv.vars` stores `OsString` keys and values so unrelated native environment entries survive unchanged. Use `.into()` when inserting strings, `var` for text values, and `var_os` for paths or native values. Do not convert the whole environment with lossy Unicode conversion. `Installation` has optional `method` execution metadata; set it when constructing an installation directly, or use `None` to retain command-derived metadata. Public result types live in `agent-cli-contract` and remain re-exported from this crate. `Error::response()` supplies transport diagnostics; `Error::root()` accesses the underlying variant of a contextual error.

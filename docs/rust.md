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

### Cleanup evidence and derived environments

`client.status()` reports local pending registrations, closure, and sticky `unconfirmed` cleanup evidence. `client.check_admission()` checks whether new work is allowed without registering it; actual operations still check atomically when admitted. `Shutdown` exposes the same methods. Unconfirmed cleanup takes precedence over ordinary closure. A worker panic reports `ShutdownError::Unconfirmed` from `OperationHandle::wait`.

Dropping admitted work without confirmation, including panic, permanently refuses further admission in that gate. This evidence also reaches the parent supplied to `with_shutdown`, so creating a replacement client with the same parent cannot clear it. There is no reset API. Keep that gate for the lifetime of the host scope. An unrelated fresh gate has independent state; do not recreate gates to bypass unconfirmed cleanup. Hosts decide how this state affects their own sessions and UI. Existing admitted work remains tracked and can finish; call `shutdown` to cancel and drain it.

A waiting deadline expiring is different: it does not mark pending work as permanently unconfirmed. A later wait can succeed after the work confirms exit. Do not infer sticky failure from `wait_closed(now)`; read `status().unconfirmed` instead.

For probes requiring a modified environment, call `let probe_client = client.with_environment(effective_host);`. It shares the original client's admission, cancellation and cleanup scope, including its parent gate. Closing either client closes both. The environment snapshots and previously prepared plans remain immutable. For configuration replacement with separately cancellable generations, use `with_shutdown(new_host, same_host_gate.clone())` and cancel the retired client; retain the shared parent across generations.

### Structured diagnostics (0.3)

Use `error.stage()` or `error.response().stage` to distinguish final `Verify` failures from installation/update execution. Cleanup uncertainty always reports `Cleanup`, even through an operation context. `error.root()` retains the concrete cause; final installation verification no longer converts probe errors into strings.

`Error::Probe(CliProbeError::VersionInvalid { .. })` means a version could not be parsed using the provider format. `VersionOutputTooLarge { agent, limit }` identifies a bounded-output violation. Other typed causes include missing CLI, launch failure, timeout and unsuccessful exit. Do not classify `Error::Message` as a version error or infer error stages from progress callbacks.

JSON errors include optional `probe` diagnostics with a discriminant `kind` and the cause's fields. The generated Node/TypeScript types expose the same union. `detail` remains display text, not a machine-readable classifier. JSON protocol 2 keeps its existing error codes and optional-field compatibility. Rust consumers upgrading from 0.2 must update exhaustive `CliProbeError` matches and `ErrorResponse` struct literals for the new variants/field.

Keep request/plan IDs, configuration generations, session admission, progress presentation and restoration policy in the host. Share the cleanup gate, map structured diagnostics to UI messages, and retain the prepared plan until explicit authorization. The independent registry consumer and desktop controller demonstrate this separation.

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

For a failed first install, `error.install_diagnostic()` returns optional [step and exit facts](protocol.md#first-install-diagnostics). Match `error.root()` to recover the underlying error through context wrappers. When updating Rust source, account for the new `Error::InstallContext` variant and optional fields on `Outcome`, `ErrorResponse` and `PayloadTransfer`. JSON clients can omit all new fields.

Use `MaintenanceClient::install_with_progress` for phase events with an optional verified `bootstrap_bytes` value. Read `event.step` for the optional substep. The existing `install` callback receives each phase once. When `capabilities(target).payload_progress` is true, an event can also include a `transfer` with observed body bytes, an optional length, an attempt ID and a state. Follow the [progress rules](protocol.md#progress-and-cancellation) when handling retries or unknown lengths. The install budget covers both the bootstrap download and installer execution.

To opt into [stall detection](protocol.md#slow-networks) on supported first installers, set `options.timeouts.download_stall = Some(Duration::from_secs(60))`. Set `options.timeouts.pause_install_during_download = true` to exclude reliably observed downloads from the install budget. The total always applies.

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

## Read desktop status

Use `agent_cli_maintenance::capabilities(target)` for build support. Use `client.check(target, &options, Some(&saved))?` for [combined facts](protocol.md#a-read-only-desktop-check) on an existing launcher or pass `None` on first use. Check `action` and `authentication` independently.

## Resolve a launch

Use `agent_cli_maintenance::cli::with_search_dirs(host, &dirs)?` to prepend absolute search directories to a host snapshot before constructing the client. Call `client.resolve(target, &options, None)?` and check `problem` before using [the launch information](protocol.md#reproducing-a-launch).

## Remember a launcher

Persist the inspected `executable` and pass its absolute path to `client.prepare_update_for(target, &options, Some(&saved))`. Review the returned plan before consuming it. The same guard is available through `client.login_for(target, &options, Some(&saved))`. A different selection returns `Error::LauncherChanged` through `error.root()`. See [the protocol](protocol.md#remembering-a-discovery) for recovery and the lifetime of a plan.

## Candidate paths

Use `client.discover(target, &options, false)` for launch facts or pass `true` to run version probes. Inspect `CandidateProbe` for each result. For a selected unpinned candidate use `cli::with_search_dirs(host, candidate.search_dir.as_slice())` and retain the same environment across checks and maintenance. Pass the selected executable to `check`, `login_for` and `prepare_update_for`. See [choosing among installations](protocol.md#choosing-among-installations).

`cli::candidate_paths(&host, target)` enumerates potential launchers without running them. A pin is exclusive even if invalid. On macOS the Codex inventory includes ChatGPT and Codex application paths. Read
`application_owner` on a candidate, check or update plan for verified [application maintenance](protocol.md#choosing-among-installations).
Repeated paths combine their sources. Sources explain where a name was found and provide no permission to update it. Keep the search directory as well as the executable, since a Windows npm binary can be nested below its prefix.

The extra search roots include `PNPM_HOME`, macOS `~/Library/pnpm`, `~/.npm-global`, the npm prefix environment variable and a literal absolute or `~/` prefix from the supplied home's `.npmrc` (up to 64 KiB). npm commands live under `bin` on Unix and directly under the prefix on Windows. No profile or npm command runs. These roots only participate in candidate enumeration unless supplied to normal discovery. nvm fallback directories now sort by semantic version, newest first.

For Unix Node scripts, resolution recognizes absolute Node interpreters and common `env node` shebangs. Version and authentication probes look for Node beside the launcher, then beside its resolved script, then along the remaining search path. Package managers retain their own runtime lookup.

## Host-owned login

Use `client.login_plan(target, &options, remembered)` and inspect `LoginAction`. Only `LoginAction::Login` supplies a command and a login key. Set `OperationOptions.expected_target` to that key for `client.auth_status_for(target, &options, plan.launch.executable.as_deref())` before and after external execution. Use the same client and host. Search directories supplied via `cli::with_search_dirs` already occur in the host PATH. See [host-owned login](protocol.md#host-owned-login) for consent, execution, verification and cleanup.

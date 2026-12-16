# JSON protocol version 2

This document describes the native executable. For npm-only terminal reports and interactive help see [Terminal reports](node.md#terminal-reports).

Run `agent-cli-maintenance --version` to read `{"name":"agent-cli-maintenance","version":"0.6.7","protocol_version":2}`. The package version changes with releases; protocol version 2 describes the shapes below. `--help` returns `usage` and the supported `agents` array. These metadata operations do not discover a provider or run an installer.

For provider operations, use `agent-cli-maintenance OPERATION AGENT [OPTIONS]`. AGENT is `codex` or `claude-code`. The `--probe` and `--bind-probe` switches take no value. Other operation options use separate argument/value pairs. Only `--search-dir DIR` can repeat. Unknown options and incomplete pairs fail. Pass arguments as an array rather than constructing a shell command.

Every normal return writes one JSON object and newline to stdout. Exit 0 means the requested operation succeeded; exit 1 means an error, a login that did not authenticate, or unmet version requirements. A signal or forced termination can prevent any response. Consumers must tolerate unknown object fields and must not parse human-readable `detail` text as a machine code. Changes to existing field meanings or removal of fields require a protocol version change.

## Operations and results

Operations that run children also accept [native timeouts](#native-timeouts).

| Operation | Options | Result |
| --- | --- | --- |
| `doctor` | `--probe` | Home-relative display paths, selection, advisory update facts and structured findings. |
| `discover` | `--probe` | Ordered `candidates` array with launch facts, sources and version evidence. |
| `capabilities` | None | Protocol version, provider, build OS and architecture, packaging and supported operations. |
| `check` | `--remembered-launcher PATH`, `--minimum VERSION`, `--channel-version VERSION` | Combined facts for one selection. |
| `resolve` | `--remembered-launcher PATH`, `--bind-probe` | Launch facts and optional problem without executing the provider. |
| `inspect` | `--expect-probe KEY` | An inspection: `executable`, `resolved`, `version`, `method`. |
| `plan` | `--remembered-launcher PATH` | `plan`, `program`, `args`, `executable`, `remove_env`, `target_key`, optional execution `method`. |
| `update` | `--expect-target KEY`, `--minimum VERSION`, `--channel-version VERSION` | `before` inspection or null, optional `before_error`, and `after` verification. |
| `verify` | `--minimum VERSION`, `--channel-version VERSION` | A verification object. |
| `install-plan` | `--minimum VERSION`, `--channel-version VERSION` | `action`, `publisher`, `source`, `location`, `detail`. |
| `install` | `--minimum VERSION`, `--channel-version VERSION` | `after` verification and `authentication`. |
| `login-plan` | `--remembered-launcher PATH` | [Host-owned login](#host-owned-login) decision, launch facts and optional command and key. |
| `auth-status`, `login` | `--remembered-launcher PATH`, also `--expect-target KEY` for auth-status | `authentication`: `authenticated`, `required` or `unknown`. |

Versions use SemVer. `executable` is the selected launcher; `resolved` is its canonical target at inspection. `method` is `npm`, `homebrew`, `native`, `winget`, or null if no updater was identified. Version probes recheck the selected launcher, file identity and known provider payloads before reporting success.

An automatic plan has `plan.automatic: true`, normally `plan.reason: null`, and an updater command. `target_key` is an opaque equality precondition; retain it unchanged only until execution and request a fresh plan after `target_changed`. It is not a signature or an authorization token. `plan.automatic` can be true while `target_key` is null if identity binding failed; callers requiring target-bound updates must require both. `args` are literal updater arguments, while `plan.commands[].command` is display/recovery text quoted for a Unix shell or PowerShell. Hosts should invoke `update`, not execute that display text.

Manual reasons are `unknown_installation`, `custom_path`, `missing_manager`, `unsupported` and `requires_elevation`. A successful `plan` command means a decision was produced, including manual decisions.

First-install actions are `install`, `ready`, `update`, `repair`, `unsupported` and `busy`. A plan does not perform installation. Pass the same explicit version requirements to `install-plan` and `install`; omitting them imposes no version floor or channel requirement. `ready` means the selected installation meets those requirements. A real lock conflict produces `busy`; a lock inspection I/O failure returns a nonzero error, not a busy plan. Installer phases are `downloading`, `installing` and `verifying`, reported through the progress callback or stderr events rather than installation-plan fields. The library does not encode application-specific admission rules or operation identifiers.

## A read-only desktop check

Call `capabilities codex` to read `operations` without discovering a local CLI. `bundled` describes the released platform matrix. macOS arm64 and x64 and Windows x64 have bundled executables and reviewed first-install recipes. The JSON `arch` uses Rust names (`aarch64` or `x86_64`), while npm uses `arm64` or `x64`. Check `operations` for `install` independently of whether the build is bundled in npm. `interactive_login` is false for the JSON transport. Use `--version` to check protocol compatibility and treat an older executable rejecting the capabilities request as lacking these extensions.

Call `check codex --minimum 1.0.0` with your own requirements and optionally a remembered launcher. Exit 0 means the check completed. Inspect `launch.problem`, `verification`, `authentication`, `action`, `can_update` and `manual_reason` separately. A `ready` installation can require login. Authentication cannot establish entitlement, connectivity or readiness for a task. A null authentication was not probed. An inconclusive or timed-out status probe yields `unknown`.

| Observation | Host action |
| --- | --- |
| `action: install` | Review `install-plan` before an explicit first install. |
| `action: update` | Version requirements are unmet. When `can_update` is true obtain a fresh bound plan before confirmation. Otherwise inspect `manual_reason` and the manual plan. |
| `action: repair` | Inspect `launch.problem` or `probe.kind`. Avoid installing over an existing or broken selection. |
| `action: unsupported` | Offer a manual path. |
| `busy`, `manual_required`, `target_changed` or `shutdown` | Follow [structured recovery](#structured-errors-and-recovery). Discard a changed selection. Stop automatic retries on unconfirmed cleanup. |

The check runs at most one version probe and one status probe. No installation, update or sign-in runs. The check does not return an update key or reserve a future launch.

## Doctor reports

Check for `capabilities.doctor == true` before requesting a report. An absent flag means unsupported. The optional flag keeps `capabilities.operations` readable by older protocol 2 clients that reject unknown operation names. The CLI accepts `doctor codex` and `doctor claude-code`. The shortcut `doctor` returns `{"reports":[…]}` for Codex then Claude Code. The shortcut accepts only optional `--probe`. For a specific provider the same search directories, version probe and timeout controls apply as for discovery.

```sh
agent-cli-maintenance doctor
agent-cli-maintenance doctor codex --probe
```

Default inventory does not run candidates. Only pass `--probe` if you trust the discovered launchers. The operation never requests login, installation or updates. A completed report exits 0 even when it contains warnings or errors. Operation failures use the normal error response. Rust callers use `client.doctor(target, &options, probe)`, Swift uses `try await client.doctor(.codex)` and Node uses `run('doctor', 'codex', { probe: true })`.

Each report contains the provider display name, OS, architecture, probe flag, selection problem, update availability and reason, launchers and findings. The optional `launcher` index in a finding is zero-based. Selection matches the resolved environment, including overrides and fallback directories. It does not predict shell aliases or another app’s PATH. The optional `on_path` indicates an exact directory match in the supplied PATH for the launcher or one of its `aliases`. Alias paths refer to the same discovery candidate and are never probed separately.

- `version` records a successful CLI probe. Without one, a recognized native installation can provide an `inferred_version` from the resolved release path. For verified Claude Desktop entries, `desktop.claude_desktop.declared_version` is bundle metadata. Neither hint participates in version comparisons.
- `owner` identifies the verified managing app. Group Codex native and wrapper entries by owner and `owner_path`, and Claude Desktop fixed and downloaded entries by owner. Keep the individual paths, probe outcomes and selection within each group. `desktop_unverified` means app management could not be established.
- `different_versions` is informational. `older_selected_version` compares independent launchers only and excludes pre-release alternatives when the selection is stable. No remote latest-version lookup is performed. Always request a new plan before an update.

Home prefixes become `~`. Other paths may contain sensitive text. Reports omit authentication, raw probe errors, updater arguments and target keys. Treat paths as display-only. The web checkers accept either the selected provider’s report or the combined response.

## Version checks with a confirmation step

Newer helpers accept `resolve --bind-probe` (Node `bindProbe: true`) to include a `probe_key` in the launch facts without executing the CLI. Review the executable and resolved path. Keep the same environment, including any single-launcher override. Pass the opaque key to `inspect --expect-probe KEY` (Node `expectedProbe`) only after confirmation. Rust clients use `prepare_probe` and `inspect_bound`. The helper checks file identities for the launcher, recognized npm entry and known payloads immediately before spawning and after probing. On Unix and Windows this includes file status change time as well as modification time. It also checks Node for recognized Node shebangs on Unix and Node-backed npm .cmd entries on Windows. Other interpreters such as /bin/sh and arbitrary scripts or dependencies loaded at runtime fall outside the check. File metadata cannot prove file contents or publisher identity. Only approve paths you trust. Discard stale keys. If an older helper rejects either option or lacks a key, stop and upgrade the helper. Never retry with an unbound inspection. Probe keys cannot authorize an update or login.

## Choosing among installations

On first use, check for `discover` in `capabilities.operations`. Run `discover codex` for a filesystem inventory. It never runs the candidates. Pass `--probe` only when willing to execute version commands from these locations with the supplied environment. No authentication, network checks, updates or installs are requested. The library never changes the default selection based on a probe.

The search covers supplied directories and PATH, normal fallback locations, pnpm and npm prefixes (including a bounded static user `.npmrc` prefix), and the provider's standalone launcher. See [candidate paths](rust.md#candidate-paths). An explicit override is exclusive even if invalid. An empty array means no candidates were found. A nonempty array can consist entirely of broken installations.

- `launch` uses the same fields as `resolve`. Check `launch.problem` before using it.
- `sources` explains where the launcher was found. The `path` source includes the environment PATH, supplied search directories and automatically added desktop search roots. It does not prove membership in the user's PATH, publisher identity or ownership. Only a fresh plan can establish automatic update eligibility.
- `aliases` lists other launchers grouped by resolved file, Node path, update method and pin requirement. Only the primary path's probe is reported. A failed probe does not suppress an alternative alias.
- `probe.status` is `not_requested`, `unavailable` (see the launch problem), `ok` with `version`, or `failed` with a typed `error`. Version probes run sequentially. One per-copy timeout permits the next probe after cleanup. Cancellation, unconfirmed cleanup, a changed target or a total timeout stop the operation.
- `requires_pin` is true for an existing explicit override or a Windows command script or nested native npm entry shadowed by a top-level executable. Keep the override for a pinned copy. Selecting a shadowed launcher requires an explicit manual pin. Never treat a missing native npm entry's leftover shim as a usable candidate.

On macOS, Codex discovery also checks ChatGPT.app and Codex.app in the user and system
Applications directories. It checks the wrapper in `Contents/Resources/codex-cli/bin`
and the direct program in `Contents/Resources` across both roots before appending the
nested native program at `Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex`
as additional search paths (`path`). This leaves ordinary resolution, explicit overrides and
the host's first choice unchanged. A missing nested CodexCLI payload makes the wrapper unusable.

For these layouts, a discovery candidate can include `codex_entrypoints`. The `native`
and optional `wrapper` paths describe the expected layout even if one entry is missing.
A wrapper and its native program have independent launch and probe results. A native
entry is `recommended` within its layout only after publisher verification, with no
launch problem and no failed probe. This preference does not choose between apps.
Use that candidate's search directory and launcher to select it. A pinned or remembered
wrapper never silently resolves to its native counterpart.

Candidates, `check` and `plan` may include `application_owner` with `name`, `bundle_id`,
`bundle_path` and `maintenance: "parent_application"`. macOS validates the signed name,
identifier, team and sealed resources offline. Both apps can use `com.openai.codex`.
Offer to update the named application, then check the same launcher again. The legacy
manual reason describes the lack of an independent updater. Entries inside app bundles
(including aliases resolving into them) have no automatic update, key or suggested commands.
Absent ownership gives no assurance of provenance. Do not infer it from a path, or automatically
probe an unfamiliar executable. Lightweight `resolve` does not validate application signatures.

On macOS, `discover`, `plan` and `check` may also report `desktop`. Its `kind` describes the
layout (`native` or `wrapper`). A non-null `publisher` requires offline Developer ID verification
of the actual CLI, including the team and executable identifier. For the ChatGPT shell entry
the outer resource seal must also validate. A signed native CLI can remain usable when
the outer seal is damaged, in which case publisher evidence alone confers no update rights.
For OpenAI entries, a null `desktop.publisher` means the publisher could not be verified.
For Claude, always read the [nested publisher](#claude-desktop-on-macos) instead.
When publisher verification fails, discovery can list the entry
but returns `unavailable` for a requested probe. Execution through selection, including
login and status, rejects it. A missing `desktop` field gives no trust assurance.
Verification failures retain the `verify` stage. Only direct Codex programs can reuse a successful
publisher check within one operation while their file identities are unchanged.
Claude and nested Codex CLI bundles require fresh verification on each validation,
including their signed resources. Selection also tracks their external Info.plist.
Application seals are always revalidated. Every alias is
checked for links escaping a desktop bundle before that reuse.
Evidence describes one snapshot. Hosts launching a CLI themselves must revalidate it.
Lightweight `resolve` is for path checks only.

For example, suppose the first copy fails and the host chooses a working second copy. Save its `search_dir` and `launch.executable` together. The search root can differ from the executable's parent on Windows. Prepend the saved root before the same original search inputs. Use the remembered launcher as an equality check for `resolve`, `check`, `login` and `plan`. Run login only on explicit request.

```sh
tool=agent-cli-maintenance
"$tool" discover codex --probe --probe-timeout-ms 5000 --total-timeout-ms 30000
# Example values chosen by the host from a successful unpinned candidate.
dir="$HOME/.local/bin"
saved="$dir/codex"
"$tool" check codex --search-dir "$dir" --remembered-launcher "$saved"
"$tool" plan codex --search-dir "$dir" --remembered-launcher "$saved"
```

After reviewing and confirming that fresh automatic plan, pass the same search inputs and its `--expect-target KEY` to `update`. Bound verification refuses to run another launcher if the updater loses the selected copy. Repeat the guarded check afterwards. Never retry without the guard, persist the key, or automatically switch because a remembered launcher failed, disappeared or needs login.

## Reproducing a launch

Every provider operation except `capabilities` accepts additional absolute search directories. For example, `agent-cli-maintenance resolve codex --search-dir /opt/tools/bin --search-dir /opt/node/bin` searches those directories in order before PATH and the built-in fallback directories. An explicit pin retains priority. Preserve these inputs across operations. Supply the host environment directly without sourcing shell profiles.

If an npm launcher refers to an inaccessible script, selection fails before starting a provider probe. The error includes `launch_problem: "broken_launcher"` and names both paths in the diagnostic.

A successful `resolve` returns `executable`, `resolved`, `method`, `path_prepend`, `node` and `problem`. Check `problem` first. Values include `missing_cli`, `invalid_override`, `not_executable`, `broken_launcher` and `missing_runtime`. Treat an unusable candidate as diagnostic evidence only. For a usable selection, launch the absolute `executable` with the host environment, prepending the returned directories in order to the same search PATH. Keep `resolved` for diagnostics. On Windows a selected `.cmd` requires a launcher capable of running command scripts.

For a standard Unix `#!/usr/bin/env node` entry or recognized Windows npm JavaScript shim, `node` identifies the runtime found with the launcher directory first. A null problem cannot guarantee that a custom wrapper's dependencies are present. Verify the version and resolve again when launching. No shell profile or complete environment is returned.

## Remembering a discovery

Save the absolute `executable` returned by inspection. Keep the same environment when planning, confirming and executing. For example, run `agent-cli-maintenance plan claude-code --remembered-launcher /Users/me/.local/bin/claude`. The path constrains the discovery result without changing search order. A matching explicit override still produces a manual `custom_path` plan.

On exit 1 with `target_changed`, check the optional `launcher_change` object. It includes `remembered`, the currently `selected` path (possibly null) and a `reason` of `missing` if the saved entry disappeared or `mismatch` otherwise. Ask the user to review the selection. Never fall through to first installation. `login` accepts the same guard and checks under the maintenance lock before probing authentication.

A successful comparison only identifies the launcher path. Its resolved release may have changed. For every update obtain a fresh automatic plan with a non-null `target_key`, confirm it, and call `update --expect-target KEY`. Discard the key afterwards. Compare `after.installation.executable` to the remembered launcher before accepting the next launch. Both `install` and `update` reject `--remembered-launcher` as an execution argument.

## Host-owned login

Use `login` for library-managed execution, locking, cancellation and verification. Hosts that need their own interaction can check for `login-plan` in `capabilities.operations`. The existing `interactive_login` flag stays false. Neither operation exposes a stream of authentication output through JSON.

Run `login-plan AGENT` with the same search directories, environment and saved launcher as `check`. Planning can run the official status probe. It never starts login. The result includes the provider ID, `launch` facts and this decision:

| `action` | `authentication` | Host behavior |
| --- | --- | --- |
| `login` | `required` | Review the supplied `command` and request consent. |
| `authenticated` | `authenticated` | Skip login. |
| `manual` | `unknown` | Offer manual recovery. |
| `unavailable` | null | Inspect `launch.problem` and restore the selection. |

Only `login` supplies a non-null `command` and `target_key`. Keep this short-lived result in memory. For example, a host that selects a second copy of Claude Code should:

1. Retain `launch.executable` as the saved launcher. Immediately after consent, run `auth-status claude-code --remembered-launcher PATH --expect-target KEY` with the original search options. Proceed only on a successful `required` response.
2. Spawn the absolute `command.program` with the literal `command.args` array. A native program can point to the specific release behind the saved launcher. Use a platform-appropriate launcher for Windows command scripts. Never interpolate values into shell source.
3. For that child, set the working directory, HOME and USERPROFILE to `command.cwd`. Preserve the planning environment and form PATH in order from `command.path_prepend`, the repeated `--search-dir` inputs, absolute entries of the original PATH, then `command.path_append`. Use the platform path separator. These adjustments already account for the program, so omit `launch.path_prepend`.
4. After child cleanup repeat the guarded status call. Only `authenticated` confirms sign-in. Use `check` or `resolve` with the saved launcher for additional facts. Discard the plan after use or on any error. On `target_changed`, review the selection and request a fresh plan.

The login key checks provider, command, launcher and known payload identities, runtime, home, configuration path and search order. It permits credentials to change and also works for explicit pins. Update keys and login keys are independent. The key proves neither user consent nor trust in a binary. Preserve all other environment inputs yourself.

Planning and guarded status report `busy` on observed lock contention. No lock spans these calls or the external process. The host must serialize its operations and handle consent, sensitive I/O, cancellation, timeout and process-tree cleanup. Never log raw output, authorization URLs, codes or credentials. A change after the last check can still race process creation. Use managed `login` when cross-process maintenance exclusion is required.

## Migrating to protocol 2

Use the `agent-cli-maintenance` executable and the `AGENT_CLI_CODEX_PATH` / `AGENT_CLI_CLAUDE_PATH` overrides. Earlier command names and override variables have no compatibility aliases. First-install plans no longer contain the reserved `phase` and `operation` fields or host-policy enum values. Keep application-specific policies and progress state in your host model. Rust callers use `CliProbeError` through `Error::Probe`; unconfirmed owned work reports `WORK_EXIT_UNCONFIRMED`.

The maintenance lock uses an `agent-cli-maintenance` directory under the OS user-state root. Earlier state directories are not read or migrated. Stop earlier maintenance processes before upgrading: processes using different lock namespaces do not serialize each other. See [Rust embedding](rust.md) for state locations and lifetime requirements.

## Verification and unmet requirements

Example success:

```json
{
  "installation": {
    "executable": "/home/example/.local/bin/codex",
    "resolved": "/home/example/.codex/packages/standalone/releases/example/bin/codex",
    "version": "0.174.0",
    "method": "native"
  },
  "minimum": "0.173.0",
  "meets_minimum": true,
  "channel_version": null,
  "channel_status": "unknown"
}
```

`minimum` and `meets_minimum` are null when the caller omits `--minimum`. The library has no default version floor. Minimum-version and authorization policies belong to the caller. Channel status is `unknown`, `current`, `behind` or `ahead`; the channel tip comes from `--channel-version`, not a network lookup. Success requires `meets_minimum != false` and `channel_status != "behind"`. Being ahead of the channel is accepted.

If the installed CLI is below the floor, `verify` returns the same shape with `meets_minimum: false` and exit 1. If installation/update completed but verification requirements were unmet, `update` returns its normal `before`/`after` shape with exit 1. A first install that fails its verification returns `verification_failed`. `auth-status` may return `required` or `unknown` with exit 0 because the status read succeeded; `login` returns exit 0 only for `authenticated`.

## Structured errors and recovery

Example failure:

```json
{"error":"target_changed","detail":"CLI selection changed; request a new plan or verification"}
```

| `error` | Host recovery |
| --- | --- |
| `target_changed` | Rediscover, obtain a new target key and apply the caller's authorization policy before retrying. Do not reuse the old key. |
| `manual_required` | Show the included `plan` and offer the appropriate provider/package-manager recovery. |
| `busy` | Wait for the current maintenance operation to finish; prevent conflicting CLI work. |
| `shutdown` | Wait for owned work to stop. `reason: "stopping"` reports cancellation or closed admission. `reason: "unconfirmed"` means cleanup was not confirmed; do not assume it is safe to retry. Use `reason`, never parse `detail`. |
| `timed_out` | The deadline expired. Inspect the installation before another attempt; preserve any Homebrew recovery guidance in `detail`. |
| `installer_failed` | Show the bounded installer diagnostic and inspect the resulting installation. Failure can leave partial upstream changes. |
| `integrity_failed` | The bootstrap differs from the reviewed SHA-256 pin. Use manual official installation or a reviewed library update; never bypass the check. |
| `plan_changed` | Inspect the included first-install `plan` and follow its new action. |
| `verification_failed` | Inspect the installed CLI and repair the selected copy or required version. |
| `manual_login` | Offer the official terminal login command in `detail`, then recheck `auth-status`. |
| `failed` | Argument, environment, I/O, version-format or other failure. Display `detail`; correct the cause before retrying. |

### First-install diagnostics

A failed `install` can include `install_diagnostic`. Branch on the existing error, stage and shutdown reason first. A host can then use the facts to choose localized recovery guidance.

```json
{"error":"installer_failed","category":"execution","stage":"install","detail":"installer failed: command exited with code 1","install_diagnostic":{"step":"download_payload","tool":"curl","exit_code":60,"installer_exit_code":1,"transfer_id":2}}
```

- `step` identifies `download_bootstrap`, `verify_bootstrap`, `run_installer`, `download_payload`, `verify_installation` or `check_authentication`. Unknown facts may be absent.
- Interpret `exit_code` only together with `tool` (`curl`, `sh`, `bash` or `powershell`). A PowerShell status cannot identify an HTTP failure. Native timeouts and signal termination have no tool exit code. Only a confirmed nested failure includes the outer `installer_exit_code`. The JSON executable has its own separate exit status.
- For measured transfers, `transfer.exit_code` belongs to a single curl attempt. A failed attempt may be recovered. The final diagnostic identifies a downloader failure only when a reviewed final source fails with the expected script exit, or a monitored attempt stalls. Otherwise the script failure stays at `run_installer`. Correlate by `transfer_id` within one operation.
- Raw first-install command output, URLs, headers and proxy settings are excluded from these diagnostics. Do not parse `detail`. A timeout, integrity failure or uncertain cleanup retains its existing error code.

### Shutdown responses

```json
{"error":"shutdown","reason":"unconfirmed","detail":"WORK_EXIT_UNCONFIRMED: could not confirm that owned work exited"}
```

`reason` describes an observed condition; retry and recovery policy belongs to the caller. Other error responses do not include this shutdown reason. Existing human-readable diagnostics are retained for display.

Authentication commands intentionally do not return raw provider output. Installer error diagnostics may contain local paths or package-manager output; redact them before sharing a bug report.

On Unix, independently terminating an authentication child with any signal returns `failed`; `shutdown` is reserved for actual host or operation cancellation. A signal-killed probe is not a successful status read and cannot be reported as `required` or `unknown` with exit 0. A completed authentication result remains valid if a signal arrives only after the work completes.

## Native timeouts

Check `capabilities.native_timeouts` before using these optional protocol 2 flags with an independently bundled executable. A missing field means support is unknown. Each value is a positive decimal integer in milliseconds, up to 4294967295. Unsupported combinations, duplicates and out-of-range values fail at the request stage.

| Flag | Node `timeouts` key | Applies to | Default |
| --- | --- | --- | --- |
| `--probe-timeout-ms` | `probeMs` | Each version probe in discover with --probe, inspect, verify, check, install-plan, install and update | 3000, or 10000 for Windows .cmd and Windows stdin-controlled operations |
| `--authentication-timeout-ms` | `authenticationMs` | Status in auth-status, login-plan, check, install and login | 10000 |
| `--download-stall-timeout-ms` | `downloadStallMs` | No output growth during an observed macOS payload attempt | off |
| `--install-timeout-ms` | `installMs` | Bootstrap download and upstream installer together | 300000 |
| `--update-timeout-ms` | `updateMs` | Update steps together | 180000 |
| `--login-timeout-ms` | `loginMs` | Login command | 300000 |
| `--total-timeout-ms` | `totalMs` | All of the above operations, including probes and callbacks | Unset |
| `--cleanup-timeout-ms` | `cleanupMs` | Cleanup of each owned process tree | 5000 |

After consent, a slow connection might call for `agent-cli-maintenance install codex --install-timeout-ms 1800000 --total-timeout-ms 1860000`. This allows up to 30 minutes for the download and installer, with a 31-minute ceiling on cooperative work including verification. The native deadline now also controls curl in place of its separate 120-second cap. The upstream installer may impose its own limits.

Discovery accepts a total budget even without probes. The probe and cleanup flags require `--probe` for discovery. A total budget caps each remaining phase. Increasing it alone leaves phase limits unchanged. Synchronous callbacks must return cooperatively. Cleanup has an independent allowance even after timeout or cancellation. Wait for the final response, and handle `shutdown` with `reason: "unconfirmed"` before allowing conflicting work.

### Slow networks

If `capabilities.download_stall_timeout` is true, an install may opt into `--download-stall-timeout-ms 60000` (Swift `Timeouts(downloadStall: 60_000)`). Only a reliably observed, active payload attempt starts a stall clock. Growth resets it and a retry starts a separate clock. Allow for buffering, scheduling and callback latency. Silence from an opaque installer or metadata request is never a stall signal.

With a stall budget alone, the default 300-second install allowance covers the bootstrap and unobserved work, pausing for observed transfers. An explicit `--install-timeout-ms` keeps a fixed deadline, even if equal to the default. An explicit total always caps the operation. Rust callers setting `Timeouts.download_stall` directly can also set `pause_install_during_download` to opt into pausing. Unsupported CLI adapters reject the flag. If observation becomes unavailable, normal install limits apply. Official upstream limits, including Codex's primary asset timeout and mirror fallback, remain in force. A timeout requests tree cleanup and never bypasses verification or the maintenance lock.

## Progress and cancellation

During updates, stderr carries newline-delimited `{"phase":"inspect"}`, `{"phase":"update"}` and `{"phase":"verify"}` events. Installation uses `downloading`, `installing` and `verifying`. Events indicate progress, not success. Terminal login may also stream the provider's plain text directly to the terminal, so stderr is not universally a JSON-only channel.

Install events may also include a `step`. It names the observed activity, without implying completion. Expect repeated phases. Clients should fall back to the coarse phase when the step is missing or unfamiliar.

| Phase | Steps in that phase |
| --- | --- |
| `downloading` | `download_bootstrap` followed by `verify_bootstrap` |
| `installing` | `run_installer` and any observed `download_payload` attempts |
| `verifying` | `verify_installation` followed by `check_authentication` |

The authentication step is a read-only status probe. It never starts sign-in. An already installed CLI skips the bootstrap and installer steps. A failure or cancellation can end the sequence early. No step is inferred for version resolution, extraction or configuration from installer messages.

For a first install, `downloading` covers only the bootstrap script. After SHA-256 verification the event may be `{"phase":"installing","step":"run_installer","bootstrap_bytes":12345}`. This is the measured length of that script. The upstream installer owns the payload transfer and installation. Never infer a payload total, percentage or completion from the script length. An already installed CLI can go straight to `verifying`.

On macOS, `capabilities.payload_progress` advertises optional observation of payloads downloaded by the reviewed Codex and Claude Code first installers. A private adapter delegates their supported file transfers to system curl with curlrc disabled. Requests outside those recognized downloads retain the installer’s original curl search order. The adapter keeps the original destination, time limits, fallback and integrity checks. It reads no terminal text. Windows, unrecognized requests and opaque steps remain indeterminate.

```json
{"phase":"installing","step":"download_payload","transfer":{"id":1,"state":"active","received_bytes":4096,"total_bytes":8192}}
```

- A transfer is one payload attempt within the installer. Reset the display for each new ID, including mirrors and uncompressed retries. Never sum attempts. A short transfer or a pre-existing output may have only a terminal event.
- Active counts sample bytes written to a fresh file. Final counts use curl’s body size. A positive total is optional and comes from an unambiguous final HTTP 200 response. Only calculate a percentage for that attempt when a total is present. Return to indeterminate installation after `completed` or `failed`. The installer may retry or reject a complete file.
- Treat missing observations as unknown. Use the final verified install result to declare success. Phase-only Rust callbacks still receive only phase transitions. Rust code constructing progress events directly should set `step: None` and `transfer: None` when omitting a sample.

Unix SIGINT and SIGTERM cancel owned work and produce a `shutdown` response after cleanup when confirmation succeeds. Windows console Ctrl-C supports cancellation; forced termination is not graceful. A timeout is bounded process ownership, not transactional rollback. See [the ownership design](design.md).

Errors additionally include `category` and, when known, `stage`. Existing `error` codes retain their meanings. Categories distinguish invalid input, environment, I/O, probe, execution, state, cancellation, timeout and verification failures. Stages identify the operation or boundary that reported the error. Use these fields for diagnostics; retry and authorization policy remain with the host.

`--cancel-stdin` selects the cooperative subprocess adapter. A single `cancel\n` on stdin requests cancellation; EOF alone does not. This mode does not register process-wide signal handlers. It waits for the same owned-process cleanup as the Rust facade before responding and is intended for the bundled Node client. Direct terminal use should keep the default signal-aware mode.

The complete serialization schema and generated TypeScript declarations ship as `npm/protocol.schema.json` and `npm/protocol.d.ts`. Rust request/result/error/progress types are defined in `agent-cli-contract::protocol` and result types remain re-exported by the maintenance crate.

A recognized update plan can have no display commands when its native path or required environment cannot be represented in shell text. The additive `method` field records execution metadata independently; `plan.automatic` still describes native execution eligibility. Never substitute a generic command when `plan.commands` is empty.

The JSON adapter requires Unicode-representable home, configuration and selected executable paths for mutating operations. It checks these before installation, update or login and reports a structured environment-stage error if they cannot be represented. Rust callers retain native path support, including target-bound updates. Unrelated non-Unicode environment values remain preserved.

### Probe diagnostics

Errors may include `probe`, a tagged object with `kind`: `missing_cli`, `version_check`, `version_timeout`, `version_exited`, `version_invalid`, or `version_output_too_large`. See the generated schema for each variant's fields. The optional field is additive within protocol 2. Use `stage: "verify"` for final verification failures and `stage: "cleanup"` with `reason: "unconfirmed"` for uncertain cleanup; do not parse `detail` or infer failure stages from progress events.

### Claude Desktop on macOS

Discovery searches two locations under the supplied home's `Library/Application Support/Claude`.
The fixed slots in `claude-code-fixed/<slot>` precede the downloads in `claude-code/<version>/<build>/`.
Each location must contain `claude.app/Contents/MacOS/claude`. Within each group, results
are sorted by descending numeric x.y.z version from the CLI bundle's Info.plist, then ascending
path. Existing search roots keep their priority. A saved launcher still selects an exact path.

`desktop.claude_desktop.layout` is `fixed` or `download`. Its `declared_version` is metadata,
separate from the version returned by an optional probe. Only trust the managed copy when
`desktop.claude_desktop.publisher` is `anthropic` and `desktop.maintenance` is `parent_application`.
The older protocol 2 field `desktop.publisher` stays null for Claude so existing clients can decode the response.

For update presentation, prefer this verified maintenance channel over the legacy
`plan.reason` or `check.manual_reason`. A managed copy can report `unknown_installation`
because it has no independent updater. A pinned path can report `custom_path`.
Both remain manual with empty commands, no program and no target key.
An independent Claude installation can share the same signing identity without
sharing that maintenance channel. Even byte-identical fixed and downloaded copies
remain separate selections. Retain each launcher's own search directory and path.

Direct the user to Claude Desktop for updates. The download can outlive the desktop app,
so the tool never invents a parent bundle path or reports the inner CLI as the parent.
An invalid signature, mismatched identifier or escaping link cannot authorize a probe.

### Desktop verification diagnostics

Protocol 2 clients can optionally read `desktop.diagnostic` on discovery and plans,
or `desktop_diagnostic` on a rejected selection error. The outer error stage remains
`verify`. Older tools can omit the diagnostic. Rust callers constructing `DesktopEntry`
or `ErrorResponse` should initialize the new optional field and handle
`Error::DesktopVerification` in exhaustive matches.

- `target` identifies the `native` program or the `parent_application` seal.
- `stage` records the failed step, one of `path_validation`, `metadata`, `identity`,
  `code_creation`, `requirement_creation` or `signature_validation`.
- `os_status` preserves the signed 32-bit OSStatus when Security returned one.
  No paths, certificate details or localized error messages are included in this object.

A diagnostic never grants trust. A parent failure can coexist with a verified native
Codex publisher, but gives no ownership and cannot authorize the wrapper.
A missing diagnostic alone gives no assurance. In restricted hosts, test both file
access and offline signature verification in the final signed app. A status such as
`-67061` cannot distinguish environmental restrictions from invalid content by itself.
Keep rejecting unverified programs. Do not loosen requirements or request broader
permissions based solely on this status.

The independent Swift product offers `try await DesktopDiscovery.verifyNativeDetailed(candidate)`.
Use `result.verified` as with `verifyNative` and inspect `result.diagnostic` for the target,
stage and optional `osStatus`. Cancellation still throws `CancellationError`.
Inventory-only Swift wrappers return no evidence and no diagnostic.
An inaccessible directory or a candidate filtered during inventory can yield no row
and therefore no verification diagnostic. Swift callers can use
[`discoverDetailed`](examples.md#swift-desktop-inventory) for separate inventory
diagnostics before verification. These are local to the Swift discovery product.

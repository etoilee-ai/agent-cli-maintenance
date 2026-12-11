# Maintenance and process ownership

## Selection and verification

Discovery follows the host's explicit override, search path, and known installer locations without sourcing a shell profile. An override owns selection even if it is broken. Unknown, pinned, elevated or unsupported installations remain manual rather than guessing an updater from PATH alone.

An update target key binds the selected launcher, canonical file identity, known npm entries/payloads, manager location, arguments, home and provider config location. Native path bytes (Unix) or UTF-16 units (Windows) are length-delimited in the fingerprint without lossy text conversion. Keys are opaque and should be regenerated after upgrading the maintenance library. The key is an identity precondition, not an authorization decision; authorization and any user confirmation belong to the caller. Execution acquires the per-user advisory lock and rechecks that binding before launching an updater. Native updates execute the bound release while preserving the launcher's identity where required by the provider.

Inspection snapshots selection before the version probe and rediscovery after it. A changed launcher, same-path file replacement or known npm payload change fails with `target_changed`. Verification is a point-in-time result; external programs can change an installation after it returns. File identity is not a cryptographic attestation against a malicious local account capable of rewriting the installation and restoring metadata.

## Owned child processes

Unix work runs in a dedicated process group. The leader's exit is observed without reaping, preserving the group ID until cleanup signals the group and consumes the real exit status. Windows work starts suspended, enters a kill-on-close Job Object, and then resumes; job accounting confirms the tree has exited. Output capture is bounded, and drain tasks cannot keep maintenance open indefinitely.

The standalone entry points handle Ctrl-C and Unix SIGTERM, cancel the current operation and wait for owned work before releasing the maintenance guard. Version probes use the same cleanup discipline. Detached Unix sessions are outside the owned process group. SIGKILL, machine shutdown and Windows forced process termination cannot run graceful Rust cleanup; Windows job closure still terminates contained descendants.

An interruptible operation keeps one signal consumer running from entry through final verification, including synchronous progress callbacks and the gaps between phases. Cancellation stays latched across those phases, so a callback returning after a signal cannot start another owned child. Callbacks must return cooperatively; a signal cannot forcibly unwind user callback code.

Cancellation prevents additional owned work and stops work still in flight. If an operation has already completed and produced a verified result, a later signal does not replace that completed result with a shutdown error.

Tokio's signal registration changes process-wide disposition permanently: dropping a listener does not restore the default Unix SIGINT or SIGTERM behavior. After an interruptible API returns, its operation watcher stops, but later signals no longer have their original default behavior. A caller that continues running must keep its own signal consumer active. Reserve `_interruptible` APIs and `interruptible: true` for standalone processes that own signal handling; embedded hosts should use non-interruptible APIs and explicit shutdown instead. See [Tokio's signal caveats](https://docs.rs/tokio/1.54.1/tokio/signal/unix/struct.Signal.html#caveats).

Embedded APIs do not install signal handlers unless the caller explicitly selects an `_interruptible` API or sets `interruptible: true`. The caller owns admission policy and shutdown. Closing `Shutdown` refuses new work; signalling the watch receiver cancels running maintenance. Every admitted task must explicitly confirm exit. A dropped work handle without confirmation leaves `WORK_EXIT_UNCONFIRMED`, so a caller cannot confuse a timeout or failed spawn setup with proof of completion.

The lock is per user and cooperative. It does not lock out external npm/Homebrew/provider updaters or stop existing CLI work. Preserve it through rediscovery, process cleanup and final verification. Do not delete its lock file: replacing that inode would let two callers hold different locks.

## Installer trust anchors

First installation downloads only adapter-declared HTTPS bootstrap bytes, checks a size cap and SHA-256, and executes the reviewed script. Upstream scripts select and validate their platform release payloads. A mutable bootstrap URL changing its bytes deliberately fails closed until a maintainer reviews and updates the pin.

To update a trust anchor, review the actual script changes, record the URL/revision and new digest in the PR, and exercise first installation and subsequent update on the affected native OS. Never update a digest solely to make a failing download pass. Package-manager updates retain the trust configuration of that package manager; this library does not turn every upstream release payload into an independently pinned artifact.

## Failure recovery

Installation and update are not transactions. A failed or cancelled upstream installer may have modified files. Rediscover and verify the selected installation before another attempt. Preserve the distinction between an unknown authentication state and a confirmed signed-out state. Recovery and error mappings are in the [protocol reference](protocol.md).

## Internal boundaries

`identity` provides file and package fingerprints to selection and planning. Discovery does not depend on the update orchestration module. The shared `process` module owns containment, non-reaping exit observation and bounded, confirmed tree cleanup for both version probes and installer/authentication commands. Individual command paths retain their different output and interpretation policies.

`MaintenanceClient` composes admission, cancellation, budgets and locking. The transport DTOs are in `agent-cli-contract::protocol`; the standalone CLI and optional Node client are adapters over those types. Shutdown coordination stays in its own module and is not part of serialized requests. Neither layer sets a provider minimum version, authorizes maintenance, or retries automatically.

Lock opening is nonblocking on Unix and validates the opened descriptor as a regular file. FIFO and directory state entries fail rather than hang or masquerade as contention. Environment snapshots preserve native strings; text interpretation is limited to fields that need it. Recovery-command generation checks native environment presence. When a selected path or required standalone override cannot be represented in shell text, planning omits recovery commands. Execution method, native paths, arguments and environment remain intact; display limitations do not disable an otherwise recognized automatic update. Explicit executable overrides still remain manual with `custom_path`.

The high-level client's local admission scope spans submission through worker completion, including queued blocking-pool work. Each operation has a private cancellation channel linked to the caller and client shutdown; cancelling a client does not mutate a shared caller token. Host gate closure propagates downward through removable close listeners, invoked outside the gate lock. Work registers with the host as well as the client, and contextual cleanup failures remain unconfirmed at both levels.

Prepared updates retain immutable selection and requirement snapshots. They never hold locks while awaiting authorization and cannot accept replacement policy at execution; the existing identity check still runs under the maintenance lock. Desktop framework dependencies and UI state live exclusively in the independent example application.

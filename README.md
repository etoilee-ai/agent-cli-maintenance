# Agent CLI Maintenance

A Rust library and JSON executable for hosts that use local Codex CLI or Claude Code installations. A host can plan an update for the executable it selected and independently check which copy it will launch next. Installation, login and update run only when explicitly invoked by the caller. Authorization, user confirmation, version requirements, admission and recovery policies belong to the caller.

## Node.js

Install with `npm install @etoilee-ai/agent-cli-maintenance`. The package contains both native executables and has no runtime npm dependencies or install scripts.

```js
import { run } from '@etoilee-ai/agent-cli-maintenance/client';

const result = await run('inspect', 'codex');
if (result.kind === 'error') {
  console.error(result.error);
} else {
  console.log(result.value.version, result.value.executable);
}
```

The typed asynchronous client handles progress, output validation and cooperative cancellation. See the [Node.js integration guide](docs/node.md) for caller-owned requirements and target-bound updates. `executablePath()` from the root export is available for direct process integration.

Desktop hosts can copy the matching executable from `native/darwin-arm64/` or `native/win32-x64/` into application resources at build time. Preserve the Unix executable bit. End users of a bundled native binary do not need Node.js.

## Rust

Run `cargo add agent-cli-maintenance`. `MaintenanceClient` owns the environment snapshot and operation lifecycle; `OperationOptions` supplies caller requirements, cancellation and timeouts. `with_shutdown` composes with a host gate; `shutdown(deadline)` cancels and drains owned work. `PlannedUpdate` binds a reviewed update to its environment, requirements and target. In Tokio hosts, `client.spawn` runs blocking work on the blocking pool. Synchronous hosts can call its methods directly. See the [Rust embedding guide](docs/rust.md) for examples and shutdown handling.

Cargo resolves `agent-cli-contract` transitively. Applications that only need shared types can depend on that crate directly.

Only macOS arm64 and Windows x64 are bundled. Intel macOS, Windows arm64 and Linux have no bundled executable, even though npm's separate `os` and `cpu` lists cannot express these paired restrictions. `executablePath()` throws on an unsupported pair. Node.js 20 or later is required only for the npm wrapper.

For complete integrations, see the [Node.js host example](docs/node.md), [Rust embedding guide](docs/rust.md), [JSON protocol and recovery reference](docs/protocol.md), and [process ownership design](docs/design.md). Rust process-running APIs are synchronous; use `client.spawn` or `tokio::task::spawn_blocking` in an async host.

For runnable Rust and Node callers, see [the demo guide](docs/examples.md). Both default to inspection and demonstrate explicit installation/update, caller-owned version requirements, progress, cancellation, shutdown and failure recovery. Their shared acceptance suite uses isolated fake providers on both supported operating systems.

## JSON protocol

The executable is `agent-cli-maintenance`. Each call writes one JSON result to stdout. Progress events go to stderr. Exit zero means success for the requested operation. Read stdout on nonzero exit for structured errors and unmet verification requirements.

`agent-cli-maintenance --help` and `agent-cli-maintenance --version` also return JSON. The version response identifies both the package version and JSON protocol version.

| Operation | Host usage |
| --- | --- |
| `inspect` | Get the executable, resolved path, owner and version. |
| `plan` | Read the automatic or manual decision and opaque target key. |
| `update` | Pass `--expect-target KEY` to bind execution to that plan. |
| `verify` | Rediscover from the original host environment. Pass `--minimum VERSION` and optionally the known `--channel-version VERSION`. |
| `install-plan` / `install` | Pass the same optional version requirements to both operations; inspect the first-install plan, then install using the reviewed upstream bootstrap. Recheck authentication. |
| `auth-status` / `login` | Read the login state or start the provider's official sign-in flow. |

Pass `codex` or `claude-code` after the operation. Preserve the host's environment across planning and execution. `AGENT_CLI_CODEX_PATH` and `AGENT_CLI_CLAUDE_PATH` are explicit overrides. A pinned copy, an unidentified installation or one needing elevation can return a manual plan. For interactive sign-in, run `agent-cli-maintenance login <agent-id>` from a terminal. The provider can display its browser fallback URL directly on that terminal. Piped and embedded hosts receive only the authentication result. If the browser asks for a code to be pasted into the CLI, or does not open, cancel and use the provider’s terminal login command (for Codex, `codex login`), then recheck `auth-status`.

## Supported installations

| Platform | Codex | Claude Code |
| --- | --- | --- |
| macOS arm64 | Official standalone first install/update, npm, Homebrew | Official native first install/update (stable/latest), npm in the selected prefix, both Homebrew casks |
| Windows x64 | Official standalone first install/update, npm | Official native first install/update (stable/latest), npm, official user-scoped WinGet package. System-scoped WinGet requires manual action. |

Each adapter declares its owner, updater and first-install trust anchors in `src/providers`. When upstream changes an installer, verify its contents and SHA-256 before updating the pin. Recheck the launcher, update and verification results on the affected native OS. Run `cargo test --workspace --locked` for the host-independent regressions.

The independent upstream compatibility workflow checks bootstrap drift and real first installation/native upgrades for both providers on both supported OSes. It runs on relevant PR changes and daily, using disposable runner homes and no provider credentials. See [release and compatibility validation](docs/releasing.md).

Verification checks selection identity before and after the version probe, including known npm payloads. It detects changes during that probe; it does not reserve an executable against later changes by another application. Preserve the host environment and resolve again when launching. Unix Ctrl-C and SIGTERM cancel owned work and wait for cleanup; embedded callers should use the explicit shutdown APIs. See [cancellation and recovery](docs/design.md).

## Release

Pull requests run formatting, strict clippy, all-feature tests, demo acceptance and documentation checks on both supported platforms. CI produces one npm tarball, installs it on fresh macOS and Windows runners with Node.js 20 and 24, and verifies the packaged wrapper, client and Node demo. Relevant runtime or packaging changes additionally exercise a guarded real npm upgrade, verification and a shadowing old CLI; main and release runs always include that rehearsal. Documentation, ordinary demo and fixture-only changes avoid real provider downloads while retaining candidate validation. See the [CI trigger matrix](docs/releasing.md). Download the **npm-candidate** artifact for a release rehearsal.

Set up the npm scope and publishing permission before the first release. Configure npm trusted publishing for GitHub repository `etoilee-ai/agent-cli-maintenance`, workflow `release.yml`, environment `npm`. If the new package needs token-based bootstrap, supply a publish-capable granular token as the `NPM_TOKEN` secret of the `npm` environment. Follow your npm account's publishing and 2FA requirements.

For a stable release, update both Rust crate versions, the contract dependency and the npm package version, refresh Cargo.lock, merge the reviewed commit and push a matching `vX.Y.Z` tag. The tag workflow checks the versions and publishes the **same tarball** that passed both installed-host jobs. The release also publishes the Rust workspace to crates.io in dependency order after both installed-host checks pass. Configure the `CARGO_REGISTRY_TOKEN` secret in the `crates-io` environment with publishing rights for both crates, including new-crate permission for first publication.

Release tags must point into merged main history. After both registries are published, macOS and Windows jobs download the public archives, compare their hashes to the tested candidates, install the npm package and compile independent crates.io consumers. The [release guide](docs/releasing.md) explains the main-branch gate, verification reports and failure recovery.

To publish the Rust crates for an existing npm version, run this workflow on `main` with the `publish_crates` input enabled. The default manual run only builds and tests.

See [CONTRIBUTING.md](CONTRIBUTING.md) for local checks and fixture conventions, [SECURITY.md](SECURITY.md) for vulnerability reporting, and [CHANGELOG.md](CHANGELOG.md) for release details.

MIT licensed. See LICENSE.

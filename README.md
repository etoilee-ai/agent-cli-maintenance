# Agent CLI Maintenance

**English** · [简体中文](README.zh-CN.md)

[![npm](https://img.shields.io/npm/v/%40etoilee-ai%2Fagent-cli-maintenance)](https://www.npmjs.com/package/@etoilee-ai/agent-cli-maintenance)
[![crates.io](https://img.shields.io/crates/v/agent-cli-maintenance)](https://crates.io/crates/agent-cli-maintenance)
[![CI](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/release.yml/badge.svg?branch=main)](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/release.yml)
[![MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**Updated your CLI but still seeing the old version?** Agent Doctor finds the copy of Claude Code or Codex CLI your terminal runs, compares local installations and helps verify your update.

[Website](https://etoilee-ai.github.io/agent-cli-maintenance/) · [Try Codex without installing](https://etoilee-ai.github.io/agent-cli-maintenance/codex/?demo=1) · [Try Claude Code](https://etoilee-ai.github.io/agent-cli-maintenance/claude-code/?demo=1) · [Simulate PATH](https://etoilee-ai.github.io/agent-cli-maintenance/#simulator) · [Integrate the SDK](https://etoilee-ai.github.io/agent-cli-maintenance/developers/)

For example, npm updated Codex to 0.115.0 but your terminal still finds the standalone 0.113.0 first. Here’s an excerpt from a simulated report.

```text
Agent Doctor  /  Codex · 2 launchers
! An older local version is selected.

› native  0.113.0  Selected by Doctor
  ~/.local/bin/codex

  npm  0.115.0
  ~/.npm-global/bin/codex
```

## Check your CLI

On macOS (Apple silicon or Intel) or Windows x64, use Node.js 20+ in the affected terminal. Choose one of the two methods below and run the command for your CLI.

`npx` downloads the tool. **`--probe` runs available launchers to read their versions.** Omit it to check files first if you are unsure which launchers to trust.

### Read a terminal summary

Use `--human` for a readable summary. You can finish the check entirely in your terminal.

```sh
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor claude-code --probe --human
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor codex --probe --human
```

### Analyze in the browser

Open the [Claude Code checker](https://etoilee-ai.github.io/agent-cli-maintenance/claude-code/) or [Codex CLI checker](https://etoilee-ai.github.io/agent-cli-maintenance/codex/) and run the matching `--interactive` command. Press **C** then Enter to copy JSON and choose **Paste & analyze** in the browser. The report includes local paths and is analyzed only in that tab.

```sh
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor claude-code --probe --interactive
npx @etoilee-ai/agent-cli-maintenance@0.6.7 doctor codex --probe --interactive
```

<details>
<summary>Troubleshoot PATH and preview repairs</summary>

Omit `--interactive` to copy JSON manually. Omit the provider as well to check both CLIs.

Follow the next step on the result card or open **View full report** for details. For stable npm installations, **Check for updates** queries npm for the official package name only. Other installations use their own update channel.

If the shell finds a different copy or no command, choose that result to review PATH. Test a trusted directory in the current session before saving changes. For npm, **Update incomplete** shows both versions. Recheck until you reach the target.

Before changing anything, compare the selection with `type -a claude` on macOS or `Get-Command claude -All` in PowerShell. Substitute `codex` for `claude` as needed. Then [preview a repair](docs/node.md#interactive-repair-in-the-npm-cli) with either command.

```sh
npx @etoilee-ai/agent-cli-maintenance@0.6.7 fix claude-code
npx @etoilee-ai/agent-cli-maintenance@0.6.7 fix codex
```

A healthy local check ends automatically. In `fix`, answer **y** only for a path you trust. Press **d** for other installations and actions, including update previews. Checking npm online is optional. Type `UPDATE` to authorize an update or `MOVE` to back up an eligible broken link. Press Enter to decline.

</details>

## More tools

[<img src="https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/website/public/catch.png" width="22" height="22" align="absmiddle" alt=""> **Catch**](https://github.com/etoilee-ai/catch) · Search Claude Code and Codex chats by project to find past decisions.

[<img src="https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/website/public/openhoot.svg" width="22" height="22" align="absmiddle" alt=""> **OpenHoot**](https://github.com/etoilee-ai/openhoot) · On macOS 15+, dictate offline or talk to Codex or Claude Code.

[<img src="https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/website/public/deer.svg" width="22" height="22" align="absmiddle" alt=""> **HeyDeer**](https://heydeer.ai/?utm_source=agent-cli-maintenance&utm_medium=referral&utm_content=readme) · Get automatic reviews on GitHub pull requests. Free for open source.

## For developers

[TypeScript](https://etoilee-ai.github.io/agent-cli-maintenance/developers/#typescript) · [Rust](https://etoilee-ai.github.io/agent-cli-maintenance/developers/#rust) · [Swift](https://etoilee-ai.github.io/agent-cli-maintenance/developers/#swift) · [JSON protocol](docs/protocol.md) · [Examples](docs/examples.md)

Run `npm install @etoilee-ai/agent-cli-maintenance`, then use the [TypeScript client](docs/node.md#typed-asynchronous-client) to list Codex launchers without running them.

```js
import { run } from '@etoilee-ai/agent-cli-maintenance/client';

const result = await run('doctor', 'codex');
if (result.kind === 'error') {
  console.error(result.error);
} else {
  console.log(result.value.launchers);
}
```

Paths in a [Doctor report](docs/protocol.md#doctor-reports) are for display only. Use `discover` to choose a launcher.

**Update the copy your app launches.** Review the plan, obtain confirmation and verify the same path and version afterward.

[crates.io](https://crates.io/crates/agent-cli-maintenance) · [npm](https://www.npmjs.com/package/@etoilee-ai/agent-cli-maintenance) · [Desktop example](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/desktop) · [Releases](https://github.com/etoilee-ai/agent-cli-maintenance/releases) · [MIT](LICENSE)

**Supported platforms** — macOS on Apple silicon or Intel, and Windows x64. Use Rust 1.97+ to embed the library or Node.js 20+ for the npm client. You can also bundle the native JSON executable without a Node.js runtime.

![Desktop example inspecting a simulated Claude Code installation, setting a minimum version, confirming an update and verifying the same path](https://raw.githubusercontent.com/etoilee-ai/agent-cli-maintenance/main/media/desktop-update.gif)

*The [desktop example](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/desktop) runs against a simulated CLI. It finds 2.1.89, requests 2.1.90 as the minimum and verifies the result after confirmation.*

## Why the selected copy matters

A user can have a standalone CLI and an npm copy on the same machine. An npm upgrade can succeed while your desktop app still launches the older standalone binary.

1. **Inspect** the CLI using the same environment your app uses to launch it.
2. **Plan** an update for that installation. Show the user the proposed action or manual instructions.
3. **Confirm** in your app. A prepared Rust update rechecks the target before execution. If it changed, show a fresh plan and ask again.
4. **Verify** the selected path and version after the update. Your app supplies any minimum or channel version it requires.

Your app decides when to install, update or sign in. It also controls user consent, session conflicts and recovery. The library reports progress, supports cancellation and tracks whether its child processes have exited.

## Platform support

| Platform | Codex CLI | Claude Code |
| --- | --- | --- |
| macOS arm64 / x64 | Official standalone install and update, npm, Homebrew | Official native install and update (stable/latest), npm in the selected prefix, both Homebrew casks |
| Windows x64 | Official standalone install and update, npm | Official native install and update (stable/latest), npm, official user-scoped WinGet package |

First installs use the official standalone or native installer. Other listed methods cover existing installations. System-wide WinGet installations require manual action. A custom path, an unidentified installation or a required privilege elevation can also lead to a manual plan.

The npm package includes all three native executables starting with 0.4.0. Windows arm64 and Linux have no bundled executable. npm checks OS and CPU separately, so installation alone does not prove the pair is supported. `executablePath()` rejects unsupported pairs.

## Inspect one launcher as JSON

With Node.js 20+ and an existing CLI on a supported platform, run either command. `npx` fetches the maintenance package. Inspection runs the selected CLI's version probe without installing, updating or signing in to the provider.

```sh
npx @etoilee-ai/agent-cli-maintenance inspect codex
npx @etoilee-ai/agent-cli-maintenance inspect claude-code
```

The JSON response includes the executable, resolved path and version. Use `AGENT_CLI_CODEX_PATH` or `AGENT_CLI_CLAUDE_PATH` to select a specific copy. If the CLI is missing, use `install-plan` to preview the proposed installation.

### Rust

```sh
cargo add agent-cli-maintenance
```

```rust no_run
use agent_cli_maintenance::{MaintenanceClient, OperationOptions, providers};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = MaintenanceClient::from_process()?;
    let cli = client.inspect(providers::CODEX, &OperationOptions::default())?;
    println!("{} at {}", cli.version, cli.executable.display());
    Ok(())
}
```

This example is synchronous. In Tokio, use `client.spawn` for blocking operations. Use `prepare_update` to hold a single-use plan across a confirmation dialog, `with_shutdown` to share a host gate and `shutdown(deadline)` to cancel and drain work. The [Rust guide](docs/rust.md) covers these flows. Cargo includes [agent-cli-contract](https://crates.io/crates/agent-cli-contract) transitively.

### Node.js and TypeScript

```sh
npm install @etoilee-ai/agent-cli-maintenance
```

```js
import { run } from '@etoilee-ai/agent-cli-maintenance/client';

const result = await run('inspect', 'codex');
if (result.kind === 'error') {
  console.error(result.error);
} else {
  console.log(result.value.version, result.value.executable);
}
```

The [typed client](docs/node.md) handles progress, output validation and cooperative cancellation. For updates, keep the plan's `target_key` and supply it as `expectedTarget` after confirmation. Keep the same environment and version requirements. The package has no runtime npm dependencies or install scripts.

### Swift Package Manager

For macOS apps that only need desktop inventory, try the experimental
[`AgentCLIDiscovery` product](docs/examples.md#swift-desktop-inventory). It uses system APIs
and runs without a helper. Pin a commit containing this prototype.

The [embedded Swift app](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift-app) shows how to pin release assets, verify the target architecture and sign a bundled helper.

Add this repository as a package dependency and link the `AgentCLIMaintenance` library product (Swift 6, macOS 13+). Pin the revision alongside the corresponding trusted native tool. Bundle that tool separately for the host architecture. The library uses Foundation and system APIs and needs no Rust or Node runtime.

```swift
import AgentCLIMaintenance

let client = MaintenanceClient(executable: bundledTool)
let inventory = try await client.discover(.codex, probe: true)
if let choice = inventory.value.candidates.first(where: { $0.probe.status == .ok && !$0.requiresPin }) {
    let selection = try Selection(.codex, candidate: choice)
    let status = try await client.check(selection)
    let plan = try await client.loginPlan(selection)
    if let key = plan.targetKey {
        let auth = try await client.authStatus(selection, expectedTarget: key)
        // Use status.value and auth.authentication to decide what to offer.
    }
}
```

For frequent `resolve` calls, [opt in to preflight reuse](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift#reuse-preflight-for-frequent-resolution) with `preflightPolicy: .reuseForResolve`. The default is `.always`. Each call still resolves the launcher.

Choose and persist launchers in the app. Use the same environment and search directories throughout. The [Swift example](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift) covers confirmed updates, host-owned login, errors and cancellation.

The client checks protocol v2 and decodes extensible wire values. Run `swift test` to test the transport and `node scripts/generate-swift.mjs` after changing the generated protocol schema.

## Native executable and JSON protocol

Desktop apps can copy the matching executable from `native/darwin-arm64/`, `native/darwin-x64/` or `native/win32-x64/` in the npm package into their resources at build time. Preserve the Unix executable bit. The npm root export provides `executablePath()` for direct process integration.

Run `agent-cli-maintenance --help` for commands or `--version` for the package and protocol versions. Each call writes one JSON result to stdout and progress events to stderr. Read stdout even on a nonzero exit for structured errors or unmet version requirements.

| Command | When to use it |
| --- | --- |
| [`doctor`](docs/protocol.md#doctor-reports) | Diagnose local launchers and compare versions with optional `--probe`. Omit the provider for both. |
| [`discover`](docs/protocol.md#choosing-among-installations) | List candidate launchers and sources. Add `--probe` for per-copy version checks. |
| `capabilities` | List operations supported by the adapter and build. |
| `check` | Read launch, verification, authentication and maintenance facts together. |
| `resolve` | Get launch paths, runtime requirements and typed problems without running the CLI. |
| `inspect` | Find the selected path, resolved path, update method and version. |
| `plan` / `update` | Preview the decision, then pass `--expect-target KEY` to bind an authorized update to the reviewed target. |
| `verify` | Rediscover the CLI using the original environment. Optionally supply `--minimum VERSION` and `--channel-version VERSION`. |
| `install-plan` / `install` | Preview a first install, then install on explicit request with the same requirements. |
| `login-plan` | Prepare an [optional host-owned sign-in](docs/protocol.md#host-owned-login) and verify the same installation with `auth-status`. |
| `auth-status` / `login` | Check authentication or explicitly start the provider's official sign-in flow. |

Pass `codex` or `claude-code` after the command. For interactive login, use a terminal so the provider can display its fallback URL. Embedded hosts receive only the authentication result. If login requires a pasted code or the browser fails to open, cancel, use the provider's terminal login command and recheck `auth-status`.

Verification checks selection identity before and after the version probe, including known npm payloads. Another application can still change files afterwards. Resolve the CLI again when launching. See the [JSON protocol](docs/protocol.md) and [process ownership and cleanup guide](docs/design.md).

## Examples and validation

- [Run the Swift, Rust, Node.js and desktop examples](docs/examples.md) to try progress, cancellation and recovery.
- [Release CI](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/release.yml) tests all three targets and checks published packages with independent consumers.
- [Daily compatibility checks](https://github.com/etoilee-ai/agent-cli-maintenance/actions/workflows/upstream-compatibility.yml) exercise real first installs and native upgrades in disposable environments without provider credentials.

[Contributing](CONTRIBUTING.md) · [Security policy](SECURITY.md) · [Changelog](CHANGELOG.md) · [Release and validation guide](docs/releasing.md)

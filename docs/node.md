# Node.js host integration

Install with `npm install @etoilee-ai/agent-cli-maintenance`. The package has no runtime dependencies or install scripts. On macOS, `executablePath()` follows the Node process architecture, including x64 Node running under Rosetta. When packaging a desktop app for a different architecture, copy the file for the target app from `native/darwin-arm64/` or `native/darwin-x64/`.

## Terminal reports

For a single provider, use `doctor codex --interactive` or `doctor claude-code --interactive` in the npm wrapper. Add `--probe` only for trusted launchers. Press **c** and Enter to put the full JSON (including local paths) on your system clipboard, **v** to print it or Enter to exit. In the checker, choose **Paste & analyze** or **Paste manually**. If copying fails, the terminal prints the JSON. With redirected input or output this mode emits JSON without accessing the clipboard. The native CLI and default JSON mode are unchanged.

Use `agent-cli-maintenance doctor [codex|claude-code] [--probe] --human` in the npm CLI for a local summary. Omit the provider for both. Use `--probe` only if you trust the launchers. For web checkers or automation, omit `--human` to keep protocol 2 JSON and the full native options. The npm CLI shows readable help on a terminal, with `--help --json` for machine-readable help. Redirected help defaults to JSON. Set `NO_COLOR` to disable color. Redirected output and dumb terminals also omit color.

For npm CLI `doctor` and `fix` sessions launched by npx, the wrapper removes the recognized temporary npm PATH prefix before discovery, probes and maintenance. It keeps any project bins already on the original PATH and explicit CLI overrides. If the prefix is unfamiliar, it keeps PATH intact. Shell functions, aliases, project launchers and editors can still change what runs. Compare the selected path with your shell before making changes. Native executables, the programmatic client and other commands continue to use their supplied environment.

## Interactive repair in the npm CLI

Follow **Check → Review → Verify**. Use **m** to see all actions, or enter a shortcut directly. When **Finish** appears, press **Enter** to exit. For a final PATH check, choose **m** then **p**. Doctor prints the command and returns to your shell. Run it there and compare the first result with the selected launcher. If the selected npm version already meets the goal, no update is needed. After updating, compare the first shell path and version in a fresh terminal. Press **p** if either differs to review the current selection.

In 0.6.3, a successful version check can still show a PATH warning. Use **p** to check what your shell runs. For a single eligible npm installation, a trusted version check and an optional online comparison can suggest **u** when npm has a newer stable version. Neither check requests an update. The link backup preview lists the selected launcher, dangling link, missing target and recovery instructions before prompting for **MOVE**.

Version 0.6.1 adds `agent-cli-maintenance fix codex` and `agent-cli-maintenance fix claude-code`. The published 0.6.0 wrapper supports `plan` but lacks `fix`. This terminal interface requires interactive stdin and stdout. It runs on top of the typed client. It uses the [optional probe key flags](protocol.md#version-checks-with-a-confirmation-step) in the matching native helper.

- Start with a file inventory. Check the selected path against `type -a codex` or `Get-Command codex -All` (substitute `claude` as needed). An editor, alias or npx process may use a different PATH.
- Choose **v** only if you trust every launcher. Confirm the check with `y` or `Y`. The wrapper requests a native probe key for each eligible path and pins the path separately for its version probe. It refreshes selection afterward and carries measurements forward only for unchanged identities. A detected change requires a fresh review. Publisher-rejected desktop launchers remain visible but unavailable. A failed version command leaves other measurements available. **l** independently queries the official package’s npm latest tag at registry.npmjs.org with no report or local paths. Only measured stable versions are compared. Desktop, native and package-manager channels may differ.
- Choose **u** to preview the selected updater. Review the path and arguments and close active sessions. Type **UPDATE** to execute the fresh plan using its target key. The result reports the version at the same launcher after verification. A changed target, missing key or manual plan stops execution. Check the result before retrying any failure or interruption.
- The web checker can append `--npm-target X.Y.Z` to either `fix` command after an explicit npm lookup. This stable version is a comparison goal only. It does not select the installation, pin the updater or authorize any change. Without that option, **l** supplies the npm goal in this session. If the measured version falls short, choose **u** to review another plan or press Enter to exit.
- **p** shows how to change and restore PATH. **c** reviews cleanup. Keep desktop entries and use the original manager for independent packages. On macOS, after **v** verifies the selected launcher, **MOVE** can back up an unused dangling symlink in a user-owned `~/bin` or `~/.local/bin` directory. The backup stays in a private directory next to the link. Restore it to its original name only if that name is still free. No automatic uninstall or profile rewrite is performed.
- If the CLI is missing, **i** refreshes inventory and asks before previewing the installation source and destination because a newly available CLI could be probed. Cancelling a preview or finding no eligible links returns to the menu. Press Enter at the menu to exit. Run `doctor` again in the same environment to compare results.

## Typed asynchronous client

The optional `/client` export runs the same native command, drains both output streams, validates the response shape, and exposes generated protocol types. It makes no installation or retry decision.

```js
import { run } from '@etoilee-ai/agent-cli-maintenance/client';

const result = await run('verify', 'codex', {
  // Supply minimum/channelVersion only when your application requires them.
  timeoutMs: 15_000,
  signal: new AbortController().signal,
});
if (result.kind === 'error') {
  console.error(result.error.error, result.error.category, result.error.stage);
} else {
  console.log(result.ok, result.value);
}
```

A nonzero verification result can contain complete verification facts: check both `kind` and `ok`. `TransportError` means the process failed to provide a complete trustworthy response, not that maintenance was rolled back. `onProgress` receives structured phase events. Keep callbacks short; a thrown callback requests cancellation and rejects after process completion.

`timeoutMs` and `AbortSignal` send a cooperative `cancel` message over stdin on macOS and Windows. The promise waits for the native process to complete cleanup; the timeout is not a hard promise deadline. A pre-aborted signal prevents launch. An `executable` override must support the bundled executable’s stdin cancellation protocol. Native cleanup failure remains a structured `shutdown` error with `reason: unconfirmed`. Killing the Node host or forcibly terminating the native executable bypasses this handshake.

When `capabilities` reports `download_stall_timeout`, pass `timeouts: { downloadStallMs: 60_000 }` to allow a progressing payload transfer to continue. Explicit install and total budgets still cap it. See [slow networks](protocol.md#slow-networks) for unobservable work and upstream limits.

Use `timeouts` to extend the [native phase budgets](protocol.md#native-timeouts). The separate wrapper timer `timeoutMs` can cancel earlier. For example, after the user confirms a first installation on a slow connection, the host can allow 30 minutes for the bootstrap and installer.

```js
const installed = await run('install', 'codex', {
  timeouts: { installMs: 1_800_000, totalMs: 1_860_000 },
  onProgress({ phase, step, bootstrap_bytes, transfer }) {
    console.log(step ?? phase);
    if (bootstrap_bytes != null) console.log('Verified bootstrap bytes', bootstrap_bytes);
    if (transfer?.state === 'active') {
      const { id, received_bytes, total_bytes } = transfer;
      console.log('Payload attempt', id, 'bytes', received_bytes, 'of', total_bytes ?? 'unknown');
    }
  },
});
```

For structured failures, consult `result.error.install_diagnostic` when `result.kind === 'error'`. A transfer's optional `exit_code` belongs to that attempt. See [first-install diagnostics](protocol.md#first-install-diagnostics) for retry and attribution rules.

Use [payload events](protocol.md#progress-and-cancellation) when available. Display a percentage only for the current attempt when it has a known length. Keep unobserved work indeterminate. Check the final result even after receiving `verifying`.

`RunOptions<K>` restricts options to the selected operation. `minimum` and `channelVersion` are accepted by `check`, `verify`, `update`, `install` and `install-plan`; `expectedTarget` accepts an update key for `update` or a login key for `auth-status`. Version values must be complete SemVer strings, such as `1.2.3` or `1.2.3-beta.1`. JavaScript callers receive a `TypeError` for unsupported options or malformed versions before any process starts. The library supplies no version floor.

For a [first-use choice](protocol.md#choosing-among-installations), `run('discover', agent, { env })` lists launchers without running them. Only opt into version probes for trusted locations. A host can choose the first working unpinned installation as follows.

```js
const inventory = await run('discover', agent, {
  env, probe: true, timeouts: { probeMs: 5000, totalMs: 30000 },
});
if (inventory.kind === 'response') {
  const choice = inventory.value.candidates.find(c => !c.requires_pin && c.probe.status === 'ok');
  if (choice?.search_dir && choice.launch.executable) {
    const selected = {
      searchDirs: [choice.search_dir],
      rememberedLauncher: choice.launch.executable,
    };
    const checked = await run('check', agent, { env, ...selected });
    // Save selected only after a successful check of that same executable.
  }
}
```

On restart, use the saved options directly. Reuse them for a fresh `plan` and explicitly requested `login`. For an approved update pass `searchDirs` and the plan's fresh `expectedTarget`, then run the guarded check again.

For a desktop status view use `run('capabilities', 'codex')` to check operation support, then `run('check', 'codex', { env, rememberedLauncher: savedExecutable })`. Read [the combined facts](protocol.md#a-read-only-desktop-check) even if the requested version is unmet.

Use `run('resolve', 'codex', { env, searchDirs: ['/opt/tools/bin'] })` for [launch facts](protocol.md#reproducing-a-launch). Supply the same search directories to every operation.

Pass `{ rememberedLauncher: savedExecutable }` to `run('plan', agent, options)` or `run('login', agent, options)` to check a previous discovery. Handle `result.error.launcher_change` on a selection failure as described in [the protocol](protocol.md#remembering-a-discovery). After confirmation pass only the fresh key as `expectedTarget` for the update, preserving requirements and the host environment.

Types are generated from the Rust serialization schema in `npm/protocol.schema.json`. Regenerate with `cargo run --quiet --locked --features schema --example protocol_schema > npm/protocol.schema.json`, then `node scripts/generate-protocol.mjs`; CI checks both artifacts. JSON responses accept additional fields for forward-compatible additions.

## Direct executable integration

The native executable is also available through `executablePath()`. Run blocking calls in a background worker when integrating into a UI.

This terminal example chooses interactive confirmation as its caller policy, preserves the environment, checks the target key, handles nonzero JSON responses, and supplies its own minimum version. The library requires neither an interactive prompt nor a default minimum:

```js
import { spawnSync } from 'node:child_process';
import { createInterface } from 'node:readline/promises';
import { stdin, stdout } from 'node:process';
import { executablePath } from '@etoilee-ai/agent-cli-maintenance';

const binary = executablePath(); // Throws on an unsupported OS/architecture pair.
const env = { ...process.env };
function call(operation, args = []) {
  const result = spawnSync(binary, [operation, 'codex', ...args], {
    env, encoding: 'utf8', maxBuffer: 1024 * 1024,
  });
  if (result.error) throw result.error;
  if (result.signal) throw new Error(`Maintenance terminated: ${result.signal}`);
  let body;
  try { body = JSON.parse(result.stdout); }
  catch { throw new Error(`No JSON response (exit ${result.status})`); }
  return { ok: result.status === 0, body };
}

const planned = call('plan');
if (!planned.ok) throw new Error(JSON.stringify(planned.body));
if (!planned.body.plan.automatic || !planned.body.target_key) {
  console.log('Manual maintenance required:', planned.body.plan);
} else {
  console.log('Proposed update:', planned.body.plan.commands);
  const terminal = createInterface({ input: stdin, output: stdout });
  let answer;
  try { answer = await terminal.question('Update this installation? [y/N] '); }
  finally { terminal.close(); }
  if (answer.trim().toLowerCase() === 'y') {
    const updated = call('update', [
      '--expect-target', planned.body.target_key,
      '--minimum', '0.173.0', // This example caller's requirement; omit for no floor.
    ]);
    if (!updated.ok) throw new Error(JSON.stringify(updated.body));
    console.log('Verified version:', updated.body.after.installation.version);
  }
}
```

A nonzero exit may contain a full verification result rather than an `error` object. Do not discard stdout or infer success from a JSON object merely being present. `execFileSync` throws on nonzero exit; its exception's `stdout` contains the structured result.

For first installation, inspect `install-plan` with the same `--minimum` / `--channel-version` arguments you will supply to `install`, apply the caller's authorization policy, then invoke `install`. After success, inspect `authentication`; `required` indicates that a separate `login` operation is needed if the caller wants an authenticated installation. User confirmation and login timing belong to the caller. For browser/code entry that requires interactive stdin, direct the user to the provider's terminal command. Never log raw provider authentication output.

An asynchronous host must keep draining stdout and stderr while awaiting exit. On Unix, send SIGINT or SIGTERM to the maintenance process and wait for its JSON response and exit. An additional hard timeout may terminate it forcibly, but cannot promise graceful cleanup or rollback. Windows Ctrl-C from an attached console is graceful; Node's Windows signal emulation forcibly terminates processes. See [process ownership](design.md).

## Host-owned login

Call `run('login-plan', agent, options)` with the saved selection. Only a successful response with `action === 'login'`, a command and a key can be offered for approval. Before and after your child process, call `run('auth-status', agent, { ...options, rememberedLauncher: plan.launch.executable, expectedTarget: plan.target_key })` with the same environment and search directories. See [execution and cleanup responsibilities](protocol.md#host-owned-login). An AbortSignal passed to the client applies only to that client's operation.

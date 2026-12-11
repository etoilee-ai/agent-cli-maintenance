# Node.js host integration

The package has no runtime dependencies or install scripts. After installing the published package or a CI candidate tarball, use its native executable. Avoid running this blocking example on an application's UI thread; a desktop host should use its existing background worker or the asynchronous child-process API.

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

`timeoutMs` and `AbortSignal` send a cooperative `cancel` message over stdin on macOS and Windows. The promise waits for the native process to complete cleanup; the timeout is not a hard promise deadline. A pre-aborted signal prevents launch. This channel requires the bundled 0.2.0 executable; an `executable` override must support it. Native cleanup failure remains a structured `shutdown` error with `reason: unconfirmed`. Killing the Node host or forcibly terminating the native executable bypasses this handshake.

Types are generated from the Rust serialization schema in `npm/protocol.schema.json`. Regenerate with `cargo run --quiet --locked --features schema --example protocol_schema > npm/protocol.schema.json`, then `node scripts/generate-protocol.mjs`; CI checks both artifacts. JSON responses accept additional fields for forward-compatible additions.

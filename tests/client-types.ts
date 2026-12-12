import { run, type Inspection, type ErrorResponse, type RunOptions } from '@etoilee-ai/agent-cli-maintenance/client';
import type { Operation } from '@etoilee-ai/agent-cli-maintenance/protocol';
async function consume() {
  const result = await run('inspect', 'codex');
  if (result.kind === 'response') {
    const inspection: Inspection = result.value;
    inspection.version.toUpperCase();
    // @ts-expect-error inspection is not a verification result
    result.value.meets_minimum;
  } else {
    const error: ErrorResponse = result.error;
    error.category.toUpperCase();
    if (error.probe?.kind === 'version_output_too_large') {
      const limit: number = error.probe.limit;
      void limit;
      // @ts-expect-error a capped probe is not an exited process
      error.probe.status;
    }
  }
  await run('install', 'codex', {
    timeouts: { installMs: 1_800_000, totalMs: 1_860_000 },
    onProgress(event) { event.bootstrap_bytes?.toFixed(); },
  });
  // @ts-expect-error native install timeouts apply only to install
  await run('inspect', 'codex', { timeouts: { installMs: 30 } });
  const verification = await run('verify', 'codex', { minimum: '1.0.0', signal: AbortSignal.abort() });
  if (verification.kind === 'response') {
    const meetsMinimum: boolean | null = verification.value.meets_minimum;
    void meetsMinimum;
  }
  // @ts-expect-error unsupported operation
  await run('upgrade-all', 'codex');
  // @ts-expect-error identity planning does not accept version requirements
  await run('plan', 'codex', { minimum: '1.0.0' });
  // @ts-expect-error only updates accept a target binding
  await run('inspect', 'codex', { expectedTarget: 'key' });
  // @ts-expect-error authentication does not accept channel versions
  await run('login', 'codex', { channelVersion: '1.0.0' });
  const versionOptions = { minimum: '1.0.0' };
  // @ts-expect-error variables cannot bypass the operation's option constraints
  await run('plan', 'codex', versionOptions);
  const options: RunOptions<'update'> = { minimum: '1.0.0', expectedTarget: 'key' };
  const operation: Operation = 'update';
  await run(operation, 'codex', options);
}
void consume;

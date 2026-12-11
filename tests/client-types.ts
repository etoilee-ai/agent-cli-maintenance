import { run, type Inspection, type ErrorResponse } from '@etoilee-ai/agent-cli-maintenance/client';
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
  }
  const verification = await run('verify', 'codex', { minimum: '1.0.0', signal: AbortSignal.abort() });
  if (verification.kind === 'response') {
    const meetsMinimum: boolean | null = verification.value.meets_minimum;
    void meetsMinimum;
  }
  // @ts-expect-error unsupported operation
  await run('upgrade-all', 'codex');
}
void consume;

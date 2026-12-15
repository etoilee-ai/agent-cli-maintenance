import { run, type Inspection, type ErrorResponse, type RunOptions } from '@etoilee-ai/agent-cli-maintenance/client';
import type { Operation } from '@etoilee-ai/agent-cli-maintenance/protocol';
async function consume() {
  const inventory = await run('discover', 'codex', { probe: true, timeouts: { probeMs: 5000 } });
  if (inventory.kind === 'response') {
    for (const candidate of inventory.value.candidates) {
      if (candidate.probe.status === 'ok') candidate.probe.version.toUpperCase();
      if (candidate.probe.status === 'failed') candidate.probe.error.kind.toUpperCase();
    }
  }
  const report = await run('doctor', 'codex', { probe: true });
  if (report.kind === 'response') report.value.findings.map(f => f.code);
  // @ts-expect-error only doctor and discover take probe
  await run('check', 'codex', { probe: true });
  // @ts-expect-error a filesystem-only inventory does not run probes
  await run('discover', 'codex', { timeouts: { probeMs: 10 } });
  const reviewed = await run('resolve','codex',{bindProbe:true});
  if (reviewed.kind === 'response' && reviewed.value.probe_key) {
    await run('inspect','codex',{expectedProbe:reviewed.value.probe_key});
  }
  // @ts-expect-error probe consent cannot authorize an update
  await run('update','codex',{expectedProbe:'key'});
  const plan = await run('login-plan', 'codex', { rememberedLauncher: '/bin/codex', timeouts: { authenticationMs: 10000 } });
  if (plan.kind === 'response' && plan.value.command && plan.value.target_key) {
    const args: string[] = plan.value.command.args;
    void args;
    await run('auth-status', 'codex', { expectedTarget: plan.value.target_key, rememberedLauncher: '/bin/codex' });
  }
  // @ts-expect-error plans never execute login
  await run('login-plan', 'codex', { timeouts: { loginMs: 100 } });
  // @ts-expect-error external login keys are checked by status
  await run('login', 'codex', { expectedTarget: 'key' });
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
  const installed = await run('install', 'codex', {
    timeouts: { installMs: 1_800_000, downloadStallMs: 60_000, totalMs: 1_860_000 },
    onProgress(event) { event.step?.toUpperCase(); event.transfer?.exit_code?.toFixed(); event.bootstrap_bytes?.toFixed(); event.transfer?.received_bytes.toFixed(); event.transfer?.total_bytes?.toFixed(); },
  });
  if (installed.kind === 'error') installed.error.install_diagnostic?.exit_code?.toFixed();
  // @ts-expect-error payload stall timeouts apply only to install
  await run('update', 'codex', { timeouts: { downloadStallMs: 30 } });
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
  // @ts-expect-error inspection does not accept a target binding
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

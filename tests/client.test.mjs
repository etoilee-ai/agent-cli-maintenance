import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync, chmodSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { run, TransportError } from '@etoilee-ai/agent-cli-maintenance/client';
import { executablePath } from '@etoilee-ai/agent-cli-maintenance';
const supported = (process.platform === 'darwin' && ['arm64', 'x64'].includes(process.arch)) || (process.platform === 'win32' && process.arch === 'x64');
const bundled = supported ? executablePath() : '';
const binary = process.env.MAINTENANCE_TEST_BINARY ?? (existsSync(bundled) ? bundled : resolve('target/debug/agent-cli-maintenance' + (process.platform === 'win32' ? '.exe' : '')));
const skip = !existsSync(binary);
function fixture(t, script) {
  const home = mkdtempSync(join(tmpdir(), 'maintenance-client-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const env = { ...process.env, HOME: home, USERPROFILE: home, LOCALAPPDATA: join(home, 'state'), XDG_STATE_HOME: join(home, 'state') };
  const cli = join(home, process.platform === 'win32' ? 'codex.cmd' : 'codex');
  writeFileSync(cli, process.platform === 'win32' ? (script ? `@echo off\r\n"${process.execPath}" -e "setTimeout(() => {}, 30000)"\r\n` : '@echo off\r\necho codex-cli 0.1.0\r\n') : (script ?? '#!/bin/sh\necho codex-cli 0.1.0\n'));
  if (process.platform !== 'win32') chmodSync(cli, 0o755);
  env.AGENT_CLI_CODEX_PATH = cli;
  return { env, executable: binary };
}
test('client preserves successful facts and failed verification facts', { skip }, async t => {
  const options = fixture(t);
  const inspected = await run('inspect', 'codex', options);
  assert.equal(inspected.kind, 'response'); assert.equal(inspected.ok, true); assert.equal(inspected.value.version, '0.1.0');
  const result = await run('verify', 'codex', { ...options, minimum: '99.0.0' });
  assert.equal(result.kind, 'response'); assert.equal(result.ok, false); assert.equal(result.value.meets_minimum, false);
});
test('native errors remain structured', { skip }, async t => {
  const options = fixture(t);
  const result = await run('inspect', 'unknown-provider', options);
  assert.equal(result.kind, 'error'); assert.equal(result.error.category, 'invalid_input');
});
test('probe causes retain their kind across inspect and verify', { skip }, async t => {
  const options = fixture(t);
  writeFileSync(options.env.AGENT_CLI_CODEX_PATH, process.platform === 'win32'
    ? '@echo off\r\necho invalid\r\n' : '#!/bin/sh\necho invalid\n');
  for (const operation of ['inspect', 'verify']) {
    const result = await run(operation, 'codex', options);
    assert.equal(result.kind, 'error');
    assert.equal(result.error.stage, operation);
    assert.equal(result.error.probe.kind, 'version_invalid');
    assert.equal(result.error.probe.agent, 'Codex');
  }
});

test('unknown probe discriminants are rejected at the transport boundary', { skip: process.platform === 'win32' }, async t => {
  const home = mkdtempSync(join(tmpdir(), 'maintenance-probe-transport-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const executable = join(home, 'transport');
  writeFileSync(executable, '#!/bin/sh\necho \'{"error":"failed","detail":"fixture","category":"probe","stage":"inspect","probe":{"kind":"unknown_probe_kind","agent":"fixture"}}\'\nexit 1\n');
  chmodSync(executable, 0o755);
  await assert.rejects(run('inspect', 'codex', { executable }), TransportError);
});
test('client handles pre-cancellation, argument validation and spawn errors', async () => {
  await assert.rejects(run('inspect', 'codex', { signal: AbortSignal.abort() }), TransportError);
  await assert.rejects(run('invalid', 'codex'), TypeError);
  await assert.rejects(run('inspect', 'codex', { timeoutMs: NaN }), TypeError);
  await assert.rejects(run('inspect', 'codex', { executable: join(tmpdir(), 'nonexistent-maintenance-command') }), TransportError);
});
test('client cancellation waits for native shutdown response', { skip }, async t => {
  const options = fixture(t, '#!/bin/sh\nsleep 30 &\nwait\n');
  const result = await run('inspect', 'codex', { ...options, timeoutMs: 100 });
  assert.equal(result.kind, 'error'); assert.equal(result.error.error, 'shutdown'); assert.equal(result.error.reason, 'stopping');
});
test('client rejects unsupported options and malformed versions before spawning', async () => {
  // A missing executable would produce TransportError if validation started a process.
  const executable = join(tmpdir(), 'nonexistent-maintenance-command');
  for (const [operation, options] of [
    ['inspect', { bindProbe: true }], ['update', { expectedProbe: 'key' }], ['inspect', { expectedProbe: '' }],
    ['plan', { minimum: '1.0.0' }], ['inspect', { expectedTarget: 'key' }],
    ['auth-status', { channelVersion: '1.0.0' }], ['install', { expectedTarget: 'key' }],
  ]) await assert.rejects(run(operation, 'codex', { ...options, executable }), TypeError);
  for (const key of ['minimum', 'channelVersion']) {
    for (const value of ['1.0', '1.02.3', '1.2.3-01', '18446744073709551616.0.0', '1.0.0\n']) {
      await assert.rejects(run('verify', 'codex', { [key]: value, executable }), TypeError);
    }
    // Valid pre-release/build metadata passes argument validation and reaches spawn.
    await assert.rejects(run('verify', 'codex', { [key]: '1.2.3-beta.1+build.01', executable }), TransportError);
  }
  await assert.rejects(run('inspect', 'codex', null), TypeError);
});
test('client drains diagnostics and rejects invalid transport payloads', { skip: process.platform === 'win32' }, async t => {
  const home = mkdtempSync(join(tmpdir(), 'maintenance-transport-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const executable = join(home, 'transport');
  writeFileSync(executable, '#!/bin/sh\nprintf \'{"phase":"inspect"}\\n\' >&2\nprintf \'invalid json\\n\'\n'); chmodSync(executable, 0o755);
  const events = [];
  await assert.rejects(run('inspect', 'codex', { executable, onProgress: event => events.push(event.phase) }), TransportError);
  assert.deepEqual(events, ['inspect']);
});

test('remembered paths constrain discovery and cannot authorize mutations', { skip }, async t => {
  const options = fixture(t);
  const rememberedLauncher = join(options.env.HOME, 'missing');
  for (const op of ['plan', 'login']) {
    const result = await run(op, 'codex', { ...options, rememberedLauncher });
    assert.equal(result.kind, 'error');
    assert.equal(result.error.error, 'target_changed');
    assert.equal(result.error.launcher_change.reason, 'missing');
    assert.equal(result.error.launcher_change.selected, options.env.AGENT_CLI_CODEX_PATH);
  }
  for (const op of ['install', 'update']) {
    await assert.rejects(run(op, 'codex', { ...options, rememberedLauncher }), TypeError);
  }
  await assert.rejects(run('plan', 'codex', { ...options, rememberedLauncher: 'relative' }), TypeError);
});

test('resolve honors ordered search directories and reports broken pins', { skip }, async t => {
  const options = fixture(t);
  const { env } = options;
  const launcher = env.AGENT_CLI_CODEX_PATH;
  delete env.AGENT_CLI_CODEX_PATH;
  const searchDirs = [join(env.HOME, 'empty'), env.HOME];
  const result = await run('resolve', 'codex', { ...options, searchDirs });
  assert.equal(result.value.executable, launcher);
  assert.equal(result.value.problem, null);
  env.AGENT_CLI_CODEX_PATH = join(env.HOME, 'gone');
  const broken = await run('resolve', 'codex', { ...options, searchDirs });
  assert.equal(broken.value.problem, 'invalid_override');
  await assert.rejects(run('resolve', 'codex', { ...options, searchDirs: ['relative'] }), TypeError);
});

test('check and capabilities validate independently of the selected version', { skip }, async t => {
  const options = fixture(t);
  const caps = await run('capabilities', 'codex', options);
  assert.ok(caps.value.operations.includes('check'));
  assert.equal(caps.value.protocol_version, 2);
  const checked = await run('check', 'codex', { ...options, minimum: '9.0.0', rememberedLauncher: options.env.AGENT_CLI_CODEX_PATH });
  assert.equal(checked.ok, true);
  assert.equal(checked.value.action, 'update');
  assert.equal(checked.value.verification.meets_minimum, false);
  assert.equal(checked.value.manual_reason, 'custom_path');
  const mismatch = await run('check', 'codex', { ...options, rememberedLauncher: join(options.env.HOME, 'other') });
  assert.equal(mismatch.error.error, 'target_changed');
});

test('native budgets time out the probe without wrapper cancellation', { skip }, async t => {
  const options = fixture(t, '#!/bin/sh\nexec /bin/sleep 30\n');
  const result = await run('inspect', 'codex', { ...options, timeouts: { probeMs: 50, cleanupMs: 5000 } });
  assert.equal(result.kind, 'error');
  assert.equal(result.error.probe.kind, 'version_timeout');
});

test('invalid native budgets fail before spawning', async () => {
  for (const timeouts of [null, [], { badMs: 10 }, { probeMs: 0 }, { totalMs: 1.5 }, { cleanupMs: 2 ** 32 }, { loginMs: 5 }]) {
    await assert.rejects(run('install', 'codex', { executable: 'never-launch', timeouts }), TypeError);
  }
  await assert.rejects(run('plan', 'codex', { timeouts: { totalMs: 500 } }), TypeError);
});

test('long installs pass budgets and separate verified bootstrap and measured transfer bytes', { skip: process.platform === 'win32' }, async t => {
  const options = fixture(t);
  const executable = join(options.env.HOME, 'transport');
  writeFileSync(executable, `#!/bin/sh
[ "$*" = "install codex --cancel-stdin --install-timeout-ms 1800000 --download-stall-timeout-ms 60000 --total-timeout-ms 1860000" ] || exit 2
echo '{"phase":"downloading"}' >&2
echo '{"phase":"downloading","step":"verify_bootstrap"}' >&2
echo '{"phase":"installing","bootstrap_bytes":123}' >&2
echo '{"phase":"installing","transfer":{"id":1,"state":"active","received_bytes":9,"total_bytes":7}}' >&2
echo '{"phase":"installing","step":"download_payload","transfer":{"id":1,"state":"active","received_bytes":4,"total_bytes":7}}' >&2
echo '{"phase":"installing","transfer":{"id":1,"state":"failed","exit_code":28,"received_bytes":4}}' >&2
echo '{"phase":"installing","transfer":{"id":2,"state":"completed","received_bytes":13}}' >&2
echo '{"phase":"verifying","step":"future_step"}' >&2
echo '{"phase":"verifying","step":"check_authentication"}' >&2
echo '{"error":"shutdown","category":"cancellation","stage":"cleanup","reason":"unconfirmed","detail":"fixture"}'
exit 1
`);
  chmodSync(executable, 0o755);
  const events = [];
  const result = await run('install', 'codex', {
    executable, timeouts: { installMs: 1_800_000, downloadStallMs: 60_000, totalMs: 1_860_000 }, onProgress: event => events.push(event),
  });
  assert.deepEqual(events, [{ phase: 'downloading' }, { phase: 'downloading', step: 'verify_bootstrap' },
    { phase: 'installing', bootstrap_bytes: 123 },
    { phase: 'installing', step: 'download_payload', transfer: { id: 1, state: 'active', received_bytes: 4, total_bytes: 7 } },
    { phase: 'installing', transfer: { id: 1, state: 'failed', exit_code: 28, received_bytes: 4 } },
    { phase: 'installing', transfer: { id: 2, state: 'completed', received_bytes: 13 } },
    { phase: 'verifying' }, { phase: 'verifying', step: 'check_authentication' }]);
  assert.equal(result.error.reason, 'unconfirmed');
  assert.equal(result.error.install_diagnostic, undefined);
  const diagnostic = { step: 'download_payload', tool: 'curl', exit_code: 60, transfer_id: 2, installer_exit_code: 1 };
  const response = { error: 'installer_failed', category: 'execution', detail: 'fixture', stage: 'install', install_diagnostic: diagnostic };
  writeFileSync(executable, `#!/bin/sh\necho '${JSON.stringify(response)}'\nexit 1\n`);
  const failed = await run('install', 'codex', { executable });
  assert.deepEqual(failed.error.install_diagnostic, diagnostic);
});

test('discover keeps pins exclusive and probes versions only on request', { skip }, async t => {
  const options = fixture(t);
  const inventory = await run('discover', 'codex', options);
  assert.equal(inventory.kind, 'response');
  assert.equal(inventory.value.candidates.length, 1);
  const [pinned] = inventory.value.candidates;
  assert.equal(pinned.launch.executable, options.env.AGENT_CLI_CODEX_PATH);
  assert.deepEqual(pinned.sources, ['override']);
  assert.equal(pinned.requires_pin, true);
  assert.equal(pinned.probe.status, 'not_requested');
  const checked = await run('discover', 'codex', { ...options, probe: true, timeouts: { totalMs: 15000 } });
  assert.deepEqual(checked.value.candidates[0].probe, { status: 'ok', version: '0.1.0' });
  options.env.AGENT_CLI_CODEX_PATH = join(options.env.HOME, 'missing');
  const missing = await run('discover', 'codex', { ...options, probe: true });
  assert.equal(missing.value.candidates[0].launch.problem, 'invalid_override');
  assert.equal(missing.value.candidates[0].probe.status, 'unavailable');
});

test('discover distinguishes per-copy timeout from total timeout', { skip }, async t => {
  const options = { ...fixture(t, '#!/bin/sh\nexec /bin/sleep 30\n'), probe: true };
  const result = await run('discover', 'codex', { ...options, timeouts: { probeMs: 100 } });
  assert.equal(result.value.candidates[0].probe.error.kind, 'version_timeout');
  const timeout = await run('discover', 'codex', { ...options, timeouts: { totalMs: 100 } });
  assert.equal(timeout.error.error, 'timed_out');
  const cancelled = await run('discover', 'codex', { ...options, timeoutMs: 100 });
  assert.equal(cancelled.error.error, 'shutdown');
});

test('version probing requires explicit discover options', async () => {
  for (const options of [{probe: 'true'}, {timeouts: {probeMs: 10}}, {rememberedLauncher: process.execPath}]) {
    await assert.rejects(run('discover', 'codex', options), TypeError);
  }
  await assert.rejects(run('check', 'codex', {probe: true}), TypeError);
});

test('login-plan exposes only the official command and auth-status checks its key', { skip }, async t => {
  const options = fixture(t);
  const rememberedLauncher = options.env.AGENT_CLI_CODEX_PATH;
  writeFileSync(rememberedLauncher, process.platform === 'win32'
    ? '@echo off\r\necho Not logged in\r\nexit /b 1\r\n'
    : '#!/bin/sh\necho "Not logged in"\nexit 1\n');
  options.env.PRIVATE_TEST = 'private-marker';
  const plan = await run('login-plan', 'codex', { ...options, rememberedLauncher, timeouts: { authenticationMs: 10000 } });
  assert.equal(plan.kind, 'response');
  assert.equal(plan.value.action, 'login');
  assert.equal(plan.value.command.program, rememberedLauncher);
  assert.deepEqual(plan.value.command.args, ['login']);
  assert.ok(plan.value.target_key);
  assert.ok(!JSON.stringify(plan.value).includes('private-marker'));
  const status = await run('auth-status', 'codex', { ...options, rememberedLauncher, expectedTarget: plan.value.target_key });
  assert.equal(status.value.authentication, 'required');
  const changed = await run('auth-status', 'codex', { ...options, expectedTarget: 'stale' });
  assert.equal(changed.error.error, 'target_changed');
  await assert.rejects(run('login-plan', 'codex', { ...options, timeouts: { loginMs: 1 } }), TypeError);
});

test('desktop failures retain the native stage and signed OSStatus', { skip: process.platform === 'win32' }, async t => {
  const { env } = fixture(t);
  const diagnostic = { target: 'native', stage: 'signature_validation', os_status: -67061 };
  const error = { error: 'failed', detail: 'fixture', category: 'execution', stage: 'verify', desktop_diagnostic: diagnostic };
  const tool = join(env.HOME, 'tool');
  writeFileSync(tool, `#!/bin/sh\necho '${JSON.stringify(error)}'\nexit 1\n`, { mode: 0o755 });
  const result = await run('inspect', 'claude-code', { env, executable: tool });
  assert.equal(result.kind, 'error');
  assert.deepEqual(result.error.desktop_diagnostic, diagnostic);
});

test('doctor only probes on request, reports a pinned selection and minimizes paths', { skip }, async t => {
  const options = fixture(t);
  const caps = await run('capabilities', 'codex', options);
  assert.equal(caps.value.doctor, true);
  // Older protocol 2 clients have a closed operations enum.
  assert.ok(!caps.value.operations.includes('doctor'));
  assert.ok(caps.value.operations.includes('discover'));
  const { value } = await run('doctor', 'codex', options);
  assert.equal(value.probed, false);
  assert.equal(value.launchers[0].version, null);
  assert.equal(value.launchers[0].selected, true);
  assert.match(value.launchers[0].path, /^~[/\\]codex/);
  assert.ok(value.findings.some(f => f.code === 'requires_pin' && f.launcher === 0));
  assert.ok(!JSON.stringify(value).includes(options.env.HOME));
  await assert.rejects(run('doctor', 'codex', { timeouts: { probeMs: 100 } }), TypeError);
  const probed = await run('doctor', 'codex', { ...options, probe: true });
  assert.equal(probed.value.launchers[0].version, '0.1.0');
  assert.equal(probed.value.probed, true);
  options.env.AGENT_CLI_CODEX_PATH = join(options.env.HOME, 'missing');
  const missing = await run('doctor', 'codex', options);
  assert.equal(missing.value.selection_problem, 'invalid_override');
  assert.equal(missing.value.automatic_update, false);
  assert.ok(missing.value.launchers.every(row => !row.selected));
});

test('native probe keys reject a changed target at the same path before running it', { skip }, async t => {
  const opts = fixture(t);
  const planned = await run('resolve', 'codex', { ...opts, bindProbe: true });
  assert.equal(planned.kind, 'response');
  const expectedProbe = planned.value.probe_key;
  assert.match(expectedProbe, /^probe-v1-/);
  const ok = await run('inspect', 'codex', { ...opts, expectedProbe });
  assert.equal(ok.value.version, '0.1.0');
  writeFileSync(
    opts.env.AGENT_CLI_CODEX_PATH,
    process.platform === 'win32'
      ? '@echo off\r\necho unexpected > "%USERPROFILE%\\unexpected"\r\necho codex-cli 1.2.3\r\n'
      : '#!/bin/sh\necho unexpected > "$HOME/unexpected"\necho codex-cli 1.2.3\n',
  );
  const result = await run('inspect', 'codex', { ...opts, expectedProbe });
  assert.equal(result.kind, 'error');
  assert.equal(result.error.error, 'target_changed');
  assert.ok(!existsSync(join(opts.env.HOME, 'unexpected')));
});

test(
  'a Windows npm shim cannot use a reviewed key after its package entry changes',
  { skip: skip || process.platform !== 'win32' },
  async t => {
    const opts = fixture(t);
    const dir = join(opts.env.HOME, 'node_modules', '@openai', 'codex', 'bin');
    mkdirSync(dir, { recursive: true });
    const entry = join(dir, 'codex.js');
    writeFileSync(entry, 'console.log("codex-cli 1.0.0")\n');
    writeFileSync(
      opts.env.AGENT_CLI_CODEX_PATH,
      '@echo off\r\necho unexpected > "%USERPROFILE%\\unexpected"\r\nnode "%~dp0node_modules\\@openai\\codex\\bin\\codex.js" %*\r\n',
    );
    const planned = await run('resolve', 'codex', { ...opts, bindProbe: true });
    assert.equal(planned.kind, 'response');
    writeFileSync(entry, 'console.log("codex-cli 2.0.0 (changed)")\n');
    const result = await run('inspect', 'codex', { ...opts, expectedProbe: planned.value.probe_key });
    assert.equal(result.kind, 'error');
    assert.equal(result.error.error, 'target_changed');
    assert.ok(!existsSync(join(opts.env.HOME, 'unexpected')));
  },
);

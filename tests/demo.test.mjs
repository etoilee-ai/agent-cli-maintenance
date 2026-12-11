// Exercise the actual example entry points with the real library/native transport.
// Only the provider is a fake; these tests never download, install or authenticate upstream.
import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { after, test } from 'node:test';

const exec = promisify(execFile);
const suffix = process.platform === 'win32' ? '.exe' : '';
const build = resolve(process.env.CARGO_TARGET_DIR ?? 'target', 'debug');
const native = join(build, `agent-cli-maintenance${suffix}`);
const rustDemo = join(build, 'examples', `maintenance${suffix}`);
const scratch = mkdtempSync(join(tmpdir(), 'maintenance-demo-fixture-'));
after(() => rmSync(scratch, { recursive: true, force: true }));
const fixture = join(scratch, `provider${suffix}`);
execFileSync(process.env.RUSTC ?? 'rustc', ['--edition=2024', '--crate-name', 'demo_fixture', 'tests/fixtures/cli.rs', '-o', fixture]);
assert.ok(existsSync(native), 'Build the native binary before running demo tests');
assert.ok(existsSync(rustDemo), 'Build --example maintenance before running demo tests');

function alive(pid) {
  try { process.kill(pid, 0); return true; } catch (error) {
    if (error.code === 'ESRCH') return false;
    throw error;
  }
}
function setup(t) {
  const home = mkdtempSync(join(tmpdir(), 'maintenance-demo-'));
  const bin = join(home, '.local', 'bin');
  const versions = join(home, '.local', 'share', 'claude', 'versions');
  mkdirSync(bin, { recursive: true });
  mkdirSync(versions, { recursive: true });
  const cli = join(bin, `claude${suffix}`);
  if (process.platform === 'win32') copyFileSync(fixture, cli);
  else { copyFileSync(fixture, join(versions, 'fixture')); symlinkSync(join(versions, 'fixture'), cli); }
  // Inherit only OS essentials. A developer's provider overrides/config never enter the test.
  const env = { HOME: home, USERPROFILE: home, PATH: bin, LOCALAPPDATA: join(home, 'state'), XDG_STATE_HOME: join(home, 'state') };
  for (const key of ['SystemRoot', 'SYSTEMROOT', 'WINDIR', 'TEMP', 'TMP']) {
    if (process.env[key]) env[key] = process.env[key];
  }
  t.after(() => {
    // On assertion failure, do not leave fixture helpers alive.
    for (const file of ['helper-pid', 'updater-pid']) {
      if (existsSync(join(home, file))) {
        const pid = Number(readFileSync(join(home, file), 'utf8'));
        try { process.kill(pid, 'SIGKILL'); } catch (error) { if (error.code !== 'ESRCH') throw error; }
      }
    }
    rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  });
  return { home, cli, env };
}

const callers = [
  { name: 'Rust', program: rustDemo, prefix: [] },
  { name: 'Node', program: process.execPath, prefix: [resolve('npm/examples/maintenance.mjs'), '--executable', native] },
];
function start(caller, host, args) {
  return exec(caller.program, [...caller.prefix, ...args], { env: host.env, timeout: 20000, killSignal: 'SIGKILL' });
}
async function answer(promise) {
  try {
    const result = await promise;
    return { ...result, code: 0, value: JSON.parse(result.stdout) };
  } catch (error) {
    assert.equal(typeof error.code, 'number', `Demo did not exit normally: ${error}`);
    return { code: error.code, stdout: error.stdout, stderr: error.stderr, value: error.stdout ? JSON.parse(error.stdout) : null };
  }
}
const args = (action, ...extra) => ['--agent', 'claude-code', '--action', action, ...extra];
async function assertTreeExited(home) {
  for (const file of ['helper-pid', 'updater-pid']) {
    const pid = Number(readFileSync(join(home, file), 'utf8'));
    for (let attempt = 0; attempt < 100 && alive(pid); attempt++) await new Promise(resolve => setTimeout(resolve, 20));
    assert.equal(alive(pid), false, `${file} must have exited before the caller reports completion`);
  }
}
async function waitForTree(home) {
  for (let attempt = 0; attempt < 1000 && !existsSync(join(home, 'tree-ready')); attempt++) await new Promise(resolve => setTimeout(resolve, 10));
  assert.ok(existsSync(join(home, 'tree-ready')), 'Provider must start before shutdown');
}

for (const caller of callers) {
  test(`${caller.name} demo defaults to inspection without changing installation or authentication`, async t => {
    const host = setup(t);
    const result = await answer(start(caller, host, ['--agent', 'claude-code']));
    assert.equal(result.code, 0, result.stdout + result.stderr);
    assert.equal(result.value.value.version, '2.1.89');
    for (const marker of ['updated', 'authorized', 'logins']) assert.equal(existsSync(join(host.home, marker)), false);
    const verified = await answer(start(caller, host, args('verify', '--minimum', '2.1.90')));
    assert.equal(verified.code, 1);
    assert.equal(verified.value.kind, 'response');
    assert.equal(verified.value.value.meets_minimum, false);
    const unconstrained = await answer(start(caller, host, args('verify')));
    assert.equal(unconstrained.code, 0);
    assert.equal(unconstrained.value.value.minimum, null);
  });
  test(`${caller.name} demo plans then updates the selected target and reports progress`, async t => {
    const host = setup(t);
    const result = await answer(start(caller, host, args('update', '--minimum', '2.1.90')));
    assert.equal(result.code, 0, result.stdout + result.stderr);
    assert.equal(result.value.value.after.installation.version, '2.1.90');
    assert.equal(result.value.value.after.meets_minimum, true);
    assert.match(result.stderr, /target_key/);
    assert.match(result.stderr, /progress:/);
    assert.ok(existsSync(join(host.home, 'updated')));
  });
  test(`${caller.name} demo leaves manual updates to the caller`, async t => {
    const host = setup(t);
    host.env.AGENT_CLI_CLAUDE_PATH = host.cli;
    const result = await answer(start(caller, host, args('update')));
    assert.equal(result.code, 1);
    assert.ok(['manual', 'error'].includes(result.value.kind));
    assert.equal(existsSync(join(host.home, 'updated')), false);
  });
  test(`${caller.name} demo install on an existing CLI verifies and leaves login explicit`, async t => {
    const host = setup(t);
    const result = await answer(start(caller, host, args('install')));
    assert.equal(result.code, 0, result.stderr);
    assert.equal(result.value.value.authentication, 'required');
    assert.equal(existsSync(join(host.home, 'logins')), false);
    const loggedIn = await answer(start(caller, host, args('login')));
    assert.equal(loggedIn.code, 0, loggedIn.stderr);
    assert.equal(loggedIn.value.value.authentication, 'authenticated');
    const status = await answer(start(caller, host, args('auth-status')));
    assert.equal(status.value.value.authentication, 'authenticated');
  });
  test(`${caller.name} demo reports failure without retry and allows a caller-requested recovery`, async t => {
    const host = setup(t);
    host.env.MAINTENANCE_FIXTURE_MODE = 'login-fails';
    const result = await answer(start(caller, host, args('login')));
    assert.equal(result.code, 1);
    assert.equal(result.value.error.error, 'manual_login');
    assert.equal(readFileSync(join(host.home, 'logins'), 'utf8').trim().split(/\r?\n/).length, 1);
    assert.doesNotMatch(result.stdout + result.stderr, /private-marker/);
    delete host.env.MAINTENANCE_FIXTURE_MODE;
    const recovered = await answer(start(caller, host, args('login')));
    assert.equal(recovered.code, 0, recovered.stderr);
  });
  test(`${caller.name} demo cancellation waits for the provider tree and releases the update lock`, async t => {
    const host = setup(t);
    host.env.MAINTENANCE_FIXTURE_MODE = 'hold';
    const pending = start(caller, host, args('update', '--cancel-stdin'));
    t.after(() => { if (pending.child.exitCode === null) pending.child.kill('SIGKILL'); });
    const resultPromise = answer(pending);
    await waitForTree(host.home);
    pending.child.stdin.end('cancel\n');
    const result = await resultPromise;
    assert.equal(result.code, 1, result.stderr);
    assert.equal(result.value.error.reason, 'stopping');
    await assertTreeExited(host.home);
    delete host.env.MAINTENANCE_FIXTURE_MODE;
    const recovered = await answer(start(caller, host, args('update')));
    assert.equal(recovered.code, 0, recovered.stderr);
  });
  test(`${caller.name} demo timer cancels an operation without requiring provider startup`, async t => {
    const host = setup(t);
    host.env.MAINTENANCE_FIXTURE_MODE = 'hold-probe';
    const result = await answer(start(caller, host, args('inspect', '--cancel-after-ms', '200')));
    assert.equal(result.code, 1, result.stdout + result.stderr);
    assert.equal(result.value.error.reason, 'stopping');
  });
  test(`${caller.name} demo does not interpret stdin EOF as cancellation`, async t => {
    const host = setup(t);
    const pending = start(caller, host, args('inspect', '--cancel-stdin'));
    pending.child.stdin.end();
    const result = await answer(pending);
    assert.equal(result.code, 0, result.stdout + result.stderr);
  });
  test(`${caller.name} demo SIGTERM waits for cleanup`, { skip: process.platform === 'win32' }, async t => {
    const host = setup(t);
    host.env.MAINTENANCE_FIXTURE_MODE = 'hold';
    const pending = start(caller, host, args('update'));
    t.after(() => { if (pending.child.exitCode === null) pending.child.kill('SIGKILL'); });
    const resultPromise = answer(pending);
    await waitForTree(host.home);
    pending.child.kill('SIGTERM');
    const result = await resultPromise;
    assert.equal(result.code, 1, result.stderr);
    assert.equal(result.value.error.reason, 'stopping');
    await assertTreeExited(host.home);
  });
  test(`${caller.name} demo rejects invalid input before starting an operation`, async t => {
    const host = setup(t);
    for (const extra of [['--action', 'updat'], ['--cancel-after-ms', '-1'], ['--unknown', 'value'], ['--minimum', '1.0.0']]) {
      const result = await answer(start(caller, host, extra));
      assert.equal(result.code, 2, result.stderr);
      assert.equal(existsSync(join(host.home, 'updated')), false);
    }
    for (const flag of ['--minimum', '--channel-version']) {
      for (const value of ['2.1', '1.02.3', '1.2.3-01', '18446744073709551616.0.0']) {
        const result = await answer(start(caller, host, args('update', flag, value)));
        assert.equal(result.code, 2, result.stdout + result.stderr);
        assert.doesNotMatch(result.stderr, /target_key|progress:/);
      }
      const valid = await answer(start(caller, host, args('verify', flag, '2.1.89-beta.1+build.01')));
      assert.equal(valid.code, 0, valid.stdout + valid.stderr);
    }
  });
  test(`${caller.name} demo inspects Codex by default and does not install a missing CLI`, async t => {
    const host = setup(t);
    host.env.AGENT_CLI_CODEX_PATH = host.cli;
    host.env.MAINTENANCE_FIXTURE_AGENT = 'codex';
    const result = await answer(start(caller, host, []));
    assert.equal(result.code, 0, result.stdout + result.stderr);
    assert.equal(result.value.value.version, '0.174.0');
    host.env.AGENT_CLI_CODEX_PATH = join(host.home, 'missing');
    const missing = await answer(start(caller, host, []));
    assert.equal(missing.code, 1);
    assert.equal(missing.value.kind, 'error');
    for (const marker of ['updated', 'authorized', '.codex']) assert.equal(existsSync(join(host.home, marker)), false);
  });
}

test('Node demo reports transport failure separately from native errors', async t => {
  const host = setup(t);
  const result = await answer(start(callers[1], host, args('inspect', '--executable', join(host.home, 'absent'))));
  assert.equal(result.code, 1);
  assert.equal(result.value, null);
  assert.equal(JSON.parse(result.stderr).kind, 'transport_error');
});

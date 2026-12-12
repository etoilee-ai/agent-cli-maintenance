import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { accessSync, chmodSync, constants, copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { bytes } from './http.mjs';
import { isolatedEnv, ownedPath, run } from './process.mjs';

export const baselines = Object.freeze({ codex: '0.173.0', 'claude-code': '2.1.330' });

export function checkedBootstrap(recipe, content) {
  assert.match(recipe.sha256, /^[a-f0-9]{64}$/);
  assert.ok(content.length <= 262144, 'Oversized upstream bootstrap');
  assert.equal(createHash('sha256').update(content).digest('hex'), recipe.sha256,
    'Upstream bootstrap changed: review its source before updating the pin');
  return content;
}

export function nativePlan(plan) {
  assert.equal(plan.plan.automatic, true, 'Selected installation is not automatically maintainable');
  assert.equal(plan.plan.commands[0]?.method, 'native', 'Compatibility test must exercise a native updater');
  assert.ok(plan.target_key, 'Missing target binding');
}

// Check the command as data only. The guarded status probe exercises this same
// native program with status arguments, including on Windows where X_OK is a no-op.
export function nativeLoginPlan(plan, provider, installation, home) {
  const { launch, command } = plan;
  assert.equal(plan.provider, provider);
  assert.equal(plan.action, 'login');
  assert.equal(plan.authentication, 'required');
  assert.ok(typeof plan.target_key === 'string' && plan.target_key.trim(), 'Missing login target binding');
  assert.equal(launch.problem, null);
  assert.equal(launch.executable, installation.executable);
  assert.equal(launch.resolved, installation.resolved);
  assert.ok(isAbsolute(command.program));
  assert.equal(command.program, installation.resolved, 'Login must use the inspected native release');
  ownedPath(command.program, home);
  assert.ok(statSync(command.program).isFile(), 'Expected a native login executable');
  accessSync(command.program, constants.X_OK);
  assert.deepEqual(command.args, provider === 'codex' ? ['login'] : ['auth', 'login']);
  assert.equal(command.cwd, home);
  assert.ok(Array.isArray(command.path_prepend) && command.path_prepend.every(isAbsolute));
  assert.equal(command.path_prepend[0], dirname(command.program));
  assert.ok(Array.isArray(command.path_append) && command.path_append.every(isAbsolute));
}

export function bootstrapCommand(recipe, script, baseline, env) {
  if (recipe.kind === 'powershell') {
    const root = env.SYSTEMROOT;
    assert.ok(root, 'Missing Windows SystemRoot');
    const quote = word => "'" + word.replaceAll("'", "''") + "'";
    const body = "$ErrorActionPreference='Stop'; [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12; & " + quote(script) + ' ' + quote(baseline);
    return [join(root, 'System32/WindowsPowerShell/v1.0/powershell.exe'),
      ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-EncodedCommand', Buffer.from(body, 'utf16le').toString('base64')]];
  }
  const args = recipe.id === 'codex' ? ['--release', baseline] : [baseline];
  return [recipe.kind === 'bash' ? '/bin/bash' : '/bin/sh', [script, ...args]];
}

// Probe the approved script in a disposable CI home. Only numeric observations
// leave the private directory. The installed binary is still verified below.
function probeTransfer(program, args, options) {
  const root = mkdtempSync(join(options.cwd, 'observe-'));
  try {
    const curl = join(root, 'curl');
    copyFileSync(new URL('../src/first_install/curl-observer.sh', import.meta.url), curl);
    chmodSync(curl, 0o700);
    run(program, args, { ...options, env: { ...options.env, PATH: root + ':' + options.env.PATH } });
    const attempts = readdirSync(root).filter(id => /^\d+$/.test(id));
    const completed = attempts.filter(id => readFileSync(join(root, id, 'status'), 'utf8') === '0');
    assert.ok(completed.length, 'No payload transfer observed in the reviewed script');
    for (const id of completed) {
      const size = Number(readFileSync(join(root, id, 'size'), 'utf8'));
      assert.ok(Number.isSafeInteger(size) && size > 0);
      const headers = readFileSync(join(root, id, 'headers'), 'latin1').trim().split(/\r?\n\r?\n/).at(-1);
      const length = /^content-length:\s*(\d+)\s*$/im.exec(headers);
      console.log('Observed payload bytes', size, 'response length', length ? Number(length[1]) : 'unknown');
    }
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

export async function compatibility({ recipe, binary, scratch, execute = run, fetcher = fetch, baseEnv = process.env }) {
  const baseline = baselines[recipe.id];
  assert.ok(baseline, `Unsupported provider ${recipe.id}`);
  // Check drift before either the real first install or the explicit old-version bootstrap.
  const content = checkedBootstrap(recipe, await bytes(recipe.url, { fetcher, limit: 262144 }));
  const contexts = {};
  for (const name of ['first-install', 'native-upgrade']) {
    const home = join(scratch, name);
    mkdirSync(home, { recursive: true });
    contexts[name] = { home, env: isolatedEnv(home, baseEnv) };
  }
  function call(context, operation, args = [], expectedStatus = 0) {
    assert.notEqual(operation, 'login', 'Upstream checks must never initiate sign-in');
    const result = execute(binary, [operation, recipe.id, ...args], { env: context.env, cwd: context.home, expectedStatus });
    if (operation === 'install' && execute === run) {
      const events = result.stderr.trim().split(/\r?\n/).map(line => JSON.parse(line));
      assert.deepEqual(events.filter(e => !e.transfer).map(e => [e.phase, e.step]), [
        ['downloading', 'download_bootstrap'], ['downloading', 'verify_bootstrap'],
        ['installing', 'run_installer'], ['verifying', 'verify_installation'],
        ['verifying', 'check_authentication'],
      ]);
      const transfers = events.filter(e => e.transfer);
      if (process.platform !== 'darwin') {
        assert.equal(transfers.length, 0);
        return JSON.parse(result.stdout);
      }
      assert.ok(transfers.every(e => e.phase === 'installing' && e.step === 'download_payload'));
      const completed = transfers.find(e => e.transfer.state === 'completed')?.transfer;
      assert.ok(completed?.received_bytes > 0, 'Missing measured payload from native installation');
      if (completed.total_bytes != null) assert.equal(completed.total_bytes, completed.received_bytes);
      assert.equal(events.at(-1).phase, 'verifying');
      console.log('Native payload bytes', completed.received_bytes, 'length', completed.total_bytes ?? 'unknown');
    }
    return JSON.parse(result.stdout);
  }
  function checkLogin(context, installation) {
    const saved = ['--remembered-launcher', installation.executable];
    const login = call(context, 'login-plan', saved);
    nativeLoginPlan(login, recipe.id, installation, context.home);
    const guard = [...saved, '--expect-target', login.target_key];
    assert.equal(call(context, 'auth-status', guard).authentication, 'required');
    return guard;
  }
  const first = contexts['first-install'];
  assert.equal(call(first, 'install-plan').action, 'install', 'Runner must be clean; an existing CLI shadows first install');
  const installArgs = [];
  if (execute === run) {
    const caps = call(first, 'capabilities');
    const mac = process.platform === 'darwin';
    assert.equal(caps.payload_progress === true, mac);
    assert.equal(caps.download_stall_timeout === true, mac);
    if (mac) installArgs.push('--download-stall-timeout-ms', '120000', '--total-timeout-ms', '540000');
  }
  const installed = call(first, 'install', installArgs);
  assert.equal(installed.authentication, 'required', 'Fresh isolated install must be signed out with a recognized status');
  const current = call(first, 'inspect');
  ownedPath(current.executable, first.home);
  ownedPath(current.resolved, first.home);
  checkLogin(first, current);
  assert.notEqual(current.version, baseline, 'Refresh the old native baseline; it is no longer older than the channel');

  const older = contexts['native-upgrade'];
  const planned = call(older, 'install-plan');
  assert.equal(planned.action, 'install', 'Baseline home must not discover a preinstalled provider');
  if (recipe.id === 'codex') older.env.CODEX_INSTALL_DIR = dirname(planned.location);
  for (const [key, value] of recipe.env) older.env[key] = value;
  for (const key of recipe.remove_env) delete older.env[key];
  const script = join(older.home, recipe.kind === 'powershell' ? 'bootstrap.ps1' : 'bootstrap.sh');
  writeFileSync(script, content);
  const [program, args] = bootstrapCommand(recipe, script, baseline, older.env);
  const bootstrap = process.platform === 'darwin' && execute === run && process.env.GITHUB_ACTIONS === 'true'
    ? probeTransfer : execute;
  bootstrap(program, args, { env: older.env, cwd: older.home });
  const before = call(older, 'inspect');
  assert.equal(before.version, baseline);
  ownedPath(before.executable, older.home);
  ownedPath(before.resolved, older.home);
  const oldGuard = checkLogin(older, before);
  const plan = call(older, 'plan');
  nativePlan(plan);
  const updated = call(older, 'update', ['--expect-target', plan.target_key, '--minimum', current.version]);
  assert.equal(updated.after.meets_minimum, true);
  assert.notEqual(updated.after.installation.version, baseline);
  ownedPath(updated.after.installation.executable, older.home);
  ownedPath(updated.after.installation.resolved, older.home);
  const after = call(older, 'verify', ['--minimum', current.version]);
  assert.equal(after.meets_minimum, true);
  assert.equal(after.installation.executable, before.executable, 'Upgrade switched launchers');
  const stale = call(older, 'auth-status', oldGuard, 1);
  assert.equal(stale.error, 'target_changed');
  assert.ok(!stale.launcher_change, 'Expected a stale login key, not a missing or different launcher');
  checkLogin(older, after.installation);
  assert.equal(call(older, 'auth-status').authentication, 'required');
  return { provider: recipe.id, bootstrap_sha256: recipe.sha256, first_install: current.version,
    native_before: before.version, native_after: after.installation.version, authentication: 'required',
    login_plan: 'verified', stale_login_target: 'rejected' };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [manifest, executable, provider, scratch] = process.argv.slice(2);
  assert.ok(manifest && executable && provider && scratch, 'Usage: upstream_compat.mjs MANIFEST BINARY PROVIDER SCRATCH');
  assert.equal(process.env.GITHUB_ACTIONS, 'true', 'Real upstream installations run only on disposable CI runners');
  assert.ok(process.env.RUNNER_TEMP, 'Missing disposable runner temp directory');
  const child = relative(resolve(process.env.RUNNER_TEMP), resolve(scratch));
  assert.ok(child && child !== '..' && !child.startsWith('..' + sep) && !isAbsolute(child), 'Scratch must be beneath RUNNER_TEMP');
  mkdirSync(scratch, { recursive: true });
  ownedPath(scratch, process.env.RUNNER_TEMP);
  const recipe = JSON.parse(readFileSync(manifest)).installers.find(item => item.id === provider);
  assert.ok(recipe, 'Provider has no first-install recipe on this platform');
  const result = await compatibility({ recipe, binary: resolve(executable), scratch: resolve(scratch) });
  const report = JSON.stringify(result, null, 2) + '\n';
  writeFileSync(join(scratch, 'upstream-result.json'), report);
  console.log(report);
}

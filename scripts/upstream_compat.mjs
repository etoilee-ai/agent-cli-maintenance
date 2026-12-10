import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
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
  function call(context, operation, args = []) {
    const result = execute(binary, [operation, recipe.id, ...args], { env: context.env, cwd: context.home });
    return JSON.parse(result.stdout);
  }
  const first = contexts['first-install'];
  assert.equal(call(first, 'install-plan').action, 'install', 'Runner must be clean; an existing CLI shadows first install');
  const installed = call(first, 'install');
  assert.equal(installed.authentication, 'required', 'Fresh isolated install must be signed out with a recognized status');
  const current = call(first, 'inspect');
  ownedPath(current.executable, first.home);
  ownedPath(current.resolved, first.home);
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
  execute(program, args, { env: older.env, cwd: older.home });
  const before = call(older, 'inspect');
  assert.equal(before.version, baseline);
  ownedPath(before.executable, older.home);
  ownedPath(before.resolved, older.home);
  const plan = call(older, 'plan');
  nativePlan(plan);
  const updated = call(older, 'update', ['--expect-target', plan.target_key, '--minimum', current.version]);
  assert.equal(updated.after.meets_minimum, true);
  assert.notEqual(updated.after.installation.version, baseline);
  ownedPath(updated.after.installation.executable, older.home);
  ownedPath(updated.after.installation.resolved, older.home);
  const after = call(older, 'verify', ['--minimum', current.version]);
  assert.equal(after.meets_minimum, true);
  assert.equal(call(older, 'auth-status').authentication, 'required');
  return { provider: recipe.id, bootstrap_sha256: recipe.sha256, first_install: current.version,
    native_before: before.version, native_after: after.installation.version, authentication: 'required' };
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

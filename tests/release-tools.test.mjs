import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, toNamespacedPath } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { bytes, HttpError, NotPublished, waitForPublication } from '../scripts/http.mjs';
import { isolatedEnv, ownedPath, run } from '../scripts/process.mjs';
import { bootstrapCommand, checkedBootstrap, compatibility, nativeLoginPlan, nativePlan } from '../scripts/upstream_compat.mjs';
import { candidates, consumeRegistries, consumerFiles, registryArtifacts } from '../scripts/verify_release.mjs';
import { mergedRelease } from '../scripts/check_release_source.mjs';
import { needsInstalledUpgrade, needsUpstream } from '../scripts/upstream_changes.mjs';

function scratch(t) {
  const root = mkdtempSync(join(tmpdir(), 'maintenance-release-tests-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return root;
}
const sha = (algorithm, content, encoding = 'hex') => createHash(algorithm).update(content).digest(encoding);

test('real-provider gates keep core coverage and exclude ordinary demo, docs and fixture changes', () => {
  for (const path of ['src/providers/codex.rs', 'src/first_install.rs', 'crates/contract/src/lib.rs', 'examples/upstream_manifest.rs', 'Cargo.lock',
    'Cargo.toml', 'rust-toolchain.toml', 'scripts/upstream_changes.mjs', 'scripts/upstream_compat.mjs',
    'scripts/http.mjs', 'scripts/process.mjs', '.github/workflows/upstream-compatibility.yml']) {
    assert.equal(needsUpstream(['README.md', path]), true, path);
    assert.equal(needsInstalledUpgrade([path]), true, path);
  }
  for (const path of ['scripts/upstream_apps.py', 'Package.swift', 'Sources/AgentCLIDiscovery/Verification.swift',
    'Tests/AgentCLIDiscoveryTests/DesktopTests.swift']) {
    assert.equal(needsUpstream([path]), true, path);
    assert.equal(needsInstalledUpgrade([path]), false, path);
  }
  assert.equal(needsUpstream(['tests/transfer_probe.py']), true);
  assert.equal(needsInstalledUpgrade(['tests/transfer_probe.py']), false);
  const demoOnly = ['README.md', 'docs/protocol.md', 'docs/examples.md', 'SECURITY.md', 'examples/maintenance.rs',
    'examples/registry_consumer.rs', 'npm/examples/maintenance.mjs', 'tests/demo.test.mjs', 'tests/release-tools.test.mjs', 'tests/fixtures/cli.rs'];
  assert.equal(needsUpstream(demoOnly), false);
  assert.equal(needsInstalledUpgrade(demoOnly), false);
  for (const path of ['npm/client.mjs', 'npm/protocol.schema.json', 'package.json', 'package-lock.json',
    'scripts/smoke.mjs', 'scripts/pack.mjs', 'scripts/verify_release.mjs', '.github/workflows/release.yml']) {
    assert.equal(needsUpstream([path]), false, path);
    assert.equal(needsInstalledUpgrade([path]), true, path);
  }
  assert.equal(needsUpstream([...demoOnly, 'src/process.rs']), true);
  assert.equal(needsUpstream([]), false);
  assert.equal(needsInstalledUpgrade([]), false);
});

test('PR detection uses the merge base, catches removed source paths and fails on invalid refs', t => {
  const root = scratch(t);
  const git = (...args) => run('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.invalid', '-c', 'commit.gpgsign=false', ...args], { cwd: root }).stdout.trim();
  git('init', '-b', 'main');
  mkdirSync(join(root, 'src'));
  writeFileSync(join(root, 'src/lib.rs'), 'original');
  git('add', '.'); git('commit', '-m', 'base');
  git('checkout', '-b', 'demo');
  writeFileSync(join(root, 'README.md'), 'demo documentation');
  git('add', '.'); git('commit', '-m', 'docs');
  let head = git('rev-parse', 'HEAD');
  git('checkout', 'main');
  writeFileSync(join(root, 'src/lib.rs'), 'unrelated main change');
  git('add', '.'); git('commit', '-m', 'main only');
  const base = git('rev-parse', 'HEAD');
  const output = join(root, 'actions-output');
  const script = fileURLToPath(new URL('../scripts/upstream_changes.mjs', import.meta.url));
  const detect = (event, baseSha = base) => {
    writeFileSync(output, '');
    const result = run(process.execPath, [script], { cwd: root, expectedStatus: baseSha === 'invalid' ? 1 : 0,
      env: { ...process.env, GITHUB_EVENT_NAME: event, BASE_SHA: baseSha, HEAD_SHA: head, GITHUB_OUTPUT: output } });
    return { result, output: readFileSync(output, 'utf8') };
  };
  assert.equal(detect('pull_request').output, 'run=false\ninstalled=false\n');
  for (const event of ['schedule', 'workflow_dispatch', 'push']) assert.equal(detect(event).output, 'run=true\ninstalled=true\n');
  assert.equal(detect('pull_request', 'invalid').output, '');
  git('checkout', 'demo');
  git('mv', 'src/lib.rs', 'README-source.txt');
  git('commit', '-m', 'move source out of execution directory');
  head = git('rev-parse', 'HEAD');
  assert.equal(detect('pull_request').output, 'run=true\ninstalled=true\n');
});

test('subprocess arguments stay literal without a command shell', () => {
  const literal = "path with spaces & $(do-not-execute) 'quotes'";
  const result = run(process.execPath, ['-e', 'console.log(JSON.stringify(process.argv.slice(1)))', literal]);
  assert.deepEqual(JSON.parse(result.stdout), [literal]);
});

test('real upstream CLI refuses developer machines and scratch paths outside the runner', (t) => {
  const root = scratch(t);
  const driver = new URL('../scripts/upstream_compat.mjs', import.meta.url);
  const args = [fileURLToPath(driver), 'missing.json', 'not-started', 'codex', join(root, 'not-created')];
  const blocked = run(process.execPath, args, { expectedStatus: 1, env: { ...process.env, GITHUB_ACTIONS: 'false' } });
  assert.match(blocked.stderr, /disposable CI runners/);
  assert.equal(existsSync(join(root, 'not-created')), false);
  const escaped = run(process.execPath, args, { expectedStatus: 1,
    env: { ...process.env, GITHUB_ACTIONS: 'true', RUNNER_TEMP: join(root, 'runner') } });
  assert.match(escaped.stderr, /beneath RUNNER_TEMP/);
  assert.equal(existsSync(join(root, 'not-created')), false);
});

test('isolated providers do not inherit credentials, overrides or manager hints', (t) => {
  const home = scratch(t);
  const env = isolatedEnv(home, { Path: '/bin', OS: 'Windows_NT', SYSTEMROOT: 'C:\\Windows', CODEX_API_KEY: 'secret',
    ANTHROPIC_API_KEY: 'secret', GH_TOKEN: 'secret', AGENT_CLI_CODEX_PATH: '/elsewhere', CODEX_MANAGED_BY_NPM: '1' });
  assert.equal(env.PATH, '/bin');
  assert.equal(env.OS, 'Windows_NT', 'The reviewed Windows bootstrap needs its OS marker');
  assert.equal(env.HOME, home);
  assert.equal(env.USERPROFILE, home);
  assert.equal(env.CODEX_HOME, join(home, '.codex'));
  for (const key of ['CODEX_API_KEY', 'ANTHROPIC_API_KEY', 'GH_TOKEN', 'AGENT_CLI_CODEX_PATH', 'CODEX_MANAGED_BY_NPM']) assert.equal(env[key], undefined);
});

test('inspection rejects files and directory aliases outside the test home', (t) => {
  const root = scratch(t);
  const home = join(root, 'home');
  mkdirSync(home);
  const outside = join(root, 'outside');
  mkdirSync(outside);
  writeFileSync(join(outside, 'cli'), 'fixture');
  const alias = join(home, 'alias');
  symlinkSync(outside, alias, process.platform === 'win32' ? 'junction' : 'dir');
  assert.throws(() => ownedPath(join(alias, 'cli'), home), /escaped/);
  writeFileSync(join(home, 'cli'), 'fixture');
  ownedPath(join(home, 'cli'), home);
  ownedPath(toNamespacedPath(join(home, 'cli')), home);
  ownedPath(join(home, 'cli'), toNamespacedPath(home));
  assert.throws(() => ownedPath(toNamespacedPath(join(outside, 'cli')), home), /escaped/);
});

test('bootstrap corruption and size caps fail before any provider execution', async (t) => {
  const content = Buffer.from('reviewed script');
  const recipe = { id: 'codex', url: 'https://example.invalid/script', sha256: sha('sha256', content), kind: 'shell', env: [], remove_env: [] };
  assert.equal(checkedBootstrap(recipe, content), content);
  assert.throws(() => checkedBootstrap(recipe, Buffer.from('changed script')), /bootstrap changed/);
  assert.throws(() => checkedBootstrap(recipe, Buffer.alloc(262145)), /Oversized/);
  let executed = false;
  await assert.rejects(compatibility({ recipe, binary: 'not-started', scratch: scratch(t),
    fetcher: async () => new Response('changed script'), execute: () => { executed = true; } }), /bootstrap changed/);
  assert.equal(executed, false);
});

test('native upgrade requires an automatic native plan and a target binding', () => {
  const good = { plan: { automatic: true, commands: [{ method: 'native' }] }, target_key: 'bound' };
  nativePlan(good);
  assert.throws(() => nativePlan({ ...good, target_key: null }), /binding/);
  assert.throws(() => nativePlan({ ...good, plan: { ...good.plan, automatic: false } }), /automatically/);
  assert.throws(() => nativePlan({ ...good, plan: { ...good.plan, commands: [{ method: 'npm' }] } }), /native updater/);
});

test('baseline commands preserve paths with spaces and use explicit reviewed versions', () => {
  const script = 'C:\\profile with spaces\\bootstrap.ps1';
  const [program, args] = bootstrapCommand({ id: 'codex', kind: 'powershell' }, script, '0.173.0', { SYSTEMROOT: 'C:\\Windows' });
  assert.match(program, /powershell\.exe$/);
  const body = Buffer.from(args.at(-1), 'base64').toString('utf16le');
  assert.ok(body.includes("& '" + script + "' '0.173.0'"));
  assert.match(body, /Tls12/);
  assert.deepEqual(bootstrapCommand({ id: 'codex', kind: 'shell' }, '/tmp/a b/script', '0.173.0', {})[1], ['/tmp/a b/script', '--release', '0.173.0']);
});

function signedOutPlan(provider, home, installation) {
  const { executable, resolved, version } = installation;
  return {
    provider, action: 'login', authentication: 'required', target_key: 'login-' + version,
    launch: { executable, resolved, problem: null },
    command: { program: resolved, args: provider === 'codex' ? ['login'] : ['auth', 'login'],
      cwd: home, path_prepend: [home], path_append: [] },
  };
}

test('native login plans require the selected release, official arguments and a usable binding', t => {
  const home = scratch(t);
  const installation = { executable: join(home, 'launcher'), resolved: join(home, 'release'), version: '1.0.0' };
  writeFileSync(installation.resolved, 'fixture', { mode: 0o755 });
  const plan = signedOutPlan('claude-code', home, installation);
  const check = changes => nativeLoginPlan({ ...plan, ...changes }, 'claude-code', installation, home);
  check({});
  for (const changes of [
    { provider: 'codex' }, { action: 'manual' }, { authentication: 'unknown' }, { target_key: '' },
    { launch: { ...plan.launch, executable: installation.resolved } },
    { command: { ...plan.command, args: ['login'] } },
    { command: { ...plan.command, program: installation.executable } },
    { command: { ...plan.command, cwd: tmpdir() } },
    { command: { ...plan.command, path_append: ['relative'] } },
  ]) assert.throws(() => check(changes));
  if (process.platform !== 'win32') {
    chmodSync(installation.resolved, 0o644);
    assert.throws(() => check({}), { code: 'EACCES' });
  }
});

test('compatibility checks signed-out targets before and after a version change without login', async (t) => {
  const root = scratch(t);
  const content = Buffer.from('reviewed bootstrap');
  const recipe = { id: 'codex', url: 'https://example.invalid/script', sha256: sha('sha256', content), kind: 'shell', env: [], remove_env: [] };
  const events = [];
  let upgraded = false;
  let bootstrapRan = false;
  const execute = (program, args, options) => {
    events.push([program, args]);
    const home = options.env.HOME;
    const cli = join(home, 'cli');
    writeFileSync(cli, 'provider', { mode: 0o755 });
    const version = basename(home) === 'first-install' || upgraded ? '0.174.0' : '0.173.0';
    const installation = { executable: cli, resolved: cli, version };
    if (program !== 'maintenance') {
      assert.equal(program, '/bin/sh');
      assert.deepEqual(args, [join(home, 'bootstrap.sh'), '--release', '0.173.0']);
      assert.ok(!bootstrapRan);
      bootstrapRan = true;
      return { stdout: '' };
    }
    let response;
    switch (args[0]) {
      case 'install-plan': response = { action: 'install', location: cli }; break;
      case 'install': response = { authentication: 'required' }; break;
      case 'inspect': response = installation; break;
      case 'plan': assert.ok(bootstrapRan); response = { plan: { automatic: true, commands: [{ method: 'native' }] }, target_key: 'bound-key' }; break;
      case 'update':
        assert.ok(args.includes('bound-key'));
        assert.ok(args.includes('0.174.0'));
        upgraded = true;
        response = { after: { meets_minimum: true, installation: { ...installation, version: '0.174.0' } } }; break;
      case 'verify': response = { meets_minimum: true, installation }; break;
      case 'login-plan':
        assert.deepEqual(args.slice(1), ['codex', '--remembered-launcher', cli]);
        response = signedOutPlan('codex', home, installation);
        break;
      case 'auth-status': {
        const stale = upgraded && args.at(-1) === 'login-0.173.0';
        if (args.length > 2) {
          assert.deepEqual(args.slice(1), ['codex', '--remembered-launcher', cli, '--expect-target',
            stale ? 'login-0.173.0' : 'login-' + version]);
        }
        assert.equal(options.expectedStatus, stale ? 1 : 0);
        response = stale ? { error: 'target_changed' } : { authentication: 'required' };
        break;
      }
      default: throw new Error('Unexpected operation');
    }
    return { stdout: JSON.stringify(response) };
  };
  const result = await compatibility({ recipe, binary: 'maintenance', scratch: root, execute, fetcher: async () => new Response(content), baseEnv: {} });
  assert.equal(result.native_before, '0.173.0');
  assert.equal(result.native_after, '0.174.0');
  assert.ok(events.some(([, args]) => args[0] === 'install'));
  assert.ok(events.some(([, args]) => args.includes('--release')));
  const checks = events.filter(([, args]) => args[0] === 'auth-status' && args.includes('--expect-target'));
  assert.deepEqual(checks.map(([, args]) => [basename(dirname(args[3])), args.at(-1)]), [
    ['first-install', 'login-0.174.0'],
    ['native-upgrade', 'login-0.173.0'],
    ['native-upgrade', 'login-0.173.0'],
    ['native-upgrade', 'login-0.174.0'],
  ]);
  assert.equal(events.filter(([, args]) => args[0] === 'login-plan').length, 3);
  assert.ok(!JSON.stringify(result).includes('login-0.'));
});

function registryFixture(t) {
  const directory = scratch(t), version = '0.1.1';
  const files = { 'candidate.tgz': Buffer.from('tested npm'), 'agent-cli-contract-0.1.1.crate': Buffer.from('tested contract'),
    'agent-cli-maintenance-0.1.1.crate': Buffer.from('tested maintenance') };
  for (const [file, content] of Object.entries(files)) writeFileSync(join(directory, file), content);
  const tarball = 'https://registry.npmjs.org/@etoilee-ai/agent-cli-maintenance/-/candidate.tgz';
  const metadata = { name: '@etoilee-ai/agent-cli-maintenance', version, dist: { tarball, integrity: 'sha512-' + sha('sha512', files['candidate.tgz'], 'base64') } };
  const records = Object.fromEntries(['agent-cli-contract', 'agent-cli-maintenance'].map(name => [name,
    { vers: version, yanked: false, cksum: sha('sha256', files[`${name}-${version}.crate`]) }]));
  const fetcher = async (url, options) => {
    assert.equal(options.redirect, 'error');
    if (url.startsWith('https://registry.npmjs.org/') && url.endsWith('/0.1.1')) return Response.json(metadata);
    if (url === tarball) return new Response(files['candidate.tgz']);
    for (const name of Object.keys(records)) {
      if (url === `https://index.crates.io/ag/en/${name}`) return new Response(JSON.stringify(records[name]) + '\n');
      if (url === `https://static.crates.io/crates/${name}/${name}-${version}.crate`) return new Response(files[`${name}-${version}.crate`]);
    }
    throw new Error('Unexpected registry URL: ' + url);
  };
  return { directory, version, files, metadata, records, fetcher };
}

test('public registry archives must match the tested candidates byte for byte', async (t) => {
  const f = registryFixture(t);
  const result = await registryArtifacts(f.directory, f.version, f);
  assert.equal(result.version, '0.1.1');
  assert.equal(Object.keys(result.artifacts).length, 3);
  f.files['candidate.tgz'] = Buffer.from('tampered served archive');
  await assert.rejects(registryArtifacts(f.directory, f.version, f));
});

test('registry identity, checksum, yanked versions and untrusted tarball origins fail closed', async (t) => {
  const f = registryFixture(t);
  f.metadata.dist.tarball = 'https://untrusted.invalid/archive';
  await assert.rejects(registryArtifacts(f.directory, f.version, f), /origin/);
  const g = registryFixture(t);
  g.records['agent-cli-contract'].yanked = true;
  await assert.rejects(registryArtifacts(g.directory, g.version, g), /yanked/);
  const h = registryFixture(t);
  h.records['agent-cli-maintenance'].cksum = 'incorrect';
  await assert.rejects(registryArtifacts(h.directory, h.version, h), /differs/);
  const j = registryFixture(t);
  j.metadata.version = '0.1.0';
  await assert.rejects(registryArtifacts(j.directory, j.version, j));
});

test('publication polling retries propagation errors but never retries changed content', async () => {
  let time = 0, attempts = 0;
  const config = { timeout: 10, interval: 3, now: () => time, sleep: async n => { time += n; } };
  const result = await waitForPublication(async () => {
    attempts++;
    if (attempts === 1) throw new HttpError(404, 'registry');
    if (attempts === 2) throw new NotPublished('index lag');
    return 'published';
  }, config);
  assert.equal(result, 'published');
  assert.equal(attempts, 3);
  attempts = 0;
  await assert.rejects(waitForPublication(async () => { attempts++; assert.fail('checksum mismatch'); }, config), /checksum mismatch/);
  assert.equal(attempts, 1);
  const beforeDeadline = time;
  let expiredAttempts = 0;
  await assert.rejects(waitForPublication(async () => { expiredAttempts++; throw new NotPublished('expired'); }, config), /expired/);
  assert.equal(time - beforeDeadline, 10);
  assert.equal(expiredAttempts, 4, 'No final attempt may start at or after the deadline');
  await assert.rejects(waitForPublication(async () => { throw new NotPublished('still missing'); }, config), /still missing/);
});

test('bounded HTTP reads reject errors and oversized bodies', async () => {
  await assert.rejects(bytes('https://example.invalid', { fetcher: async () => new Response('missing', { status: 404 }) }), HttpError);
  await assert.rejects(bytes('https://example.invalid', { fetcher: async () => new Response('too large'), limit: 2 }), /exceeds/);
});

test('registry consumers resolve exact public versions without Git or workspace patches', (t) => {
  const root = scratch(t);
  const commands = [];
  consumeRegistries('0.1.1', { scratch: root, npmPath: join(root, 'npm-cli.js'), execute: (program, args, options) => {
    commands.push([program, args]);
    assert.equal(options.cwd, root);
    assert.equal(options.env.CARGO_HOME, join(root, 'cargo-home'));
    assert.equal(options.env.GH_TOKEN, undefined);
  } });
  const cargo = readFileSync(join(root, 'Cargo.toml'), 'utf8');
  assert.match(cargo, /agent-cli-maintenance = "=0\.1\.1"/);
  assert.match(cargo, /agent-cli-contract = "=0\.1\.1"/);
  assert.doesNotMatch(cargo, /path\s*=|git\s*=|\[patch/);
  assert.ok(commands[0][1].includes('--ignore-scripts'));
  assert.ok(commands[0][1].includes('@etoilee-ai/agent-cli-maintenance@0.1.1'));
  assert.ok(commands[0][1].includes('typescript@5.9.3'));
  assert.ok(commands.some(([, args]) => args.includes('--strict') && args.includes(join(root, 'check-client-types.mts'))));
  assert.ok(commands.at(-1)[1].includes('--locked'));
  const source = consumerFiles('0.1.1').node;
  run(process.execPath, ['--input-type=module', '--check'], { input: source });
  assert.throws(() => candidates(root, '../invalid'), /match/);
});

test('candidate consumers use both extracted crates and the exact npm archive', t => {
  const root = scratch(t);
  const archives = scratch(t);
  for (const name of ['candidate.tgz', 'agent-cli-contract-0.2.0.crate', 'agent-cli-maintenance-0.2.0.crate']) writeFileSync(join(archives, name), 'fixture');
  const commands = [];
  consumeRegistries('0.2.0', { scratch: root, candidateDirectory: archives, npmPath: join(root, 'npm-cli.js'),
    execute: (program, args) => commands.push([program, args]) });
  assert.deepEqual(commands.slice(0, 2).map(([program, args]) => [program, args[1]]), [
    ['tar', join(archives, 'agent-cli-contract-0.2.0.crate')],
    ['tar', join(archives, 'agent-cli-maintenance-0.2.0.crate')],
  ]);
  const cargo = readFileSync(join(root, 'Cargo.toml'), 'utf8');
  assert.match(cargo, /\[patch.crates-io\]/);
  for (const name of ['agent-cli-contract', 'agent-cli-maintenance']) assert.ok(cargo.includes(JSON.stringify(join(root, 'candidate-crates', `${name}-0.2.0`))));
  assert.ok(commands[2][1].includes(join(archives, 'candidate.tgz')));
  assert.ok(commands.at(-1)[1].includes('--locked'));
});

test('release authorization rejects an unmerged commit and accepts it only after merge', (t) => {
  const root = scratch(t);
  const git = (...args) => run('git', args, { cwd: root }).stdout.trim();
  git('init', '-b', 'main');
  git('config', 'user.name', 'Fixture');
  git('config', 'user.email', 'fixture@example.invalid');
  git('config', 'commit.gpgsign', 'false');
  git('config', 'core.hooksPath', join(root, 'no-hooks'));
  writeFileSync(join(root, 'file'), 'base');
  git('add', 'file'); git('commit', '-m', 'base');
  git('update-ref', 'refs/remotes/origin/main', 'HEAD');
  git('switch', '-c', 'feature');
  writeFileSync(join(root, 'file'), 'feature');
  git('add', 'file'); git('commit', '-m', 'feature');
  const sha = git('rev-parse', 'HEAD');
  const release = { version: '0.1.1', refName: 'v0.1.1', sha, cwd: root };
  assert.throws(() => mergedRelease(release), /already be merged/);
  git('switch', 'main'); git('merge', '--no-ff', '--no-edit', 'feature');
  git('update-ref', 'refs/remotes/origin/main', 'HEAD');
  mergedRelease(release);
  assert.throws(() => mergedRelease({ ...release, refName: 'v0.1.0' }), /match the package/);
});

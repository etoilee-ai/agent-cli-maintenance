import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve, isAbsolute } from 'node:path';
import { pathToFileURL } from 'node:url';
import test from 'node:test';
import { executablePath } from '@etoilee-ai/agent-cli-maintenance';

const supported = (process.platform === 'darwin' && ['arm64', 'x64'].includes(process.arch)) ||
  (process.platform === 'win32' && process.arch === 'x64');
const root = supported ? resolve(dirname(executablePath()), '../..') : process.cwd();
const index = join(root, 'npm/index.mjs');
const bundled = supported ? executablePath() : '';
const binary = process.env.MAINTENANCE_TEST_BINARY ||
  (existsSync(bundled) ? bundled : resolve('target/debug/agent-cli-maintenance' + (process.platform === 'win32' ? '.exe' : '')));

test('npm exposes exactly the library-owned command', () => {
  const manifest = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
  assert.deepEqual(manifest.bin, { 'agent-cli-maintenance': './npm/cli.mjs' });
});

test('English and Chinese READMEs link to each other and share examples and references', () => {
  const read = file => readFileSync(join(root, file), 'utf8').replaceAll('\r\n', '\n');
  const english = read('README.md');
  const chinese = read('README.zh-CN.md');
  assert.ok(english.split('## ')[0].includes('[简体中文](README.zh-CN.md)'));
  assert.ok(chinese.split('## ')[0].includes('[English](README.md)'));

  // Cargo compiles the English Rust snippet. Keep all runnable blocks identical in translation.
  const blocks = text => text.match(/```[^\n]+\n[\s\S]*?```/g);
  assert.deepEqual(blocks(chinese), blocks(english));
  const references = text => Array.from(text.matchAll(/\]\(([^)]+)\)/g), match => match[1])
    .filter(link => !['README.md', 'README.zh-CN.md'].includes(link)).sort();
  const site = 'https://etoilee-ai.github.io/agent-cli-maintenance/';
  const localized = references(english).map(link =>
    link.startsWith(site) ? site + 'zh-cn/' + link.slice(site.length) : link);
  assert.deepEqual(references(chinese), localized.sort());
});

test('shipped documentation has valid local links, JSON and JavaScript examples', () => {
  for (const file of ['README.md', 'README.zh-CN.md', 'CONTRIBUTING.md', 'SECURITY.md', 'CHANGELOG.md',
    'docs/node.md', 'docs/rust.md', 'docs/protocol.md', 'docs/design.md', 'docs/releasing.md', 'docs/examples.md']) {
    const path = join(root, file);
    const content = readFileSync(path, 'utf8').replaceAll('\r\n', '\n');
    for (const [, link] of content.matchAll(/\]\(([^)]+)\)/g)) {
      if (link.includes('://') || link.startsWith('#')) continue;
      assert.ok(existsSync(resolve(dirname(path), link.split('#')[0])), `${file}: ${link}`);
    }
    for (const [, type, code] of content.matchAll(/```(json|js)\n([\s\S]*?)```/g)) {
      if (type === 'json') JSON.parse(code);
      else {
        const checked = spawnSync(process.execPath, ['--input-type=module', '--check'], { input: code, encoding: 'utf8' });
        assert.equal(checked.status, 0, `${file}: ${checked.stderr}`);
      }
    }
  }
});

test('shipped Node demo resolves the client and inspects without maintenance', t => {
  const home = mkdtempSync(join(tmpdir(), 'maintenance-shipped-demo-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const cli = join(home, process.platform === 'win32' ? 'codex.cmd' : 'codex');
  writeFileSync(cli, process.platform === 'win32' ? '@echo off\r\necho codex-cli 0.1.0\r\n' : '#!/bin/sh\necho codex-cli 0.1.0\n', { mode: 0o755 });
  const env = { HOME: home, USERPROFILE: home, AGENT_CLI_CODEX_PATH: cli, PATH: home };
  for (const key of ['SystemRoot', 'SYSTEMROOT', 'WINDIR', 'TEMP', 'TMP']) {
    if (process.env[key]) env[key] = process.env[key];
  }
  // Installed-host CI must resolve the package's bundled binary without an override.
  const override = existsSync(bundled) ? [] : ['--executable', binary];
  const result = spawnSync(process.execPath, [join(root, 'npm/examples/maintenance.mjs'), ...override], { env, encoding: 'utf8', timeout: 10000 });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.equal(JSON.parse(result.stdout).value.version, '0.1.0');
});

test('platform mapping accepts exactly the three release targets', () => {
  for (const [platform, arch, valid] of [
    ['darwin', 'arm64', true], ['darwin', 'x64', true], ['win32', 'x64', true],
    ['darwin', 'ia32', false], ['win32', 'arm64', false], ['linux', 'x64', false],
  ]) {
    const code = `Object.defineProperty(process, 'platform', {value:${JSON.stringify(platform)}});
      Object.defineProperty(process, 'arch', {value:${JSON.stringify(arch)}});
      const {executablePath} = await import(${JSON.stringify(pathToFileURL(index).href)});
      console.log(executablePath());`;
    const result = spawnSync(process.execPath, ['--input-type=module', '-e', code], { encoding: 'utf8' });
    assert.equal(result.status === 0, valid, result.stderr);
    if (valid) assert.match(result.stdout, new RegExp(`native[\\\\/]${platform}-${arch}[\\\\/]agent-cli-maintenance`));
    else assert.match(result.stderr, /Unsupported maintenance target/);
  }
});

function wrapperFixture(t) {
  const directory = mkdtempSync(join(tmpdir(), 'maintenance-npm-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  mkdirSync(join(directory, 'npm'));
  copyFileSync(join(root, 'package.json'), join(directory, 'package.json'));
  for (const file of ['cli.mjs', 'index.mjs', 'terminal.mjs', 'client.mjs', 'protocol.schema.json']) copyFileSync(join(root, 'npm', file), join(directory, 'npm', file));
  const native = join(directory, 'native', process.platform + '-' + process.arch);
  mkdirSync(native, { recursive: true });
  return { cli: join(directory, 'npm/cli.mjs'), native: join(native, 'agent-cli-maintenance' + (process.platform === 'win32' ? '.exe' : '')) };
}

test('CLI metadata and structured nonzero errors survive the npm wrapper', { skip: !supported }, (t) => {
  assert.ok(existsSync(binary), `Build agent-cli-maintenance first: ${binary}`);
  const fixture = wrapperFixture(t);
  copyFileSync(binary, fixture.native);
  for (const [args, status, key] of [[['--help'], 0, 'usage'], [['--version'], 0, 'protocol_version'], [['unknown', 'codex'], 1, 'error']]) {
    const result = spawnSync(process.execPath, [fixture.cli, ...args], { encoding: 'utf8', timeout: 10_000 });
    assert.ifError(result.error);
    assert.equal(result.status, status, result.stdout + result.stderr);
    const response = JSON.parse(result.stdout);
    assert.ok(response[key]);
    if (key === 'protocol_version') {
      assert.equal(response[key], 2);
      assert.equal(response.name, 'agent-cli-maintenance');
      assert.equal(response.version, JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')).version);
    }
    if (key === 'usage') assert.ok(response.usage.startsWith('agent-cli-maintenance '));
  }
});

test('missing native executable produces a useful failure', { skip: !supported }, (t) => {
  const fixture = wrapperFixture(t);
  const result = spawnSync(process.execPath, [fixture.cli, '--version'], { encoding: 'utf8', timeout: 10_000 });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /ENOENT/);
});

test('Unix SIGTERM is forwarded and the wrapper waits for child exit', { skip: process.platform !== 'darwin' || !supported, timeout: 10_000 }, async (t) => {
  const fixture = wrapperFixture(t);
  writeFileSync(fixture.native, '#!/bin/sh\ntrap "exit 42" TERM\necho ready\ni=0\nwhile [ "$i" -lt 100 ]; do /bin/sleep .05; i=$((i+1)); done\nexit 99\n', { mode: 0o755 });
  const child = spawn(process.execPath, [fixture.cli], { stdio: ['ignore', 'pipe', 'pipe'] });
  t.after(() => { if (child.exitCode === null) child.kill('SIGKILL'); });
  const exited = new Promise((resolve, reject) => { child.once('exit', (code, signal) => resolve({ code, signal })); child.once('error', reject); });
  await new Promise((resolve, reject) => { child.stdout.once('data', resolve); child.once('error', reject); child.once('exit', () => reject(new Error('wrapper exited before readiness'))); });
  child.kill('SIGTERM');
  assert.deepEqual(await exited, { code: 42, signal: null });
});

const { guide, verifyBackup } = await import(pathToFileURL(join(root, 'npm/fix.mjs')).href);

test('fix refuses piped confirmation and unknown arguments without launching a provider', () => {
  for (const args of [['codex'], ['claude-code', '--yes'], ['__proto__'], []]) {
    const result = spawnSync(process.execPath, [join(root, 'npm/cli.mjs'), 'fix', ...args], {
      input: 'u\nUPDATE\n',
      encoding: 'utf8',
      timeout: 5000,
    });
    assert.equal(result.status, 2, result.stderr);
    assert.match(result.stderr, /interactive terminal only/);
  }
});

function fixSession(answers, overrides = {}) {
  const launch = { executable: '/bin/codex', resolved: '/bin/codex', method: 'native', ...overrides.launch };
  const calls = [];
  const output = [];
  const prompts = [];
  const invoke = async (op, agent, options) => {
    assert.equal(agent, overrides.agent ?? 'codex');
    calls.push([op, options]);
    if (op === 'update' && overrides.error) return { kind: 'error', error: overrides.error };
    const value = {
      discover: {
        candidates: [
          {
            launch,
            probe: options.probe ? { status: 'ok', version: '0.9.0' } : { status: 'not_requested' },
            ...overrides.row,
          },
        ],
      },
      resolve: options.bindProbe ? { ...launch, probe_key: 'fixture-key' } : launch,
      inspect: { ...launch, version: overrides.version ?? '0.9.0' },
      plan: {
        executable: launch.executable,
        method: 'native',
        program: 'codex',
        args: ['update'],
        remove_env: [],
        plan: { automatic: true },
        target_key: 'snapshot',
        ...overrides.plan,
      },
      update: {
        before: { ...launch, version: '0.9.0' },
        after: { installation: { ...launch, version: '1.0.0', ...overrides.after } },
      },
    }[op];
    assert.ok(value, op);
    return { kind: 'response', ok: true, value };
  };
  return {
    calls,
    output,
    prompts,
    done: guide(overrides.agent ?? 'codex', {
      npmTarget: overrides.npmTarget,
      invoke,
      print: line => output.push(line),
      ask: async question => {
        prompts.push(question);
        return answers.shift() ?? '';
      },
      request:
        overrides.request ??
        (async () => {
          throw new Error('Offline');
        }),
    }),
  };
}

test('fix requires a fresh automatic bound plan, explicit confirmation and matching verified launcher', async () => {
  for (const config of [
    { plan: { target_key: null } },
    { plan: { executable: '/elsewhere' } },
    { plan: { plan: { automatic: false } } },
    { row: { desktop: {} } },
    { row: { requires_pin: true } },
    { launch: { executable: '/bin/\x1b[31mcodex' } },
    { plan: { args: ['\nUPDATE'] } },
  ]) {
    const attempt = fixSession(['u', 'UPDATE'], config);
    await attempt.done;
    assert.ok(!attempt.calls.some(([op]) => op === 'update'));
    assert.doesNotMatch(attempt.output.join(''), /\x1b/);
  }
  const cancelled = fixSession(['u', 'y']);
  await cancelled.done;
  assert.deepEqual(
    cancelled.calls.filter(([, options]) => !options.bindProbe).map(([op]) => op),
    ['discover', 'resolve', 'plan'],
  );
  const approved = fixSession(['u', 'UPDATE']);
  await approved.done;
  assert.equal(approved.calls.at(-2)[1].rememberedLauncher, '/bin/codex');
  assert.equal(approved.calls.at(-1)[1].expectedTarget, 'snapshot');
  assert.match(approved.output.join(' '), /Verified.*1\.0\.0/);
  const changed = fixSession(['u', 'UPDATE'], { error: { error: 'target_changed', detail: 'Replan' } });
  await assert.rejects(changed.done, /target_changed/);
  assert.equal(changed.calls.filter(([op]) => op === 'update').length, 1);
  await assert.rejects(
    fixSession(['u', 'UPDATE'], { after: { executable: '/different' } }).done,
    /Selection changed/,
  );
});

test('fix keeps network and probe opt-ins separate and compares only validated npm metadata', async () => {
  let requests = 0;
  const request = async (url, options) => {
    requests++;
    assert.equal(url, 'https://registry.npmjs.org/@openai%2fcodex/latest');
    assert.equal(options.redirect, 'error');
    return { ok: true, json: async () => ({ name: '@openai/codex', version: '0.10.0' }) };
  };
  const local = fixSession(['v', 'n', 'p', ''], { request });
  await local.done;
  assert.equal(requests, 0);
  assert.ok(local.calls.every(([, options]) => !options.probe));
  const online = fixSession(['v', 'y', 'l', ''], {
    request,
    launch: { method: 'npm', executable: process.execPath, resolved: process.execPath },
  });
  await online.done;
  assert.equal(requests, 1);
  assert.equal(online.calls.find(([op]) => op === 'inspect')[1].expectedProbe, 'fixture-key');
  assert.ok(online.calls.every(([, options]) => !options.probe));
  assert.equal(online.calls.find(([op]) => op === 'inspect')[1].env.AGENT_CLI_CODEX_PATH, process.execPath);
  assert.match(online.output.join(' '), /Below npm latest/);
  for (const bad of [
    undefined,
    async () => ({ ok: true, json: async () => ({ name: 'wrong', version: '1.0.0' }) }),
  ]) {
    const offline = fixSession(['l', ''], { request: bad });
    await offline.done;
    assert.match(offline.output.join(' '), /No version assumed/);
  }
});

test(
  'fix uses the native updater and moves only a reviewed unused dangling link',
  {
    skip: process.platform !== 'darwin',
    timeout: 30000,
  },
  async t => {
    const { realpathSync, symlinkSync, readlinkSync, readdirSync, lstatSync, unlinkSync } =
      await import('node:fs');
    const { run } = await import('@etoilee-ai/agent-cli-maintenance/client');
    const home = realpathSync(mkdtempSync(join(tmpdir(), 'maintenance-fix-')));
    t.after(() => rmSync(home, { recursive: true, force: true }));
    const dir = join(home, '.local/bin');
    const extra = join(home, 'bin');
    const versions = join(home, '.local/share/claude/versions');
    for (const path of [dir, extra, versions]) mkdirSync(path, { recursive: true, mode: 0o700 });
    const selected = join(dir, 'claude');
    const old = join(extra, 'claude');
    const file = join(versions, '1.2.3');
    writeFileSync(
      file,
      '#!/bin/sh\nif [ "$1" = update ]; then echo yes > "$HOME/updated"; fi\necho "1.2.3 (Claude Code)"\n',
      { mode: 0o700 },
    );
    symlinkSync(file, selected);
    symlinkSync(join(home, 'gone'), old);
    const env = { HOME: home, PATH: dir + ':' + extra };
    const output = [];
    const session = (...answers) =>
      guide('claude-code', {
        home,
        print: line => output.push(line),
        ask: async question => {
          const answer = answers.shift();
          return typeof answer === 'function' ? answer(question) : (answer ?? '');
        },
        invoke: (op, agent, options) =>
          run(op, agent, {
            ...options,
            env: options.env ? { ...env, AGENT_CLI_CLAUDE_PATH: options.env.AGENT_CLI_CLAUDE_PATH } : env,
            executable: binary,
            timeoutMs: 5000,
          }),
      });
    await session(
      'v',
      () => {
        unlinkSync(old);
        writeFileSync(old, '#!/bin/sh\necho unexpected > "$HOME/probed"\n', { mode: 0o700 });
        return 'y';
      },
      '',
    );
    assert.ok(!existsSync(join(home, 'probed')));
    unlinkSync(old);
    symlinkSync(join(home, 'gone'), old);
    await assert.rejects(
      session('v', () => {
        writeFileSync(file, '#!/bin/sh\necho unexpected > "$HOME/probed"\n', { mode: 0o700 });
        return 'y';
      }),
      /target_changed/,
    );
    assert.ok(!existsSync(join(home, 'probed')));
    writeFileSync(
      file,
      '#!/bin/sh\nif [ "$1" = update ]; then echo yes > "$HOME/updated"; fi\necho "1.2.3 (Claude Code)"\n',
      { mode: 0o700 },
    );
    await session('u', '');
    assert.ok(!existsSync(join(home, 'updated')));
    await session('u', 'UPDATE');
    assert.ok(existsSync(join(home, 'updated')), output.join('\n'));
    assert.match(output.join(' '), /Version unchanged.*1\.2\.3/);
    let menuReturns = 0;
    const backAtMenu = question => {
      assert.match(question, /\[d\] Details/);
      menuReturns++;
      return '';
    };
    await session('c', backAtMenu);
    const working = readFileSync(file, 'utf8');
    writeFileSync(file, '#!/bin/sh\nexit 1\n');
    await session('v', 'y', 'c', backAtMenu);
    assert.equal(menuReturns, 2);
    assert.match(output.join(' '), /failed[\s\S]*claude/);
    assert.ok(lstatSync(old).isSymbolicLink());
    writeFileSync(file, working);
    await assert.rejects(
      session('v', 'y', 'c', () => {
        writeFileSync(file, working + '# changed\n');
        return 'MOVE';
      }),
      /Selection changed/,
    );
    assert.ok(lstatSync(old).isSymbolicLink());
    writeFileSync(file, working);
    await session('v', 'y', 'c', '', backAtMenu);
    assert.equal(menuReturns, 3);
    assert.ok(output.includes('Keep       ' + selected));
    assert.ok(output.includes('Back up    ' + old));
    assert.ok(output.includes('Missing    ' + join(home, 'gone')));
    assert.match(output.join(' '), /To undo, move it back only if/);
    assert.ok(lstatSync(old).isSymbolicLink());
    await assert.rejects(
      session('v', 'y', 'c', () => {
        unlinkSync(old);
        symlinkSync(join(home, 'different'), old);
        return 'MOVE';
      }),
      /Link changed/,
    );
    assert.equal(readlinkSync(old), join(home, 'different'));
    unlinkSync(old);
    symlinkSync(join(home, 'gone'), old);
    await session('c', 'v', 'y', 'c', 'MOVE', () => assert.fail('MOVE should finish cleanup'));
    const backup = readdirSync(extra).find(name => name.startsWith('.agent-doctor-'));
    assert.ok(backup, output.join('\n'));
    assert.equal(readlinkSync(join(extra, backup, 'claude')), join(home, 'gone'));
    assert.equal(readlinkSync(selected), file);
    const moved = join(extra, backup, 'claude');
    const original = lstatSync(moved, { bigint: true });
    const expected = { dev: original.dev, ino: original.ino, target: readlinkSync(moved), path: selected };
    unlinkSync(moved);
    writeFileSync(moved, 'replacement');
    assert.throws(() => verifyBackup(moved, expected), /Backup identity mismatch/);
    assert.equal(readFileSync(moved, 'utf8'), 'replacement');
    assert.equal(readlinkSync(selected), file);
    assert.throws(() => lstatSync(old), { code: 'ENOENT' });
    symlinkSync(file, old);
    await session('v', 'y', 'c', 'MOVE');
    assert.equal(readlinkSync(old), file);
    unlinkSync(old);
    symlinkSync(join(home, 'Example.app/Contents/MacOS/claude'), old);
    await session('v', 'y', 'c', 'MOVE');
    assert.ok(lstatSync(old).isSymbolicLink());
  },
);

test('first install preview refreshes discovery and waits for explicit probe consent', async () => {
  for (const [appears, consent] of [
    [true, 'y'],
    [false, 'n'],
    [false, 'y'],
  ]) {
    let scans = 0,
      plans = 0;
    const answers = appears ? ['y', ''] : ['i', consent, 'unexpected'];
    await guide('codex', {
      print: () => {},
      ask: async question => {
        if (!appears) assert.match(question, /version probe/);
        return answers.shift() ?? '';
      },
      invoke: async op => {
        if (op === 'discover') scans++;
        if (op === 'install-plan') plans++;
        const launch = { problem: 'missing_cli' };
        const candidates = appears && scans === 2 ? [{ launch, probe: { status: 'unavailable' } }] : [];
        return { kind: 'response', ok: true, value: op === 'discover' ? { candidates } : launch };
      },
    });
    assert.equal(scans, 2);
    assert.equal(plans, !appears && consent === 'y' ? 1 : 0);
    if (!appears) assert.deepEqual(answers, ['unexpected']);
  }
});

test('fix refreshes the default after probing and never reorders pinned siblings', async () => {
  const row = (name, requires_pin = false) => {
    const path = '/bin/' + name;
    return {
      launch: { executable: path, resolved: path, method: 'native' },
      probe: { status: 'not_requested' },
      search_dir: '/bin',
      requires_pin,
    };
  };
  const old = row('codex.cmd', true);
  const current = row('codex.exe');
  const answers = ['v', 'y', 'd', 'l', 'p'];
  const output = [];
  let scanned = 0,
    inspected = 0;
  await guide('codex', {
    print: line => output.push(line),
    ask: async () => answers.shift() ?? '',
    request: async () => ({ ok: true, json: async () => ({ name: '@openai/codex', version: '2.0.0' }) }),
    invoke: async (op, agent, options) => {
      const launch =
        options.env?.AGENT_CLI_CODEX_PATH === old.launch.executable || scanned === 1 ? old.launch : current.launch;
      let value;
      if (op === 'discover') {
        assert.equal(options.probe, false);
        value = { candidates: structuredClone(++scanned === 1 ? [old] : [current, old]) };
      } else if (op === 'resolve')
        value = options.bindProbe ? { ...launch, probe_key: launch.executable } : launch;
      else {
        assert.equal(op, 'inspect');
        assert.equal(options.expectedProbe, old.launch.executable);
        inspected++;
        value = { ...old.launch, version: '1.0.0' };
      }
      return { kind: 'response', ok: true, value };
    },
  });
  assert.equal(inspected, 1);
  assert.equal(scanned, 2);
  assert.match(output.filter(line => line.includes('Selected by Doctor')).at(-1), /Not checked[\s\S]*codex\.exe/);
  assert.match(output.join(' '), /Only measured stable versions/);
  assert.match(output.join(' '), /Pinned entries/);
  assert.doesNotMatch(output.join(' '), /Move the preferred|put the preferred|Save the old order/);
});

test('fix isolates rejected desktop entries and version failures but stops on stale keys or cancellation', async () => {
  const launches = ['good', 'desktop', 'failed', 'last'].map(name => ({
    executable: '/bin/' + name,
    resolved: '/bin/' + name,
    method: 'native',
  }));
  async function exercise(failure, output, inspected) {
    const answers = ['v', 'y', 'd', 'l', 'p'];
    await guide('codex', {
      print: line => output.push(line),
      ask: async () => answers.shift() ?? '',
      request: async () => ({ ok: true, json: async () => ({ name: '@openai/codex', version: '2.0.0' }) }),
      invoke: async (op, agent, options) => {
        const index = options.env ? launches.findIndex(l => l.executable === options.env.AGENT_CLI_CODEX_PATH) : 0;
        const launch = launches[index];
        const ok = value => ({ kind: 'response', ok: true, value });
        const reject = error => ({ kind: 'error', ok: false, error });
        if (op === 'discover')
          return ok({
            candidates: launches.map((launch, i) => ({
              launch,
              probe: { status: 'not_requested' },
              desktop: i === 1 ? {} : null,
            })),
          });
        if (op === 'resolve') {
          if (!options.bindProbe) return ok(launch);
          if (index === 1)
            return reject({
              error: 'failed',
              category: 'execution',
              desktop_diagnostic: { stage: 'signature_validation' },
            });
          return ok({ ...launch, probe_key: 'key' + index });
        }
        assert.equal(op, 'inspect');
        inspected.push(index);
        assert.equal(options.expectedProbe, 'key' + index);
        if (index === 2) return reject(failure);
        return ok({ ...launch, version: index === 0 ? '1.0.0' : '3.0.0' });
      },
    });
  }
  for (const category of ['probe', 'timeout']) {
    const output = [],
      inspected = [];
    await exercise(
      { error: 'failed', category, probe: { kind: category === 'probe' ? 'version_invalid' : 'version_timeout' } },
      output,
      inspected,
    );
    assert.deepEqual(inspected, [0, 2, 3]);
    const text = output.join('\n');
    assert.match(text, /unavailable[^\n]*\n  \/bin\/desktop/);
    assert.match(text, /failed[^\n]*\n  \/bin\/failed/);
    assert.match(text, /3\.0\.0[^\n]*\n  \/bin\/last/);
    assert.match(text, /Below npm latest/);
    assert.match(text, /Check the shell/);
  }
  for (const error of ['target_changed', 'shutdown', 'busy']) {
    const inspected = [];
    await assert.rejects(exercise({ error, detail: 'stop' }, [], inspected), new RegExp(error));
    assert.deepEqual(inspected, [0, 2]);
  }
});

const { doctorPath, palette, summary, help, offerReport } = await import(pathToFileURL(join(root, 'npm/terminal.mjs')).href);

test('npx removes only its own PATH prefix, retaining project bins on the original PATH', async () => {
  const { win32, posix } = await import('node:path');
  const exec = { npm_command: 'exec', npm_lifecycle_event: 'npx' };
  for (const platform of [win32, posix]) {
    const base = platform === win32 ? 'C:\\Program Files' : '/usr/local';
    const dir = (...parts) => platform.join(base, ...parts);
    const project = dir('project', 'node_modules', '.bin');
    const marker = dir('npm', 'node_modules', '@npmcli', 'run-script', 'lib', 'node-gyp-bin');
    const original = [dir('bin'), project, '', dir('bin')].join(platform.delimiter);
    const PATH = [dir('_npx', 'id', 'node_modules', '.bin'), project, marker, original].join(platform.delimiter);
    assert.equal(doctorPath({ ...exec, PATH }, platform), original);
    assert.equal(doctorPath({ PATH }, platform), undefined);
    assert.equal(doctorPath({ ...exec, PATH: original }, platform), undefined);
    assert.equal(doctorPath({ ...exec, PATH, npm_lifecycle_event: 'build' }, platform), undefined);
    assert.equal(doctorPath({ ...exec, PATH: dir('real') + platform.delimiter + PATH }, platform), undefined);
  }
});

test('human reports use semantic colors only on capable terminals and escape path controls', () => {
  const tty = { isTTY: true };
  const report = {
    provider: 'Codex', probed: true, findings: [{ code: 'older_selected_version' }],
    launchers: [{ selected: true, path: '/bin/\x1b[2Jcodex', method: 'native', version: '1.0.0' }],
  };
  const colored = summary(report, palette(tty, {}));
  assert.match(colored, /\x1b\[33m! An older/);
  assert.match(colored, /\x1b\[36m.*Selected by Doctor/);
  assert.match(colored, /\x1b\[32m✓/);
  assert.doesNotMatch(colored, /\x1b\[2J/);
  for (const ui of [palette({}, {}), palette(tty, { NO_COLOR: '' }), palette(tty, { TERM: 'dumb' })]) {
    assert.equal(summary(report, ui), colored.replace(/\x1b\[\d+m/g, ''));
    assert.match(help(ui), /fix <agent>/);
  }
});

test('doctor human and JSON modes agree in an npx project without probing injected paths',
  { skip: process.platform !== 'darwin', timeout: 30000 }, t => {
    const fixture = wrapperFixture(t);
    copyFileSync(binary, fixture.native);
    const home = dirname(dirname(fixture.cli));
    const bin = join(home, 'bin');
    const project = join(home, 'project/node_modules/.bin');
    const mark = join(home, 'npm/@npmcli/run-script/lib/node-gyp-bin');
    for (const dir of [bin, project]) mkdirSync(dir, { recursive: true });
    const launcher = join(bin, 'claude');
    const shadow = join(project, 'claude');
    writeFileSync(launcher, '#!/bin/sh\necho "2.1.89 (Claude Code)"\n', { mode: 0o700 });
    writeFileSync(shadow, '#!/bin/sh\necho ran > "$HOME/shadow"\necho "2.1.90 (Claude Code)"\n', { mode: 0o700 });
    const env = { HOME: home, PATH: [project, mark, bin].join(':'), npm_lifecycle_event: 'npx', npm_command: 'exec' };
    function check(args, extra = {}) {
      const r = spawnSync(process.execPath, [fixture.cli, ...args], {
        encoding: 'utf8', timeout: 10000, env: { ...env, ...extra },
      });
      assert.ifError(r.error);
      assert.equal(r.status, 0, r.stderr);
      assert.doesNotMatch(r.stdout, /\x1b/);
      return r.stdout;
    }
    const args = ['doctor', 'claude-code', '--probe'];
    const report = JSON.parse(check(args));
    assert.deepEqual(JSON.parse(check([...args, '--interactive'])), report);
    assert.equal(report.launchers.find(r => r.selected).version, '2.1.89');
    assert.match(check([...args, '--human']), /Claude Code · ✓ 2\.1\.89\n  ~\/bin\/claude\n$/);
    assert.match(check(['doctor', 'claude-code', '--human']), /Files only/);
    rmSync(launcher);
    const missing = check([...args, '--human']);
    assert.match(missing, /fix claude-code.*\[i\]/);
    assert.doesNotMatch(missing, /install-plan/);
    assert.ok(!existsSync(join(home, 'shadow')));
    const override = JSON.parse(check(args, { AGENT_CLI_CLAUDE_PATH: shadow }));
    assert.equal(override.launchers.find(r => r.selected).version, '2.1.90');
    assert.ok(existsSync(join(home, 'shadow')));
    const paired = check(['doctor', '--human'], { AGENT_CLI_CODEX_PATH: join(bin, 'missing') });
    assert.match(paired, /Codex[\s\S]*Claude Code/);
    assert.match(check(['--help', '--human']), /fix <agent>/);
    assert.match(JSON.parse(check(['--help', '--json'])).fix, /interactive/);
  });

test('ordinary Y confirms a probe while cancel and empty cleanup return to the menu', async () => {
  const session = fixSession(['v', 'Y', 'u', '', 'c', 'p'], {
    launch: { method: 'npm' }, plan: { method: 'npm' },
  });
  await session.done;
  assert.ok(session.calls.some(([op]) => op === 'inspect'));
  assert.ok(!session.calls.some(([op]) => op === 'update'));
  assert.match(session.output.join(' '), /Cancelled.*No eligible.*Check the shell/s);
});

test('human Doctor distinguishes an off-PATH selection and keeps unverified apps away from probes', () => {
  const ui = palette({}, {});
  const row = {
    selected: true,
    path: '~/.local/bin/codex',
    method: 'native',
    version: '1.0.0',
    on_path: false,
  };
  const report = { provider: 'Codex', probed: true, findings: [], launchers: [row] };
  const empty = summary({ ...report, probed: false, launchers: [] }, ui, 'npx tool@0.6.3');
  assert.match(empty, /0 launchers[\s\S]*Files only\.[\s\S]*npx tool@0.6.3 fix codex/);
  assert.doesNotMatch(empty, /--probe/);
  assert.match(summary(report, ui), /not on PATH[\s\S]*Check your shell/);
  assert.doesNotMatch(summary(report, ui), /No repair/);
  assert.doesNotMatch(summary({ ...report, launchers: [{ ...row, on_path: undefined }] }, ui), /not on PATH/);
  assert.doesNotMatch(
    summary({ ...report, probed: false, findings: [{ code: 'desktop_unverified' }] }, ui),
    /--probe/,
  );
  const help = spawnSync(process.execPath, [join(root, 'npm/cli.mjs'), 'doctor', '--help'], {
    encoding: 'utf8',
  });
  assert.equal(help.status, 0);
  assert.match(help.stdout, /--human.*JSON[\s\S]*--probe/);
});

test('only a measured outdated npm copy gets an update recommendation, and failed refresh clears it', async () => {
  let queries = 0;
  const request = async () => ({
    ok: ++queries === 1,
    json: async () => ({ name: '@openai/codex', version: '1.1.0' }),
  });
  const executable = join(
    process.env.PATH.split(process.platform === 'win32' ? ';' : ':').find(x => isAbsolute(x)),
    'codex',
  );
  for (const method of ['native', 'npm']) {
    queries = 0;
    const run = fixSession(method === 'npm' ? ['v', 'y', 'l', 'l', ''] : ['l', 'v', 'y'], {
      launch: { method, executable, resolved: executable },
      request,
    });
    await run.done;
    const output = run.output.join('\n');
    assert.equal(output.includes('↑ npm update available'), method === 'npm');
    assert.doesNotMatch(output.split('No version assumed.').at(-1), /↑ npm update available/);
    assert.doesNotMatch(output, /No repair required/);
    assert.ok(!run.calls.some(([op]) => op === 'update' || op === 'plan'));
  }
});

for (const [agent, pkg] of [['codex', '@openai/codex'], ['claude-code', '@anthropic-ai/claude-code']]) {
  test(agent + ' copies only on request and falls back to complete JSON', async () => {
    const report = {
      provider: agent === 'codex' ? 'Codex' : 'Claude Code',
      probed: true,
      launchers: [{ selected: true, path: '~/测试/bin/' + agent, version: '1.2.0' }],
    };
    for (const key of ['', 'v', 'c', 'C']) {
      const lines = [], copied = [];
      await offerReport(report, {
        ask: async () => key,
        print: line => lines.push(line),
        ui: palette({}),
        copy: json => { copied.push(json); return key === 'C'; },
      });
      const json = JSON.stringify(report);
      assert.deepEqual(copied, key.toLowerCase() === 'c' ? [json] : []);
      assert.equal(lines.includes(json), key === 'v' || key === 'c');
      assert.equal(lines.join(' ').includes('✓ Copied'), key === 'C');
    }
    for (const args of [[], [agent, '--human'], [agent, '--probe', '--probe']]) {
      const invalid = spawnSync(process.execPath, [join(root, 'npm/cli.mjs'), 'doctor', ...args, '--interactive'],
        { encoding: 'utf8', timeout: 5000 });
      assert.equal(invalid.status, 2, invalid.stderr);
    }
  });

  const command = agent === 'codex' ? 'codex' : 'claude';
  const executable = join(process.env.PATH.split(process.platform === 'win32' ? ';' : ':').find(isAbsolute), command);
  const local = { agent, launch: { executable, resolved: executable } };
  const npmInstall = { agent, launch: { ...local.launch, method: 'npm' }, plan: { method: 'npm' } };

  test(agent + ' shows the measured path and version without a menu in healthy human reports', () => {
    const selected = { selected: true, version: '1.1.0', path: executable };
    const report = { provider: agent === 'codex' ? 'Codex' : 'Claude Code',
      probed: true, launchers: [selected], findings: [] };
    const text = summary(report, palette({}));
    assert.ok(text.includes(executable));
    assert.match(text, /✓ 1\.1\.0/);
    assert.equal(text.split('\n').length, 2);
    const other = { version: '1.1.0', path: '/other' };
    const multiple = summary({ ...report, launchers: [other, selected] }, palette({}));
    assert.ok(multiple.includes(executable));
    assert.match(multiple, /\+ 1 other launcher/);
    assert.doesNotMatch(multiple, /\/other|Next|PATH/);
  });

  test(agent + ' binds one visible version check to one consent and exits immediately', async () => {
    const answers = ['Y', 'p'];
    const run = fixSession(answers, local);
    await run.done;
    assert.deepEqual(answers, ['p']);
    assert.equal(run.prompts.length, 1);
    assert.match(run.prompts[0], /Trust.*version.*\[y\/N\]/);
    const text = run.output.join('\n');
    assert.ok(text.includes(executable));
    assert.match(text, /0\.9\.0[\s\S]*✓ Version checked/);
    assert.doesNotMatch(text, /1 Check|Recommended|Review PATH|Finish/);
    assert.equal(run.calls.filter(([op]) => op === 'inspect').length, 1);
    assert.equal(run.calls.filter(([op]) => op === 'discover').length, 2);
    assert.ok(!run.calls.some(([op]) => op === 'plan' || op === 'update'));
    for (const answers of [[''], ['n'], ['d', 'y', ''], ['m', '', '']]) {
      const declined = fixSession(answers, local);
      await declined.done;
      assert.ok(!declined.calls.some(([op]) => op === 'inspect'));
    }
  });

  test(agent + ' leaves additional launchers behind details and never blindly probes them', async () => {
    const other = join(dirname(executable), 'other');
    for (const expand of [false, true]) {
      const output = [], prompts = [];
      const answers = expand ? ['d', 'v', 'n', ''] : [''];
      await guide(agent, {
        print: line => output.push(line),
        ask: async question => { prompts.push(question); return answers.shift() ?? ''; },
        invoke: async (op, provider, options) => {
          assert.equal(provider, agent);
          assert.ok(['discover', 'resolve'].includes(op));
          const launch = file => ({ executable: file, resolved: file, method: 'native' });
          const value = op === 'discover'
            ? { candidates: [other, executable].map(file => ({ launch: launch(file), probe: { status: 'not_requested' } })) }
            : { ...launch(options.rememberedLauncher ?? executable), probe_key: options.rememberedLauncher };
          return { kind: 'response', ok: true, value };
        },
      });
      assert.match(prompts[0], /\[Enter\] Finish.*\[d\] Details/);
      const text = output.join('\n');
      assert.ok(text.includes(executable));
      assert.match(text, /1 other launcher/);
      assert.equal(text.includes(other), expand);
      if (expand) assert.ok(prompts.some(line => line.includes('Run these launchers')));
    }
  });

  test(agent + ' shows PATH once and exits even if p is repeated', async () => {
    for (const prefix of [[], ['d'], ['m']]) {
      const answers = [...prefix, 'p', 'p'];
      const run = fixSession(answers, local);
      await run.done;
      const check = process.platform === 'win32' ? 'Get-Command ' + command + ' -All' : 'type -a ' + command;
      const text = run.output.join('\n');
      assert.equal(text.split(check).length - 1, 1);
      assert.ok(text.includes('Compare the first result with ' + executable));
      assert.deepEqual(answers, ['p']);
      assert.ok(!run.calls.some(([op]) => op === 'inspect' || op === 'update'));
    }
  });

  test(agent + ' finishes at or above the npm goal without another question', async () => {
    for (const version of ['1.2.0', '1.3.0']) {
      const run = fixSession(['y'], { ...npmInstall, version, npmTarget: '1.2.0' });
      await run.done;
      assert.match(run.output.join('\n'), /Update goal reached.*Target 1\.2\.0/);
      assert.equal(run.prompts.length, 1);
      assert.ok(!run.calls.some(([op]) => op === 'plan' || op === 'update'));
    }
  });

  test(agent + ' separates the npm lookup, update preview and binding confirmation', async () => {
    for (const [answers, online, preview, updated] of [
      [['y', 'n'], false, false, false],
      [['y', 'y', ''], true, false, false],
      [['y', 'y', 'y', 'y'], true, true, false],
      [['y', 'y', 'y', 'UPDATE'], true, true, true],
    ]) {
      let queries = 0;
      const run = fixSession([...answers], {
        ...npmInstall, request: async () => {
          queries++;
          return Response.json({ name: pkg, version: '1.0.0' });
        },
      });
      await run.done;
      assert.equal(queries, Number(online));
      assert.equal(run.calls.filter(([op]) => op === 'plan').length, Number(preview));
      assert.equal(run.calls.filter(([op]) => op === 'update').length, Number(updated));
      assert.match(run.prompts[1], /online/);
      if (online) assert.match(run.prompts[2], /Review update/);
      if (preview) assert.match(run.prompts[3], /Type UPDATE/);
      if (updated) {
        assert.equal(run.prompts.length, 4);
        assert.match(run.output.join('\n'), /Verified update.*0\.9\.0 → 1\.0\.0\nOpen a new terminal/);
      }
    }
  });

  test(agent + ' reports the advertised npm goal and requires a fresh preview and UPDATE for a retry', async () => {
    const npm = { agent, launch: { method: 'npm' }, plan: { method: 'npm' } };
    for (const online of [true, false]) {
      const session = fixSession([...(online ? ['l'] : []), 'u', 'UPDATE', 'u', ''], {
        ...npm,
        npmTarget: online ? undefined : '1.1.0',
        request: async () => Response.json({ name: pkg, version: '1.1.0' }),
      });
      await session.done;
      const log = session.output.join('\n');
      assert.match(log, /Update incomplete\s+Current +1\.0\.0 +Target +1\.1\.0/);
      assert.doesNotMatch(log, /Verified/);
      assert.equal(session.calls.filter(([op]) => op === 'plan').length, 2);
      assert.equal(session.calls.filter(([op]) => op === 'update').length, 1);
    }
    for (const [version, message] of [
      ['1.1.0', /Verified update/], ['1.2.0', /Verified update/],
      ['1.2.0-beta', /Update incomplete/], ['0.9.0', /Update incomplete/],
    ]) {
      const session = fixSession(['u', 'UPDATE', ''], { ...npm, npmTarget: '1.1.0', after: { version } });
      await session.done;
      assert.match(session.output.join('\n'), message);
    }
    const wrongMethod = fixSession(['u', 'UPDATE'], { agent, npmTarget: '1.1.0' });
    await wrongMethod.done;
    assert.ok(!wrongMethod.calls.some(([op]) => op === 'plan' || op === 'update'));
    await assert.rejects(fixSession([], { ...npm, npmTarget: '1.1.0;echo' }).done, /Usage/);
  });
}

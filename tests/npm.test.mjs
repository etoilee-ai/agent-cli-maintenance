import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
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
  assert.deepEqual(references(chinese), references(english));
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
  for (const file of ['cli.mjs', 'index.mjs']) copyFileSync(join(root, 'npm', file), join(directory, 'npm', file));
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

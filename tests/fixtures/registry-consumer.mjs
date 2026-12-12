import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { executablePath } from '@etoilee-ai/agent-cli-maintenance';
import { run, TransportError } from '@etoilee-ai/agent-cli-maintenance/client';

const binary = executablePath();
const version = spawnSync(binary, ['--version'], { encoding: 'utf8', timeout: 10000 });
assert.ifError(version.error);
assert.equal(version.status, 0, version.stdout + version.stderr);
const metadata = JSON.parse(version.stdout);
assert.equal(metadata.name, 'agent-cli-maintenance');
assert.equal(metadata.version, process.argv[2]);
assert.equal(metadata.protocol_version, 2);
// Run through the public selector to catch a mislabeled or translated executable.
for (const agent of ['codex', 'claude-code']) {
  const caps = await run('capabilities', agent);
  assert.equal(caps.ok, true);
  assert.equal(caps.value.bundled, true);
  assert.equal(caps.value.os, process.platform === 'darwin' ? 'macos' : 'windows');
  assert.equal(caps.value.arch, process.arch === 'arm64' ? 'aarch64' : 'x86_64');
  assert.ok(caps.value.operations.includes('install'));
}
const home = mkdtempSync(join(tmpdir(), 'maintenance-consumer-'));
try {
  const cli = join(home, process.platform === 'win32' ? 'codex.cmd' : 'codex');
  writeFileSync(cli, process.platform === 'win32' ? '@echo off\r\necho codex-cli 0.1.0\r\n' : '#!/bin/sh\necho codex-cli 0.1.0\n');
  if (process.platform !== 'win32') chmodSync(cli, 0o755);
  const env = { HOME: home, USERPROFILE: home, AGENT_CLI_CODEX_PATH: cli };
  for (const key of ['SYSTEMROOT', 'SystemRoot', 'WINDIR', 'COMSPEC']) if (process.env[key]) env[key] = process.env[key];
  const inspected = await run('inspect', 'codex', { env });
  assert.equal(inspected.kind, 'response');
  assert.equal(inspected.ok, true);
  assert.equal(inspected.value.version, '0.1.0');
  const verified = await run('verify', 'codex', { env, minimum: '1.0.0' });
  assert.equal(verified.kind, 'response');
  assert.equal(verified.ok, false);
  assert.equal(verified.value.meets_minimum, false);
  await assert.rejects(run('inspect', 'codex', { env, signal: AbortSignal.abort() }), TransportError);
  await assert.rejects(run('plan', 'codex', { env, minimum: '1.0.0' }), TypeError);
  const error = await run('inspect', 'unknown', { env });
  assert.equal(error.kind, 'error');
  assert.equal(error.error.category, 'invalid_input');
} finally {
  rmSync(home, { recursive: true, force: true });
}
console.log('independent npm client consumer passed');

import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { promisify } from 'node:util';
import test from 'node:test';

test('native desktop window inspects a fixture and waits for cleanup on close', async t => {
  const home = mkdtempSync(join(tmpdir(), 'maintenance-window-'));
  t.after(() => rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const cli = join(home, `codex${suffix}`);
  execFileSync('rustc', ['--edition=2024', '--crate-name', 'window_fixture', 'tests/fixtures/cli.rs', '-o', cli]);
  const env = { HOME: home, USERPROFILE: home, AGENT_CLI_CODEX_PATH: cli,
    MAINTENANCE_FIXTURE_AGENT: 'codex', LOCALAPPDATA: join(home, 'state'), XDG_STATE_HOME: join(home, 'state') };
  for (const key of ['PATH', 'SystemRoot', 'SYSTEMROOT', 'WINDIR', 'TEMP', 'TMP', 'DISPLAY', 'XAUTHORITY', 'XDG_RUNTIME_DIR']) if (process.env[key]) env[key] = process.env[key];
  const executable = resolve('examples/desktop/target/debug', `maintenance-desktop-example${suffix}`);
  const result = await promisify(execFile)(executable, ['--smoke-test'], { env, timeout: 30000 });
  assert.match(result.stdout, /desktop window and cleanup passed/);
});

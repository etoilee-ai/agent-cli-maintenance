import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, realpathSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve, toNamespacedPath } from 'node:path';

export function run(program, args, options = {}) {
  const { expectedStatus = 0, ...rest } = options;
  const result = spawnSync(program, args, { encoding: 'utf8', timeout: 600_000, maxBuffer: 5 * 1024 * 1024, ...rest });
  if (result.error) throw result.error;
  assert.equal(result.status, expectedStatus,
    `${program} failed (${result.status ?? result.signal})\n${result.stdout?.slice(-8000)}\n${result.stderr?.slice(-8000)}`);
  return result;
}

// Execute npm through Node instead of a Windows command shell, preserving literal arguments.
export function npmCli(node = process.execPath) {
  const directory = dirname(node);
  const paths = [process.env.npm_execpath, join(directory, 'node_modules/npm/bin/npm-cli.js'), resolve(directory, '../lib/node_modules/npm/bin/npm-cli.js')].filter(Boolean);
  const found = paths.find(existsSync);
  assert.ok(found, 'Cannot locate the npm CLI next to Node.js');
  return found;
}

export function ownedPath(path, home) {
  // Rust canonical paths on Windows use \\?\ while Node may preserve ordinary
  // drive paths. Compare the same namespace after resolving all aliases.
  const child = relative(toNamespacedPath(realpathSync.native(home)), toNamespacedPath(realpathSync.native(path)));
  assert.ok(child && child !== '..' && !child.startsWith('..' + (process.platform === 'win32' ? '\\' : '/')) && !isAbsolute(child),
    `CLI selection escaped the isolated home: ${path}`);
}

export function isolatedEnv(home, base = process.env) {
  const allowed = new Set(['PATH', 'OS', 'SYSTEMROOT', 'SYSTEMDRIVE', 'WINDIR', 'COMSPEC', 'PATHEXT',
    'PROGRAMFILES', 'PROGRAMFILES(X86)', 'PROGRAMW6432', 'LANG', 'LC_ALL', 'HTTPS_PROXY', 'HTTP_PROXY', 'NO_PROXY']);
  const env = {};
  for (const [key, value] of Object.entries(base)) if (allowed.has(key.toUpperCase())) env[key.toUpperCase()] = value;
  const temp = join(home, 'tmp');
  mkdirSync(temp, { recursive: true });
  Object.assign(env, { HOME: home, USERPROFILE: home, LOCALAPPDATA: join(home, 'AppData/Local'),
    APPDATA: join(home, 'AppData/Roaming'), TMPDIR: temp, TMP: temp, TEMP: temp,
    CODEX_HOME: join(home, '.codex'), CLAUDE_CONFIG_DIR: join(home, '.claude'), CI: '1' });
  return env;
}

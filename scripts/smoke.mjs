// Runs in a new directory containing only this test and an installed candidate tarball.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { basename, delimiter, dirname, join, resolve, toNamespacedPath } from 'node:path';
import { executablePath } from '@etoilee-ai/agent-cli-maintenance';

const [prefix, scratch] = process.argv.slice(2);
const windows = process.platform === 'win32';
const search = windows ? prefix : join(prefix, 'bin');
const selected = windows ? join(prefix, 'node_modules/@anthropic-ai/claude-code/bin/claude.exe') : join(search, 'claude');
const env = { ...process.env };
for (const key of Object.keys(env)) if (key.toUpperCase() === 'PATH') delete env[key];
env.PATH = search + delimiter + process.env.PATH;
env.CLAUDE_CONFIG_DIR = join(scratch, 'claude-profile');
const normal = (path) => windows ? toNamespacedPath(resolve(path)).toLowerCase() : resolve(path);
function run(operation, args = [], status = 0) {
  const result = spawnSync(executablePath(), [operation, 'claude-code', ...args], {
    env, encoding: 'utf8', timeout: 300_000,
  });
  if (result.error) throw result.error;
  assert.equal(result.status, status, result.stdout + result.stderr);
  return JSON.parse(result.stdout);
}
const before = run('inspect');
assert.equal(before.version, '2.1.330');
assert.equal(normal(before.executable), normal(selected));
const plan = run('plan');
assert.equal(plan.plan.automatic, true);
assert.equal(plan.plan.commands[0].method, 'npm');
assert.equal(normal(plan.args[3]), normal(prefix));
const shadow = join(scratch, 'pinned', windows ? 'claude.exe' : 'claude');
mkdirSync(dirname(shadow), { recursive: true });
copyFileSync(before.resolved, shadow);
const min = ['--minimum', '2.1.331'];
const update = run('update', ['--expect-target', plan.target_key, ...min]);
assert.equal(update.after.meets_minimum, true);
assert.equal(normal(update.after.installation.executable), normal(selected));
assert.deepEqual(run('verify', min), update.after);
env.PATH = dirname(shadow) + delimiter + env.PATH;
const stale = run('verify', min, 1);
assert.equal(stale.meets_minimum, false);
assert.equal(normal(stale.installation.executable), normal(shadow));
assert.equal(run('update', [], 1).error, 'manual_required');
console.log(JSON.stringify({ before: before.version, after: update.after.installation.version, manual: basename(shadow) }));

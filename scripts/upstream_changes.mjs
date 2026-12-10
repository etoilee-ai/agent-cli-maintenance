import assert from 'node:assert/strict';
import { appendFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { run } from './process.mjs';

export function needsUpstream(paths) {
  return paths.some(path => /^(src\/|crates\/|examples\/|Cargo\.(toml|lock)$|rust-toolchain\.toml$|scripts\/(upstream_compat|upstream_changes|http|process)\.mjs$|tests\/release-tools\.test\.mjs$|\.github\/workflows\/upstream-compatibility\.yml$)/.test(path));
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let needed = true;
  if (process.env.GITHUB_EVENT_NAME === 'pull_request') {
    const { BASE_SHA: base, HEAD_SHA: head } = process.env;
    for (const sha of [base, head]) assert.match(sha ?? '', /^[a-f0-9]{40}([a-f0-9]{24})?$/);
    // NUL delimiters preserve paths with spaces/newlines; disabling rename detection also
    // catches source files renamed out of a relevant directory.
    const paths = run('git', ['diff', '--name-only', '--no-renames', '-z', base, head]).stdout.split('\0').filter(Boolean);
    needed = needsUpstream(paths);
  }
  assert.ok(process.env.GITHUB_OUTPUT, 'Missing GitHub Actions output file');
  appendFileSync(process.env.GITHUB_OUTPUT, `run=${needed}\n`);
  console.log(needed ? 'Real upstream compatibility is required' : 'No upstream-relevant changes');
}

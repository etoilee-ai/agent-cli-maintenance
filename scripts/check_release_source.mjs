import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { run } from './process.mjs';

export function mergedRelease({ version, refName, sha, cwd = process.cwd(), main = 'origin/main', execute = run }) {
  assert.match(version, /^\d+\.\d+\.\d+$/);
  assert.equal(refName, 'v' + version, 'Release tag must match the package version');
  assert.match(sha, /^[a-f0-9]{40}([a-f0-9]{24})?$/);
  try { execute('git', ['merge-base', '--is-ancestor', sha, main], { cwd }); }
  catch (error) { throw new Error('Release commit must already be merged into main', { cause: error }); }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  mergedRelease({ version: JSON.parse(readFileSync('package.json')).version,
    refName: process.env.GITHUB_REF_NAME, sha: process.env.GITHUB_SHA });
}

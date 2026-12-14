import assert from 'node:assert/strict';
import { appendFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { run } from './process.mjs';

function affectsRuntime(paths) {
  // Keep all execution/contract changes conservative, but ordinary examples and tests
  // do not alter the binary or the real-upstream driver.
  return paths.some(path => /^(src\/|crates\/|examples\/upstream_manifest\.rs$|Cargo\.(toml|lock)$|rust-toolchain\.toml$|scripts\/(upstream_compat|upstream_changes|http|process)\.mjs$|\.github\/workflows\/upstream-compatibility\.yml$)/.test(path));
}

export function needsUpstream(paths) {
  return affectsRuntime(paths) || paths.includes('tests/transfer_probe.py') || paths.includes('scripts/upstream_apps.py')
    || paths.some(path => path === 'Package.swift' || path.startsWith('Sources/AgentCLIDiscovery/')
      || path.startsWith('Tests/AgentCLIDiscoveryTests/'));
}

export function needsInstalledUpgrade(paths) {
  return affectsRuntime(paths) || paths.some(path => /^(npm\/(?!examples\/)|package(-lock)?\.json$|scripts\/(smoke|pack|verify_release)\.mjs$|\.github\/workflows\/release\.yml$)/.test(path));
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  let needed = true;
  let installed = true;
  if (process.env.GITHUB_EVENT_NAME === 'pull_request') {
    const { BASE_SHA: base, HEAD_SHA: head } = process.env;
    for (const sha of [base, head]) assert.match(sha ?? '', /^[a-f0-9]{40}([a-f0-9]{24})?$/);
    // NUL delimiters preserve paths with spaces/newlines; disabling rename detection also
    // catches source files renamed out of a relevant directory.
    // Compare from the merge base: unrelated commits added to main are not PR changes.
    const paths = run('git', ['diff', '--name-only', '--no-renames', '-z', `${base}...${head}`]).stdout.split('\0').filter(Boolean);
    needed = needsUpstream(paths);
    installed = needsInstalledUpgrade(paths);
  }
  assert.ok(process.env.GITHUB_OUTPUT, 'Missing GitHub Actions output file');
  appendFileSync(process.env.GITHUB_OUTPUT, `run=${needed}\n`);
  appendFileSync(process.env.GITHUB_OUTPUT, `installed=${installed}\n`);
  console.log(needed ? 'Real upstream compatibility is required' : 'No upstream-relevant changes');
  console.log(installed ? 'Real installed-package upgrade is required' : 'Fixture-based installed-package checks are sufficient');
}

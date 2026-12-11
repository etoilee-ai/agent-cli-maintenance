import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { bytes, NotPublished, waitForPublication } from './http.mjs';
import { isolatedEnv, npmCli, run } from './process.mjs';

const npmName = '@etoilee-ai/agent-cli-maintenance';
const crates = ['agent-cli-contract', 'agent-cli-maintenance'];
const digest = (algorithm, content, encoding = 'hex') => createHash(algorithm).update(content).digest(encoding);

export function candidates(directory, version) {
  assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
  const tarballs = readdirSync(directory).filter(name => name.endsWith('.tgz'));
  assert.equal(tarballs.length, 1, 'Expected exactly one tested npm candidate');
  const files = [tarballs[0], ...crates.map(name => `${name}-${version}.crate`)];
  return files.map(file => ({ file, content: readFileSync(join(directory, file)) }));
}

export async function registryArtifacts(directory, version, { fetcher = fetch } = {}) {
  const files = candidates(directory, version);
  const npm = files[0];
  const metadata = JSON.parse(await bytes(`https://registry.npmjs.org/${encodeURIComponent(npmName)}/${version}`, { fetcher, limit: 1024 * 1024 }));
  assert.equal(metadata.name, npmName);
  assert.equal(metadata.version, version);
  assert.ok(metadata.dist && typeof metadata.dist.integrity === 'string' && typeof metadata.dist.tarball === 'string', 'Invalid npm distribution metadata');
  const expectedIntegrity = 'sha512-' + digest('sha512', npm.content, 'base64');
  assert.equal(metadata.dist.integrity, expectedIntegrity, 'Published npm bytes differ from the tested candidate');
  assert.match(metadata.dist.tarball, /^https:\/\/registry\.npmjs\.org\//, 'Unexpected npm tarball origin');
  const url = new URL(metadata.dist.tarball);
  assert.equal(url.origin, 'https://registry.npmjs.org', 'Unexpected npm tarball origin');
  assert.equal(digest('sha512', await bytes(url.href, { fetcher }), 'base64'), expectedIntegrity.slice(7));
  for (const [index, name] of crates.entries()) {
    const file = files[index + 1];
    const records = (await bytes(`https://index.crates.io/ag/en/${name}`, { fetcher, limit: 4 * 1024 * 1024 }))
      .toString().trim().split('\n').filter(Boolean).map(line => JSON.parse(line));
    const record = records.find(record => record.vers === version);
    if (!record) throw new NotPublished(`${name} ${version} is not indexed yet`);
    assert.equal(record.yanked, false, 'Published crate is yanked');
    const checksum = digest('sha256', file.content);
    assert.equal(record.cksum, checksum, `Published ${name} differs from the tested candidate`);
    assert.equal(digest('sha256', await bytes(`https://static.crates.io/crates/${name}/${name}-${version}.crate`, { fetcher })), checksum);
  }
  return { version, npm_integrity: expectedIntegrity,
    artifacts: Object.fromEntries(files.map(file => [file.file, digest('sha256', file.content)])) };
}

export function consumerFiles(version) {
  assert.match(version, /^\d+\.\d+\.\d+$/);
  return {
    cargo: `[package]\nname = "published-maintenance-consumer"\nversion = "0.0.0"\nedition = "2024"\n\n[dependencies]\nagent-cli-contract = "=${version}"\nagent-cli-maintenance = "=${version}"\ntokio = { version = "1.54", features = ["rt", "sync"] }\ntempfile = "3"\n`,
    rust: readFileSync(new URL('../examples/registry_consumer.rs', import.meta.url), 'utf8'),
    node: readFileSync(new URL('../tests/fixtures/registry-consumer.mjs', import.meta.url), 'utf8'),
    types: readFileSync(new URL('../tests/client-types.ts', import.meta.url), 'utf8'),
  };
}

export function checkNpmConsumer(directory, version, { execute = run, env = process.env } = {}) {
  const path = join(directory, 'check-published-consumer.mjs');
  writeFileSync(path, consumerFiles(version).node);
  execute(process.execPath, [path, version], { cwd: directory, env });
  const types = join(directory, 'check-client-types.mts');
  writeFileSync(types, consumerFiles(version).types);
  execute(process.execPath, [join(directory, 'node_modules/typescript/bin/tsc'), '--noEmit', '--strict', '--module', 'NodeNext', '--target', 'ES2022', types], { cwd: directory, env });
}

export function consumeRegistries(version, { execute = run, scratch, toolchain, npmPath, candidateDirectory } = {}) {
  const directory = scratch ?? mkdtempSync(join(tmpdir(), 'maintenance-published-'));
  const files = consumerFiles(version);
  const pinned = toolchain ?? readFileSync(new URL('../rust-toolchain.toml', import.meta.url), 'utf8').match(/^channel\s*=\s*"([^"]+)"/m)?.[1];
  assert.match(pinned ?? '', /^\d+\.\d+\.\d+$/, 'Expected a pinned Rust toolchain');
  mkdirSync(join(directory, 'src'), { recursive: true });
  const env = isolatedEnv(directory);
  // A fresh Cargo home avoids workspace patches or credentials influencing registry resolution.
  env.CARGO_HOME = join(directory, 'cargo-home');
  if (process.env.RUSTUP_HOME) env.RUSTUP_HOME = process.env.RUSTUP_HOME;
  else if (process.env.HOME || process.env.USERPROFILE) env.RUSTUP_HOME = join(process.env.HOME || process.env.USERPROFILE, '.rustup');
  const npmConfig = join(directory, 'empty.npmrc');
  writeFileSync(npmConfig, '');
  env.NPM_CONFIG_USERCONFIG = npmConfig;
  env.NPM_CONFIG_CACHE = join(directory, 'npm-cache');
  writeFileSync(join(directory, 'package.json'), JSON.stringify({ name: 'published-maintenance-consumer', version: '0.0.0', private: true, type: 'module' }));
  let cargo = files.cargo;
  let npmSource = `${npmName}@${version}`;
  if (candidateDirectory) {
    const archives = candidates(resolve(candidateDirectory), version);
    const extracted = join(directory, 'candidate-crates');
    mkdirSync(extracted, { recursive: true });
    for (const archive of archives.slice(1)) execute('tar', ['-xf', join(resolve(candidateDirectory), archive.file), '-C', extracted], { cwd: directory, env });
    cargo += '\n[patch.crates-io]\n' + crates.map(name => `${name} = { path = ${JSON.stringify(join(extracted, `${name}-${version}`))} }`).join('\n') + '\n';
    npmSource = join(resolve(candidateDirectory), archives[0].file);
  }
  writeFileSync(join(directory, 'Cargo.toml'), cargo);
  writeFileSync(join(directory, 'src/main.rs'), files.rust);
  try {
    execute(process.execPath, [npmPath ?? npmCli(), 'install', '--ignore-scripts', '--no-audit', '--no-fund', '--registry=https://registry.npmjs.org/', npmSource, 'typescript@5.9.3'], { cwd: directory, env });
    checkNpmConsumer(directory, version, { execute, env });
    execute('cargo', [`+${pinned}`, 'generate-lockfile', '--manifest-path', join(directory, 'Cargo.toml')], { cwd: directory, env });
    execute('cargo', [`+${pinned}`, 'run', '--quiet', '--locked', '--manifest-path', join(directory, 'Cargo.toml')], { cwd: directory, env });
  } finally { if (!scratch) rmSync(directory, { recursive: true, force: true }); }
}

async function main(args) {
  if (args[0] === '--candidate-consumer') {
    const [, directory, version] = args;
    assert.ok(directory && version, 'Usage: verify_release.mjs --candidate-consumer DIRECTORY VERSION');
    consumeRegistries(version, { candidateDirectory: resolve(directory) });
    return;
  }
  if (args[0] === '--npm-consumer') {
    const [, directory, version] = args;
    assert.ok(directory && version, 'Usage: verify_release.mjs --npm-consumer DIRECTORY VERSION');
    const root = resolve(directory);
    checkNpmConsumer(root, version, { env: isolatedEnv(join(root, 'consumer-home')) });
    return;
  }
  const [directory, version] = args;
  assert.ok(directory && version, 'Usage: verify_release.mjs CANDIDATE_DIRECTORY VERSION');
  const verified = await waitForPublication(() => registryArtifacts(resolve(directory), version));
  consumeRegistries(version);
  const report = { ...verified, platform: process.platform, architecture: process.arch, consumers: ['npm', 'crates.io'] };
  const output = join(dirname(resolve(directory)), `release-verification-${process.platform}-${process.arch}.json`);
  writeFileSync(output, JSON.stringify(report, null, 2) + '\n');
  console.log(JSON.stringify(report, null, 2));
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) await main(process.argv.slice(2));

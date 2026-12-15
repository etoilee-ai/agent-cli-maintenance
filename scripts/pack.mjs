// Only pack a complete, correctly labeled release.
import assert from 'node:assert/strict';
import { chmodSync, readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';

const { name, version, bin } = createRequire(import.meta.url)('../package.json');
assert.equal(name, '@etoilee-ai/agent-cli-maintenance');
assert.deepEqual(bin, { 'agent-cli-maintenance': './npm/cli.mjs' });
assert.match(version, /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/);
const { packages } = JSON.parse(execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1']));
for (const name of ['agent-cli-contract', 'agent-cli-maintenance']) {
  assert.equal(packages.find((p) => p.name === name).version, version);
}
const maintenance = packages.find((p) => p.name === 'agent-cli-maintenance');
assert.deepEqual(maintenance.targets.filter(target => target.kind.includes('bin')).map(target => target.name),
  ['agent-cli-maintenance']);
assert.equal(maintenance.dependencies.find((d) => d.name === 'agent-cli-contract').req, '^' + version,
  'The published maintenance crate must require the matching contract release');
if (process.env.GITHUB_REF_TYPE === 'tag') assert.equal(process.env.GITHUB_REF_NAME, 'v' + version);

const macs = new Map([
  ['native/darwin-arm64/agent-cli-maintenance', 0x0100000c], // CPU_TYPE_ARM64
  ['native/darwin-x64/agent-cli-maintenance', 0x01000007], // CPU_TYPE_X86_64
]);
const win = 'native/win32-x64/agent-cli-maintenance.exe';
for (const [path, cpu] of macs) {
  const macho = readFileSync(path);
  assert.equal(macho.readUInt32LE(0), 0xfeedfacf, `Expected thin 64-bit Mach-O at ${path}`);
  assert.equal(macho.readUInt32LE(4), cpu, `Wrong CPU type at ${path}`);
  chmodSync(path, 0o755); // Artifact downloads do not preserve Unix modes.
}
const pe = readFileSync(win);
assert.equal(pe.subarray(0, 2).toString(), 'MZ');
const header = pe.readUInt32LE(0x3c);
assert.equal(pe.readUInt32LE(header), 0x4550);
assert.equal(pe.readUInt16LE(header + 4), 0x8664);
const [packed] = JSON.parse(execFileSync('npm', ['pack', '--ignore-scripts', '--json']));
assert.deepEqual(packed.files.map((item) => item.path).sort(),
  ['package.json', 'LICENSE', 'README.md', 'README.zh-CN.md', 'CONTRIBUTING.md', 'SECURITY.md', 'CHANGELOG.md',
    'docs/rust.md', 'docs/node.md', 'docs/protocol.md', 'docs/design.md', 'docs/releasing.md', 'docs/examples.md',
    'npm/examples/maintenance.mjs',
    'npm/cli.mjs', 'npm/terminal.mjs', 'npm/fix.mjs', 'npm/index.mjs', 'npm/index.d.ts', 'npm/client.mjs', 'npm/client.d.ts', 'npm/protocol.d.ts', 'npm/protocol.schema.json', ...macs.keys(), win].sort());
for (const file of packed.files) {
  if (macs.has(file.path)) assert.equal(file.mode & 0o111, 0o111, `Missing execute bits on ${file.path}`);
}
console.log(packed.filename, packed.integrity);

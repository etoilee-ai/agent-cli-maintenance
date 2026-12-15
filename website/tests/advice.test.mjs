import test from 'node:test';
import assert from 'node:assert/strict';
import { advice, comparison, supportsFix } from '../src/advice.ts';

const local = { selected: true, path: '~/.local/bin/codex', method: 'native', version: '1.0.0' };
const npm = { ...local, selected: false, path: '~/npm/bin/codex', method: 'npm', version: '1.1.0' };
const app = { selected: false, owner: 'ChatGPT', desktop: {}, version: '1.2.0-alpha.3' };
const report = (launchers, extra) => ({
  provider: 'Codex',
  os: 'macos',
  arch: 'aarch64',
  probed: true,
  automatic_update: true,
  findings: [],
  launchers,
  ...extra,
});
const commands = (result) => result.steps.map((s) => s.command).filter(Boolean);

test('production checkers switch from plan to fix at 0.6.1 for both providers', () => {
  for (const version of ['0.5.9', '0.6.0', '0.6.1-rc.1']) assert.equal(supportsFix(version), false);
  for (const version of ['0.6.1', '0.6.10', '0.7.0', '1.0.0']) assert.equal(supportsFix(version), true);
  for (const [provider, id] of [['Codex', 'codex'], ['Claude Code', 'claude-code']]) {
    for (const [version, action] of [['0.6.0', 'plan'], ['0.6.1', 'fix']]) {
      const tool = 'npx @etoilee-ai/agent-cli-maintenance@' + version;
      const result = advice(report([local, npm], { provider }), tool, supportsFix(version));
      assert.ok(commands(result).includes(tool + ' ' + action + ' ' + id));
    }
  }
});

test('app versions do not trigger cleanup, switches or a false upgrade warning', () => {
  const result = advice(report([local, app, app]), 'tool', false);
  assert.equal(result.status, 'Normal coexistence');
  assert.match(result.steps[0].text, /No cleanup/);
  assert.ok(!result.steps.some((s) => s.title.includes('Switch')));
  const managed = advice(report([{ ...app, selected: true }]), 'tool', true);
  assert.deepEqual(commands(managed), ['type -a codex', 'codex --version']);
  assert.equal(advice(report([local], { probed: false }), 'tool', false).tone, 'neutral');
});

test('unverified, invalid, missing, manual and failed cases do not offer automatic updates', () => {
  const unknown = advice(report([local, { ...app, owner: null }]), 'tool', true);
  assert.deepEqual(commands(unknown), ['type -a codex']);
  assert.equal(unknown.tone, 'bad');
  const manual = advice(report([local], { automatic_update: false }), 'tool', true);
  assert.ok(!commands(manual).some((c) => c.includes('fix')));
  assert.deepEqual(
    commands(advice(report([], { selection_problem: 'invalid_override' }), 'tool', true)),
    ['type -a codex'],
  );
  assert.equal(commands(advice(report([]), 'tool', true))[0], 'tool install-plan codex');
  assert.equal(
    advice(report([local], { findings: [{ code: 'probe_failed' }] }), 'tool', true).tone,
    'bad',
  );
  const broken = report([local, npm, { path: '~/bin/codex', problem: 'broken_launcher' }]);
  const cleanup = advice(broken, 'tool', true).steps.find((step) => step.command === 'tool fix codex');
  assert.match(cleanup.text, /\[c\] first.*\[v\].*trust every launcher.*runs each one.*separate confirmation/);
  for (const extra of [{ path: '/usr/local/bin/codex' }, { method: 'npm' }, { owner: 'ChatGPT' }]) {
    const outside = report([local, { path: '~/bin/codex', problem: 'broken_launcher', ...extra }]);
    assert.ok(!commands(advice(outside, 'tool', true)).includes('tool fix codex'));
  }
  const claude = report(
    [{ ...local, path: '~/bin/claude' }, { path: '~/.local/bin/claude', problem: 'broken_launcher' }],
    { provider: 'Claude Code' },
  );
  assert.ok(commands(advice(claude, 'tool', true)).includes('tool fix claude-code'));
  assert.ok(commands(advice(broken, 'tool', true)).includes('tool fix codex'));
  assert.ok(!commands(advice(broken, 'tool', false)).some((c) => c.includes('fix')));
});

test('fixed command templates, version gating, Windows guidance and competing launchers', () => {
  const data = report([{ ...local, path: ';bad', version: 'bad' }, npm], {
    provider: 'Claude Code',
    os: 'windows',
    findings: [{ code: 'older_selected_version' }],
  });
  const result = advice(data, 'tool', false);
  assert.equal(result.status, 'Older local version selected');
  assert.ok(result.steps.some((step) => step.title.includes('Switch')));
  assert.ok(result.steps.some((step) => step.title.includes('cleanup')));
  assert.equal(commands(result)[0], 'Get-Command claude -All');
  assert.ok(commands(result).includes('tool plan claude-code'));
  assert.doesNotMatch(commands(result).join(' '), /bad| fix /);
  assert.ok(commands(advice(data, 'tool', true)).includes('tool fix claude-code'));
});

test('recheck reports path, count and actual version changes only in matching contexts', () => {
  const first = report([local, npm]);
  assert.match(
    comparison(first, report([{ ...local, version: '1.0.1' }])),
    /Same selected path · 1.0.0 → 1.0.1 · Launchers 2 → 1/,
  );
  assert.match(comparison(first, report([{ ...npm, selected: true }])), /path changed/);
  assert.match(comparison(first, report([])), /No default now/);
  for (const extra of [{ provider: 'Claude Code' }, { os: 'windows' }, { arch: 'x86_64' }])
    assert.equal(comparison(first, report([local], extra)), null);
});

test('shadowed Windows siblings require a pin while a third directory can still be reordered', () => {
  const pin = { code: 'requires_pin', launcher: 1, severity: 'info' };
  const config = { os: 'windows', findings: [pin] };
  const sameDir = advice(report([local, npm], config), 'tool', true);
  assert.match(
    sameDir.steps.find((step) => step.title === 'Use an explicit path').text,
    /AGENT_CLI_CODEX_PATH/,
  );
  assert.ok(!sameDir.steps.some((step) => step.title === 'Switch the default'));
  const third = advice(
    report([local, npm, { ...npm, path: 'C:/another/codex.exe' }], config),
    'tool',
    true,
  );
  assert.ok(third.steps.some((step) => step.title === 'Switch the default'));
});

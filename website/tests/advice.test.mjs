import test from 'node:test';
import assert from 'node:assert/strict';
import { advice, comparison, pathTest, supportsFix, pathChoices, outcome, confirmationSteps } from '../src/advice.ts';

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
  assert.equal(commands(advice(report([]), 'tool', false))[0], 'tool install-plan codex');
  for (const [provider, id] of [['Codex', 'codex'], ['Claude Code', 'claude-code']]) {
    const missing = report([], { provider, selection_problem: 'missing_cli' });
    const result = advice(missing, 'tool', true);
    assert.equal(result.steps[0].command, 'tool fix ' + id);
    assert.match(result.steps[0].text, /\[i\].*trust/);
    assert.ok(!commands(result).some((command) => command.includes('install-plan')));
  }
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
  const updated = comparison(first, report([{ ...local, version: '1.0.1' }]));
  assert.equal(updated.headline, 'Selected version is newer');
  assert.equal(updated.old.version, '1.0.0');
  assert.equal(updated.current.version, '1.0.1');
  assert.equal(updated.detail, 'Same selected path · Launchers 2 → 1');
  assert.match(comparison(first, report([{ ...npm, selected: true }])).detail, /path changed/);
  assert.equal(comparison(first, report([])).headline, 'No default now');
  assert.ok(comparison(first, first).unchanged);
  assert.match(comparison(first, first).note, /updated this path/);
  const lower = comparison(first, report([{ ...local, path: '/another', version: '0.99.0' }]));
  assert.match(lower.headline, /lower/);
  assert.match(lower.detail, /path changed/);
  assert.match(comparison(first, report([{ ...local, version: '2.0.0-beta.2' }])).headline, /changed/);
  const unmeasured = report([{ ...local, version: null, inferred_version: '1.0.0' }], { probed: false });
  assert.match(comparison(first, unmeasured).headline, /unavailable/);
  assert.equal(comparison(unmeasured, unmeasured).unchanged, false);
  const broken = report([local, { problem: 'broken_launcher' }]);
  assert.equal(comparison(broken, first).note, 'Fewer broken launchers reported (1 → 0).');
  assert.equal(comparison(first, broken).note, 'More broken launchers reported (0 → 1).');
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

test('primary action follows the diagnosis and keeps file-only reports away from updates', () => {
  const guide = (rows, options) => advice(report(rows, options), 'tool', true);
  const files = guide([{ ...local, version: null }], { probed: false });
  assert.equal(files.steps[0].probe, true);
  assert.ok(!commands(files).includes('tool fix codex'));
  assert.match(guide([local]).steps[0].title, /No repair/);
  assert.equal(guide([local, npm]).steps[0].command, 'type -a codex');
  const project = guide([{ ...local, path: 'C:\\work\\node_modules\\.bin\\codex.cmd' }, npm], { os: 'windows' });
  assert.equal(project.steps[0].command, 'Get-Command codex -All');
  assert.match(project.steps[0].text, /npx/);
  assert.ok(!commands(project).includes('tool fix codex'));
  const broken = { problem: 'broken_launcher', path: '~/bin/codex' };
  assert.equal(guide([local, broken]).steps[0].title, 'Review broken links');
  const failed = guide([local, broken], { findings: [{ code: 'probe_failed', launcher: 0 }] });
  assert.ok(!commands(failed).includes('tool fix codex'));
});

test('PATH evidence is distinct from successful version checks and absent evidence', () => {
  const missing = report([{ ...local, on_path: false }]);
  const restored = report([{ ...local, on_path: true }]);
  const plan = advice(missing, 'tool', true);
  assert.equal(plan.status, 'Not on PATH');
  assert.deepEqual(commands(plan), ['type -a codex']);
  assert.equal(plan.steps[1].title, 'Review PATH');
  const change = comparison(missing, restored);
  assert.equal(change.headline, 'Now on PATH');
  assert.equal(change.unchanged, false);
  assert.equal(change.note, '');
  assert.equal(outcome(missing, restored), 'restored');
  assert.equal(outcome(restored, missing), null);
  assert.equal(comparison(restored, missing).headline, 'No longer on PATH');
  assert.equal(outcome(report([local]), restored), null);
  assert.equal(
    outcome(missing, report([{ ...local, on_path: true, version: null }], { probed: false })),
    null,
  );
  assert.equal(
    advice(report([{ ...app, selected: true, on_path: false }]), 'tool', true).steps[0].title,
    'Keep app-managed copies',
  );
  assert.equal(
    advice(
      report([{ ...local, on_path: false }], { findings: [{ code: 'requires_pin', launcher: 0 }] }),
      'tool',
      true,
    ).steps.length,
    1,
  );
});

test('guide compares actual measured choices and verifies the requested goal on recheck', () => {
  const from = { ...local, on_path: true };
  const to = { ...npm, on_path: true };
  const first = report([from, to], { findings: [{ code: 'older_selected_version' }] });
  const second = report([
    { ...from, selected: false },
    { ...to, selected: true },
  ]);
  const goal = { action: 'switch', target: to };
  const choices = pathChoices(first);
  assert.equal(choices.from, '~/.local/bin');
  assert.deepEqual(choices.alternatives, [{ row: to, to: '~/npm/bin', newer: true }]);
  assert.equal(outcome(first, second), 'switched');
  assert.equal(outcome(first, second, goal), 'switched');
  assert.equal(outcome(first, first, goal), 'missed');
  for (const diff of [
    { path: '/other/codex' },
    { method: 'native' },
    { version: '1.2.0' },
    { on_path: false },
    { version: null },
  ])
    assert.equal(outcome(first, report([{ ...to, selected: true, ...diff }]), goal), 'missed');
  assert.equal(outcome(first, { ...second, arch: 'x86_64' }, goal), 'mismatch');
  assert.equal(outcome(first, { ...second, provider: 'Claude Code' }, goal), 'mismatch');
  assert.equal(outcome(first, { ...second, findings: [{ code: 'probe_failed' }] }, goal), 'missed');
  const update = { action: 'update', target: from };
  assert.equal(outcome(first, first, update), 'missed');
  assert.equal(outcome(first, second, update), 'missed');
  assert.equal(outcome(first, report([{ ...from, version: '1.2.3' }]), update), 'updated');
  assert.equal(outcome(first, report([{ ...from, version: '1.2.3-rc.1' }]), update), 'missed');
  assert.equal(
    advice({ ...first, automatic_update: false }, 'tool', true).steps.some((s) => s.update),
    false,
  );
});

test('equal versions still require a shell lookup before the final version check', () => {
  const same = { ...npm, version: local.version };
  const data = report([local, same]);
  const checks = (options, restored = false) =>
    confirmationSteps({ ...data, ...options }, local, restored).map((step) => step.command);
  assert.deepEqual(checks({}), ['type -a codex', 'codex --version']);
  assert.deepEqual(checks({ provider: 'Claude Code', os: 'windows' }), [
    'Get-Command claude -All',
    'claude --version',
  ]);
  assert.deepEqual(checks({}, true), ['type -a codex']);
});

test('reordering requires two distinct, trusted, reproducible PATH directories', () => {
  const from = { ...local, on_path: true };
  const to = { ...npm, on_path: true };
  for (const diff of [
    { method: null },
    { version: null },
    { version: '1.0.0\u202e' },
    { on_path: false },
    { on_path: undefined },
    { path: from.path },
    { path: '/Applications/Example.app/Contents/codex' },
    { path: '~/project/node_modules/.bin/codex' },
    { aliases: ['~/alias/bin/codex'] },
    { desktop: {} },
    { owner: 'ChatGPT' },
    { problem: 'missing_runtime' },
  ]) {
    assert.equal(pathChoices(report([from, { ...to, ...diff }])), undefined);
  }
  for (const opts of [
    { probed: false },
    { selection_problem: 'invalid_override' },
    { findings: [{ code: 'desktop_unverified' }] },
    { findings: [{ code: 'requires_pin', launcher: 0 }] },
    { findings: [{ code: 'requires_pin', launcher: 1 }] },
  ])
    assert.equal(pathChoices(report([from, to], opts)), undefined);
  const windows = report(
    [
      { ...from, path: 'C:/Native/codex.exe' },
      { ...to, path: 'C:/npm/codex.cmd' },
    ],
    { os: 'windows' },
  );
  assert.equal(pathChoices(windows).alternatives[0].to, 'C:\\npm');
  windows.launchers[1].path = 'c:/native/codex.cmd';
  assert.equal(pathChoices(windows), undefined);
});

for (const [provider, cmd] of [['Codex','codex'], ['Claude Code','claude']]) {
  test(provider + ' offers temporary PATH tests only from fixed directory templates', () => {
    function check(path, os = 'macos', extra = {}) {
      const row = {...local, path, on_path:false, ...extra};
      return pathTest(report([row], {os,provider}), row)?.command;
    }
    assert.equal(check('~/.local/bin/' + cmd), 'export PATH="$HOME/.local/bin:$PATH"\ntype -a ' + cmd);
    assert.equal(check('~/AppData/Roaming/npm/' + cmd + '.cmd','windows'),
      '$env:Path = "$HOME\\AppData\\Roaming\\npm;$env:Path"\nGet-Command ' + cmd + ' -All');
    for(const dir of ['~/$(echo bad)', '~/bad:bin', '~/node_modules/.bin', '/foo.app/bin', '~/custom', '~/bin/..', '~/.local/BIN'])
      assert.equal(check(dir + '/' + cmd), undefined);
    assert.equal(check('~/.local/bin/' + cmd,'macos',{aliases:['~/also']}),undefined);
    assert.equal(check('~/bin/x;bad/' + cmd + '.exe','windows'),undefined);
  });
}

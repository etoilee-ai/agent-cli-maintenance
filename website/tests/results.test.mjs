import test from 'node:test';
import assert from 'node:assert/strict';
import {
  advice,
  npmGoal,
  updateStep,
  confirmationSteps,
  npmShimPrefix,
  outcome,
} from '../src/advice.ts';
import { parseReport, groupLaunchers } from '../src/report.ts';
import { resultFor, npmLatest } from '../src/results.ts';

const plan = (data) => advice(data, 'tool', true);
const display = (data, result = null) => resultFor(data, plan(data), result);
const finding = (code, severity = 'info', launcher = null) => ({ code, severity, launcher });

for (const [provider, cmd, agent, owner, pkg] of [
  ['Codex', 'codex', 'codex', 'ChatGPT', '@openai/codex'],
  ['Claude Code', 'claude', 'claude-code', 'Claude Desktop', '@anthropic-ai/claude-code'],
]) {
  const native = {
    selected: true,
    method: 'native',
    path: '~/.local/bin/' + cmd,
    owner: null,
    version: '1.2.3',
    problem: null,
    on_path: true,
  };
  const npm = { ...native, method: 'npm', path: '/opt/npm/bin/' + cmd, version: '1.2.5' };
  const app = (slot) => ({
    ...native,
    selected: false,
    on_path: false,
    method: null,
    owner,
    path: '/Applications/' + owner + '.app/' + slot + '/' + cmd,
    version: cmd === 'codex' ? '1.3.0-alpha.5' : '1.3.0',
    desktop: {
      kind: cmd === 'codex' && slot === 0 ? 'wrapper' : 'native',
      publisher: cmd === 'codex' ? 'openai' : null,
      maintenance: 'parent_application',
      claude_desktop:
        cmd === 'codex'
          ? null
          : {
              layout: slot === 0 ? 'download' : 'fixed',
              publisher: 'anthropic',
              declared_version: '1.3.0',
            },
    },
  });
  const report = (launchers, extra = {}) =>
    parseReport(
      JSON.stringify({
        provider,
        os: 'macos',
        arch: 'aarch64',
        probed: true,
        automatic_update: true,
        selection_problem: null,
        manual_reason: null,
        findings: [],
        launchers,
        ...extra,
      }),
      provider,
    );
  const ready = report([native]);

  test(provider + ' shows ready and groups desktop copies independently of version order', () => {
    assert.equal(display(ready).kind, 'ready');
    const shared = report([native, app(0), app(1)], {
      findings: [
        finding('app_managed', 'info', 1),
        finding('app_managed', 'info', 2),
        finding('multiple_launchers'),
        finding('different_versions'),
      ],
    });
    assert.equal(display(shared).kind, 'coexist');
    assert.equal(groupLaunchers(shared).length, 2);
    assert.equal(plan(shared).steps.find((s) => s.preview).command, 'tool fix ' + agent);
    assert.equal(display(report([native, { ...app(0), on_path: true }])), undefined);
    assert.equal(display(report([native, { ...app(0), owner: null }])), undefined);
    assert.equal(display(report([native, { ...app(0), version: null }])), undefined);
  });

  test(
    provider + ' compares only the official package and requires the advertised version',
    async () => {
      const before = report([npm]);
      const { signal } = new AbortController();
      let calls = 0;
      const lookup = (version, name = pkg) =>
        npmLatest(provider, npm.version, signal, async (url, opts) => {
          calls++;
          assert.equal(url, 'https://registry.npmjs.org/' + pkg.replace('/', '%2f') + '/latest');
          assert.deepEqual(opts, {
            credentials: 'omit',
            referrerPolicy: 'no-referrer',
            redirect: 'error',
            cache: 'no-store',
            signal,
          });
          return Response.json({ name, version });
        });
      assert.equal(display(before).kind, 'ready');
      assert.equal(calls, 0);
      assert.equal((await lookup('1.2.5')).order, 0);
      assert.equal((await lookup('1.2.4')).order, -1);
      assert.deepEqual(await lookup('1.2.10'), { pkg, version: '1.2.10', order: 1 });
      await assert.rejects(lookup('1.2.10', '@other/package'));
      await assert.rejects(lookup('1.2.10-rc.1'));
      await assert.rejects(lookup('1.2.10\nextra'));
      await assert.rejects(
        npmLatest(provider, npm.version, signal, async () => new Response('', { status: 503 })),
      );
      const goal = { action: 'update', target: npm, minimum: '1.2.10' };
      for (const version of ['1.2.5', '1.2.9', '1.2.11-alpha', null])
        assert.equal(outcome(before, report([{ ...npm, version }]), goal), 'missed');
      assert.equal(
        outcome(before, report([{ ...npm, path: native.path, version: '1.2.10' }]), goal),
        'missed',
      );
      for (const version of ['1.2.10', '1.3.0']) {
        const after = report([{ ...npm, version }]);
        assert.equal(display(after, outcome(before, after, goal)).success, 'updated');
      }
    },
  );

  test(
    provider + ' checks the Windows npm shim without adding the package directory to PATH',
    () => {
      for (const base of ['C:\\Users\\test\\npm\\node_modules\\', '~/npm/NODE_MODULES/']) {
        const nested = { ...npm, path: base + pkg + '/bin/' + cmd + '.exe', on_path: false };
        const data = report([nested], { os: 'windows' });
        assert.equal(display(data), undefined);
        assert.deepEqual(
          plan(data).steps.map((s) => s.command),
          ['Get-Command ' + cmd + ' -All', 'npm prefix -g'],
        );
        assert.match(plan(data).steps[0].text, /shim/);
        assert.equal(plan(data).checkedNpmVersion, nested.version);
        for (const uncertain of [
          report([{ ...nested, version: null }], { os: 'windows', probed: false }),
          report([{ ...nested, method: null }], { os: 'windows' }),
          report([nested, { ...native, selected: false }], { os: 'windows' }),
          report([nested], { os: 'windows', findings: [finding('probe_failed', 'error', 0)] }),
          report([nested], { os: 'windows', findings: [finding('requires_pin', 'info', 0)] }),
          report([nested], { os: 'windows', findings: [finding('different_versions', 'warning')] }),
        ])
          assert.equal(plan(uncertain).checkedNpmVersion, undefined);
        assert.equal(
          plan(data).steps.some((s) => s.offPath),
          false,
        );
      }
    },
  );

  test(provider + ' can inspect files after a repair and verify the original goal later', () => {
    const files = { ...native, version: null };
    const after = report([files], { probed: false });
    for (const action of ['path', 'repair']) {
      const target =
        action === 'path'
          ? { ...files, on_path: false }
          : { ...files, selected: false, method: null, problem: 'broken_launcher' };
      const before = report([target], { probed: false });
      const goal = { action, target };
      assert.equal(display(before).kind, action === 'path' ? 'path' : 'broken');
      const result = outcome(before, after, goal);
      assert.equal(result, 'unmeasured');
      assert.equal(display(after, result), undefined);
      assert.equal(outcome(before, after), null);
      assert.equal(
        outcome(before, report([{ ...files, path: npm.path }], { probed: false }), goal),
        'missed',
      );
      assert.equal(
        outcome(before, { ...after, findings: [finding('desktop_unverified', 'warning')] }, goal),
        'missed',
      );
      assert.equal(outcome(before, ready, goal), action === 'path' ? 'restored' : 'repaired');
    }
  });

  test(provider + ' fixes PATH and verifies only the intended path on macOS and Windows', () => {
    for (const [os, path] of [
      ['macos', native.path],
      ['windows', 'C:\\Users\\test\\bin\\' + cmd + '.exe'],
    ]) {
      const target = { ...native, path, on_path: false };
      const before = report([target], { os });
      const goal = { action: 'path', target };
      assert.equal(display(before).kind, 'path');
      const after = report([{ ...target, on_path: true }], { os });
      assert.equal(display(after, outcome(before, after, goal)).success, 'restored');
      for (const wrong of [
        before,
        report([npm], { os }),
        report([{ ...target, method: 'npm', on_path: true }], { os }),
      ]) {
        const result = outcome(before, wrong, goal);
        assert.equal(result, 'missed');
        assert.equal(display(wrong, result), undefined);
      }
    }
  });

  test(provider + ' offers only eligible versions and verifies the selected alternative', () => {
    const alternative = { ...npm, selected: false };
    const before = report([native, alternative, app(0)], {
      findings: [finding('older_selected_version', 'warning')],
    });
    const state = display(before);
    assert.equal(state.kind, 'choose');
    assert.equal(state.choices.alternatives.length, 1);
    assert.equal(state.choices.alternatives[0].newer, true);
    const goal = { action: 'switch', target: alternative };
    const after = report([npm, { ...native, selected: false }]);
    assert.equal(display(after, outcome(before, after, goal)).success, 'switched');
    assert.equal(
      display(report([native, alternative], { findings: [finding('requires_pin', 'warning', 1)] })),
      undefined,
    );
    assert.equal(display(report([native, { ...alternative, aliases: ['~/alias'] }])), undefined);
  });

  test(provider + ' verifies a repaired Windows package via the matching npm shim', () => {
    const path = '~/AppData/Roaming/npm/node_modules/' + pkg + '/bin/' + cmd + '.exe';
    const row = { ...npm, on_path: false, path };
    const broken = {
      ...row,
      selected: false,
      version: null,
      method: null,
      problem: 'broken_launcher',
    };
    const windows = (r, extra = {}) => report([r], { os: 'windows', ...extra });
    const before = windows(broken, { selection_problem: 'missing_cli' });
    const goal = { action: 'repair', target: broken };
    const after = windows(row);
    assert.equal(
      outcome(before, windows({ ...row, version: null }, { probed: false }), goal),
      'unmeasured',
    );
    assert.equal(display(after, outcome(before, after, goal)).success, 'repaired');
    assert.equal(npmShimPrefix(after, row), '~\\AppData\\Roaming\\npm');
    const [lookup, version] = confirmationSteps(after, row, false);
    assert.match(lookup.text, /npm shim/);
    assert.ok(lookup.text.includes(path));
    assert.equal(lookup.command, 'Get-Command ' + cmd + ' -All');
    assert.equal(version.command, cmd + ' --version');
    for (const diff of [
      { version: null },
      { path: path.replace('Roaming', 'Local') },
      { method: 'native' },
      { aliases: ['~/other'] },
    ])
      assert.equal(outcome(before, windows({ ...row, ...diff }), goal), 'missed');
    assert.equal(
      outcome(before, windows(row, { findings: [finding('requires_pin', 'info', 0)] }), goal),
      'missed',
    );
    for (const other of [
      path.replace(pkg, 'other'),
      path.replace('bin/', '../'),
      path.replace('npm/', 'node_modules/'),
    ])
      assert.equal(npmShimPrefix(after, { ...row, path: other }), undefined);
  });

  test(provider + ' separates broken launchers from failed probes and unrelated repairs', () => {
    const broken = {
      ...native,
      method: null,
      selected: false,
      problem: 'broken_launcher',
      version: null,
    };
    const before = report([broken], {
      selection_problem: 'missing_cli',
      automatic_update: false,
      findings: [finding('launch_problem', 'error', 0), finding('no_selection', 'warning')],
    });
    assert.equal(display(before).kind, 'broken');
    const goal = { action: 'repair', target: broken };
    assert.equal(display(ready, outcome(before, ready, goal)).success, 'repaired');
    assert.equal(outcome(before, report([npm]), goal), 'missed');
    assert.equal(display(report([broken], { selection_problem: 'invalid_override' })), undefined);
    for (const code of ['probe_failed', 'probe_unavailable', 'desktop_unverified', 'requires_pin'])
      assert.equal(
        display(report([native], { findings: [finding(code, 'warning', 0)] })),
        undefined,
      );
    assert.equal(
      display(report([{ ...native, version: null, inferred_version: '1.2.3' }], { probed: false })),
      undefined,
    );
    assert.equal(
      display(report([{ ...native, path: '~/project/node_modules/.bin/' + cmd }])),
      undefined,
    );
    assert.equal(display(report([{ ...native, method: null }])), undefined);
  });
}

test('no registry request can be directed by report content', async () => {
  let calls = 0;
  await assert.rejects(
    npmLatest('example.com', '1.0.0', new AbortController().signal, () => calls++),
  );
  assert.equal(calls, 0);
});

for (const [provider, cmd] of [
  ['Codex', 'codex'],
  ['Claude Code', 'claude'],
]) {
  test(provider + ' keeps incomplete updates separate from other verification failures', () => {
    const target = {
      selected: true,
      method: 'npm',
      path: '~/bin/' + cmd,
      on_path: true,
      version: '1.0.0',
    };
    const goal = { action: 'update', target, minimum: '1.2.0' };
    const before = {
      provider,
      os: 'macos',
      arch: 'aarch64',
      probed: true,
      automatic_update: true,
      launchers: [target],
      findings: [],
    };
    const pending = { before, goal };
    const preview = plan(before).steps.find((step) => step.update);
    assert.match(updateStep(preview, npmGoal(before, pending)).command, / --npm-target 1[.]2[.]0$/);
    assert.equal(updateStep(preview, '1.2.0;echo'), preview);
    const nativePlan = advice(before, 'tool', false).steps.find((step) => step.preview);
    assert.equal(updateStep(nativePlan, goal.minimum), nativePlan);
    for (const diff of [
      { provider: 'other' },
      { os: 'windows' },
      { arch: 'x86_64' },
      { launchers: [{ ...target, method: 'native' }] },
      { launchers: [{ ...target, path: '/other' }] },
    ])
      assert.equal(npmGoal({ ...before, ...diff }, pending), undefined);
    const check = (changes, extra = {}) => {
      const data = {
        ...before,
        launchers: [{ ...target, version: '1.1.0', ...changes }],
        ...extra,
      };
      return resultFor(data, plan(data), outcome(before, data, goal), goal);
    };
    for (const version of ['1.0.0', '1.1.0']) {
      const state = check({ version });
      assert.equal(state.kind, 'incomplete');
      assert.equal(state.minimum, '1.2.0');
      assert.equal(state.previous, '1.0.0');
    }
    assert.equal(check({ version: '1.2.0' }).success, 'updated');
    for (const row of [
      { path: '/bin/' + cmd },
      { method: 'native' },
      { on_path: false },
      { aliases: ['~/alias'] },
      { version: '1.1.0-rc' },
    ])
      assert.equal(check(row), undefined);
    for (const extra of [
      { arch: 'x86_64' },
      { findings: [finding('probe_failed', 'warning', 0)] },
      { selection_problem: 'invalid_override' },
    ])
      assert.equal(check({}, extra), undefined);
  });
}

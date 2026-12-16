import test from 'node:test';
import { offerReport, palette } from '../../npm/terminal.mjs';
import assert from 'node:assert/strict';
import {
  aliasPage,
  diagnosis,
  entryName,
  evidence,
  parseReport,
  sharedEvidence,
  TerminalSummary,
} from '../src/report.ts';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const sample = {
  provider: 'Codex',
  os: 'macos',
  arch: 'aarch64',
  probed: false,
  automatic_update: false,
  selection_problem: 'missing_cli',
  manual_reason: 'unknown_installation',
  findings: [{ code: 'no_launchers', severity: 'error', launcher: null }],
  launchers: [],
};
test('reads single and combined doctor reports and rejects mismatches', () => {
  assert.deepEqual(parseReport(JSON.stringify(sample), 'Codex'), sample);
  assert.deepEqual(parseReport(JSON.stringify({ reports: [sample] }), 'Codex'), sample);
  assert.throws(() => parseReport(JSON.stringify(sample), 'Claude Code'), /different agent/);
  for (const value of [
    '',
    'x',
    'null',
    '{"candidates":[]}',
    JSON.stringify({ ...sample, launchers: [null] }),
    JSON.stringify({
      ...sample,
      findings: [{ code: '__proto__', launcher: 0, severity: 'warning' }],
    }),
  ]) {
    assert.throws(() => parseReport(value, 'Codex'));
  }
});
test(
  'parses the actual paired native output with isolated provider fixtures',
  { skip: !process.env.DOCTOR_TEST_BINARY || process.platform === 'win32' },
  (t) => {
    const home = mkdtempSync(join(tmpdir(), 'doctor-web-'));
    t.after(() => rmSync(home, { recursive: true, force: true }));
    const env = { HOME: home, PATH: home };
    for (const [agent, version] of [
      ['codex', 'codex-cli 1.4.3'],
      ['claude', '2.3.4 (Claude Code)'],
    ]) {
      const path = join(home, agent);
      env['AGENT_CLI_' + agent.toUpperCase() + '_PATH'] = path;
      writeFileSync(path, '#!/bin/sh\necho "' + version + '"\n', { mode: 0o755 });
    }
    const run = (args) =>
      execFileSync(process.env.DOCTOR_TEST_BINARY, args, { env, encoding: 'utf8', timeout: 15000 });
    const both = run(['doctor', '--probe']);
    assert.ok(!both.includes(home));
    assert.equal(parseReport(both, 'Codex').launchers[0].version, '1.4.3');
    assert.equal(parseReport(both, 'Claude Code').launchers[0].version, '2.3.4');
    assert.equal(parseReport(run(['doctor', 'codex']), 'Codex').launchers[0].version, null);
  },
);

const local = {
  selected: true,
  method: 'native',
  path: '~/.local/bin/codex',
  owner: null,
  version: null,
  problem: null,
  on_path: true,
};
const app = {
  ...local,
  selected: false,
  method: null,
  owner: 'ChatGPT',
  owner_path: '/Applications/ChatGPT.app',
  path: '/Applications/ChatGPT.app/Contents/Resources/codex',
  desktop: { kind: 'native', publisher: 'openai', maintenance: 'parent_application' },
};
function fixture(launchers, options = {}) {
  const report = { ...sample, launchers, selection_problem: null, findings: [], ...options };
  return parseReport(JSON.stringify(report), report.provider);
}

test('Claude fixed and downloaded entries share an owner, never a probed version', () => {
  const desktop = (layout) => ({
    ...app,
    owner: 'Claude Desktop',
    owner_path: null,
    on_path: false,
    desktop: {
      kind: 'native',
      publisher: null,
      maintenance: 'parent_application',
      claude_desktop: { publisher: 'anthropic', layout, declared_version: '2.1.345' },
    },
  });
  const data = fixture(
    [
      desktop('fixed'),
      desktop('download'),
      { ...local, path: '~/.local/bin/claude', inferred_version: '2.1.332' },
    ],
    { provider: 'Claude Code' },
  );
  const d = diagnosis(data);
  assert.equal(d.groups.length, 2);
  assert.equal(d.title, 'Native Claude Code selected');
  assert.equal(d.warning, false);
  assert.deepEqual(d.groups[1].rows.map(entryName), ['Fixed', 'Downloaded']);
  assert.deepEqual(evidence(d.groups[0].rows[0]), {
    version: '2.1.332',
    source: 'Inferred from path',
  });
  assert.deepEqual(evidence(data.launchers[0]), { version: '2.1.345', source: 'App metadata' });
  assert.equal(evidence({ ...data.launchers[0], version: '2.1.346' }).source, 'Probed');
});

test('Codex distinguishes PATH, app instances, wrapper, aliases and pre-release builds', () => {
  const wrapper = { ...app, on_path: false, desktop: { ...app.desktop, kind: 'wrapper' } };
  const data = fixture([{ ...local, aliases: ['~/bin/codex'] }, app, wrapper]);
  assert.equal(evidence(app).source, 'Unknown');
  const d = diagnosis(data);
  assert.equal(d.groups.length, 2);
  assert.deepEqual(d.groups[1].rows.map(entryName), ['Native binary', 'Wrapper']);
  assert.match(d.detail, /also on PATH/);
  assert.equal(
    diagnosis(fixture([local, app, { ...wrapper, owner_path: '~/Applications/ChatGPT.app' }]))
      .groups.length,
    3,
  );
  const probed = fixture(
    [
      { ...local, version: '0.177.3' },
      { ...app, version: '0.178.0-alpha.5' },
    ],
    {
      probed: true,
      findings: [{ code: 'older_selected_version', severity: 'warning', launcher: null }],
    },
  );
  assert.equal(diagnosis(probed).warning, false);
  assert.match(diagnosis(probed).detail, /pre-release/);
});

test('independent installs, older selections, absent CLIs, old reports and startup errors', () => {
  const npm = { ...local, selected: false, method: 'npm', path: '~/npm/bin/codex' };
  assert.match(diagnosis(fixture([local, npm])).summary, /on PATH/);
  assert.equal(
    diagnosis(
      fixture(
        [
          { ...local, version: '1.0.0' },
          { ...npm, version: '1.0.1' },
        ],
        {
          probed: true,
          findings: [{ code: 'older_selected_version', severity: 'warning', launcher: null }],
        },
      ),
    ).warning,
    true,
  );
  assert.match(diagnosis(sample).title, /not found/);
  assert.match(diagnosis(fixture([local])).detail, /No competing/);
  assert.match(
    diagnosis(fixture([local, { ...npm, method: null, on_path: undefined }])).detail,
    /again/,
  );
  assert.match(
    diagnosis(fixture([local, { ...npm, problem: 'missing_runtime' }])).detail,
    /Node.js/,
  );
  assert.match(
    diagnosis(
      fixture([local], {
        probed: true,
        findings: [{ code: 'probe_failed', severity: 'warning', launcher: 0 }],
      }),
    ).detail,
    /failed/,
  );
  assert.match(diagnosis(fixture([{ ...app, selected: true }])).detail, /through the app/);
});

test('unverified app entries remain separate and invalid evidence is rejected', () => {
  const unverified = {
    ...app,
    owner: null,
    desktop: { ...app.desktop, publisher: null, maintenance: null },
  };
  const result = diagnosis(fixture([local, unverified, unverified]));
  assert.equal(result.warning, true);
  assert.equal(result.groups.length, 3);
  for (const invalid of [
    { aliases: [{}] },
    { on_path: 'yes' },
    { desktop: {} },
    { inferred_version: [] },
    { version: '1.0.0' },
    { ...app, desktop: unverified.desktop },
  ])
    assert.throws(() => fixture([{ ...local, ...invalid }]));
});

test('only identical versions with the same evidence share one label', () => {
  const first = { ...local, version: '2.1.345' };
  assert.equal(sharedEvidence([first, { ...first }]).source, 'Probed');
  assert.equal(sharedEvidence([first, { ...local, inferred_version: '2.1.345' }]), null);
  assert.equal(sharedEvidence([first, { ...first, version: '2.1.346' }]), null);
  assert.equal(sharedEvidence([first, local]), null);
});

test('offers the matching checker only for a valid report and prefers the requested agent', () => {
  const claude = { ...sample, provider: 'Claude Code' };
  for (const input of [claude, { reports: [null, claude] }]) {
    const json = JSON.stringify(input);
    assert.throws(() => parseReport(json, 'Codex'), { provider: 'Claude Code' });
    assert.deepEqual(parseReport(json, 'Claude Code'), claude);
  }
  const both = JSON.stringify({ reports: [claude, sample] });
  assert.deepEqual(parseReport(both, 'Codex'), sample);
  const invalid = JSON.stringify({ reports: [claude, { provider: 'Codex' }] });
  assert.throws(() => parseReport(invalid, 'Codex'), /Expected a doctor report/);
});

test('the 1 MiB limit counts UTF-8 bytes before JSON parsing', () => {
  const json = JSON.stringify({ ...sample, note: '中文' });
  const exact = json + ' '.repeat(1024 * 1024 - Buffer.byteLength(json));
  assert.equal(parseReport(exact, 'Codex').provider, 'Codex');
  assert.throws(() => parseReport(exact + ' ', 'Codex'), /1 MiB/);
  assert.throws(() => parseReport('x'.repeat(1048577), 'Codex'), /1 MiB/);
});

test('names the newer independent version only when there is one possible peer', () => {
  const first = { ...local, version: '1.0.0' };
  const npm = { ...local, selected: false, method: 'npm', version: '1.0.1' };
  const report = (rows) =>
    diagnosis(
      fixture(rows, {
        probed: true,
        findings: [{ code: 'older_selected_version', severity: 'warning', launcher: null }],
      }),
    );
  assert.equal(
    report([first, npm, { ...app, version: '2.0.0' }]).summary,
    'Standalone 1.0.0 is selected. npm has 1.0.1.',
  );
  assert.equal(
    report([first, npm, { ...npm, method: 'homebrew', version: '0.9.0' }]).summary,
    'Another independent installation is newer.',
  );
});

test('older selected version stays visible alongside a failing or unverified launcher', () => {
  for (const code of ['probe_failed', 'desktop_unverified']) {
    const third =
      code === 'probe_failed'
        ? { ...local, selected: false, method: 'homebrew' }
        : { ...app, owner: null, desktop: { ...app.desktop, publisher: null, maintenance: null } };
    const report = fixture(
      [
        { ...local, version: '1.0.0' },
        { ...local, selected: false, method: 'npm', version: '1.0.1' },
        third,
      ],
      {
        probed: true,
        findings: [
          { code, severity: 'warning', launcher: 2 },
          { code: 'older_selected_version', severity: 'warning', launcher: null },
        ],
      },
    );
    const result = diagnosis(report);
    assert.match(result.detail, /failed|could not be verified/);
    assert.match(result.detail, /Standalone 1.0.0 is selected. npm has 1.0.1./);
    assert.equal(result.warning, true);
  }
});

test('a large alias list renders in bounded batches without losing entries', () => {
  const aliases = fixture([{ ...local, aliases: Array(100000).fill('a') }]).launchers[0].aliases;
  assert.equal(aliasPage(aliases, 0).items.length, 8);
  assert.equal(aliasPage(aliases, 8).remaining, 99984);
  assert.deepEqual(aliasPage(['x', 'y', 'z'], 2), { items: ['z'], remaining: 0 });
});

test('legacy empty summaries and mixed reports retry without running launchers', () => {
  const empty = 'Agent Doctor  /  Codex · 0 launchers\n! No usable default · missing_cli';
  const other = 'Agent Doctor  /  Claude Code · 1 launcher\n✓ All versions checked';
  for (const summary of [empty, other + '\n\n' + empty, empty.replace('·', '\x1b[90m·')])
    assert.throws(
      () => parseReport(summary, 'Codex'),
      (err) => err instanceof TerminalSummary && err.filesOnly,
    );
});

test('recognizes terminal summaries without accepting non-JSON reports', () => {
  for (const provider of ['Claude Code', 'Codex']) {
    for (const title of ['Agent Doctor', '\x1b[1mAgent Doctor\x1b[0m']) {
      assert.throws(
        () => parseReport(title + ' / ' + provider + ' · ✓ 1.0.0\n  ~/bin/tool', provider),
        (error) => error instanceof TerminalSummary && error.provider === provider && !error.filesOnly,
      );
      assert.throws(
        () => parseReport(title + '  /  ' + provider + ' · 1 launcher', provider),
        /terminal summary/,
      );
    }
  }
  assert.throws(() => parseReport('{"title":"Agent Doctor"', 'Codex'), /Invalid JSON/);
  for (const line of [
    'Files only. Add --probe if you trust every launcher.',
    '\x1b[31m! Desktop publisher unverified\x1b[0m',
    '✓ All versions checked',
  ]) {
    assert.throws(
      () => parseReport('Agent Doctor  /  Codex · 1 launcher\n' + line, 'Codex'),
      (err) => err instanceof TerminalSummary && err.filesOnly === !line.startsWith('✓'),
    );
  }
});

test('interactive reports recover the provider and files-only mode from actual terminal output', async () => {
  for (const provider of ['Codex', 'Claude Code']) {
    for (const probed of [true, false]) {
      const lines = [];
      await offerReport({provider, probed, launchers: []}, {
        ui: palette({isTTY:true}, {}), print: line => lines.push(line), ask: async () => 'v',
      });
      assert.throws(
        () => parseReport(lines.join('\r\n'), 'Codex'),
        err => err instanceof TerminalSummary && err.provider === provider && err.filesOnly === !probed,
      );
    }
  }
});

test('summary retries identify a single provider and keep mixed summaries on the current checker', () => {
  const line = (name) => 'Agent Doctor  /  ' + name + ' · 1 launcher\nFiles only.';
  for (const name of ['Codex', 'Claude Code'])
    assert.throws(
      () => parseReport(line(name), name === 'Codex' ? 'Claude Code' : 'Codex'),
      (err) => err instanceof TerminalSummary && err.provider === name && err.filesOnly,
    );
  assert.throws(
    () => parseReport(line('Codex') + '\n\n' + line('Claude Code'), 'Codex'),
    (err) => err instanceof TerminalSummary && err.provider === undefined && err.filesOnly,
  );
});

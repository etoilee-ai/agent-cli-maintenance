import path from 'node:path';
import { spawnSync } from 'node:child_process';

// npm exec prepends a cache bin, project/ancestor bins, then npm's node-gyp-bin.
// Strip only a recognized block. Preserve intentional .bin entries on the original
// PATH (including duplicates of a prepended dir), explicit overrides and ordering.
export function doctorPath(env, platform = path) {
  if (env.npm_lifecycle_event !== 'npx' || env.npm_command !== 'exec' || !env.PATH) return;
  const parts = env.PATH.split(platform.delimiter);
  const end = parts.findIndex(dir =>
    /[\\/]@npmcli[\\/]run-script[\\/]lib[\\/]node-gyp-bin[\\/]?$/i.test(dir),
  );
  if (end < 1 || end === parts.length - 1 || !platform.isAbsolute(parts[end])) return;
  if (
    !parts
      .slice(0, end)
      .every(dir => platform.isAbsolute(dir) && /[\\/]node_modules[\\/]\.bin[\\/]?$/i.test(dir))
  )
    return;
  return parts.slice(end + 1).join(platform.delimiter);
}

export const unsafe = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u;
export function display(text) {
  return String(text).replace(new RegExp(unsafe, 'gu'), c => '\\u{' + c.codePointAt(0).toString(16) + '}');
}

export function palette(stream = process.stdout, env = process.env) {
  const color = stream.isTTY && !Object.hasOwn(env, 'NO_COLOR') && env.TERM !== 'dumb';
  const paint = n => text => (color ? '\x1b[' + n + 'm' + text + '\x1b[0m' : text);
  return {
    bold: paint(1),
    muted: paint(90),
    key: paint(36),
    ok: paint(32),
    warn: paint(33),
    error: paint(31),
  };
}

export const projectBin = file => /(?:^|[\\/])node_modules[\\/]\.bin[\\/]/i.test(file);
export const shellCheck = command =>
  process.platform === 'win32' ? 'Get-Command ' + command + ' -All' : 'type -a ' + command;

export function help(ui) {
  return [
    ui.bold('Agent Doctor') + '  ·  codex / claude-code',
    '',
    ui.key('doctor [agent] --human') + '   Read a local summary. Omit --human for JSON.',
    '                         Add --probe only if you trust every launcher.',
    ui.key('doctor <agent> --interactive') + '   Copy or view a JSON report in the terminal.',
    ui.key('fix <agent>') + '              Review paths and repairs in an interactive terminal.',
    ui.key('inspect <agent>') + '          Run the selected launcher and read its version as JSON.',
    '',
    'Run agent-cli-maintenance --help --json for all commands and flags.',
  ].join('\n');
}

// Use the OS clipboard utility directly. Report data only ever goes to stdin.
function copyReport(json) {
  const windows = process.platform === 'win32';
  if (!windows && process.platform !== 'darwin') return false;
  if (windows && !path.isAbsolute(process.env.SystemRoot ?? '')) return false;
  const program = windows ? path.join(process.env.SystemRoot, 'System32', 'clip.exe') : '/usr/bin/pbcopy';
  const result = spawnSync(program, [], {
    input: Buffer.from(json, windows ? 'utf16le' : 'utf8'),
    timeout: 5000,
    windowsHide: true,
    env: windows ? process.env : { ...process.env, LC_ALL: 'en_US.UTF-8' },
  });
  return !result.error && result.status === 0;
}

export async function offerReport(report, { ask, print, ui, copy = copyReport }) {
  const json = JSON.stringify(report);
  const selected = report.launchers.find(row => row.selected);
  print(ui.bold('Agent Doctor') + ' / ' + display(report.provider));
  print(ui.ok('✓ Report ready') + (report.probed ? '' : ' · Files only'));
  if (selected)
    print(display(selected.path) + (selected.version ? ' · ' + display(selected.version) : ''));
  print(ui.muted('Includes local paths. Copy only if you want them on your clipboard.'));
  const choice = (await ask(ui.key('[C] Copy JSON report') + '   [V] View JSON   [Enter] Exit  ')).trim().toLowerCase();
  if (choice === 'c') {
    if (copy(json)) return print(ui.ok('✓ Copied') + ' · Choose Paste & analyze in your browser.');
    print(ui.warn('Clipboard unavailable. Copy this JSON manually.'));
  }
  if (choice === 'v' || choice === 'c') print(json);
}

export function summary(report, ui, tool = 'agent-cli-maintenance') {
  const { launchers, findings, provider } = report;
  const command = provider === 'Codex' ? 'codex' : 'claude';
  const selected = launchers.find(row => row.selected);
  const has = code => findings.some(f => f.code === code);
  const rows = [
    ui.bold('Agent Doctor') +
      '  /  ' +
      display(provider) +
      ui.muted(' · ' + launchers.length + (launchers.length === 1 ? ' launcher' : ' launchers')),
  ];
  if (report.probed && selected?.version && !selected.owner && !selected.desktop &&
      selected.on_path !== false && !projectBin(selected.path) &&
      launchers.every(row => row.version && !row.problem) &&
      findings.every(f => ['multiple_launchers', 'different_versions'].includes(f.code))) {
    const others = launchers.length - 1;
    return [
      ui.bold('Agent Doctor / ' + display(provider)) + ui.ok(' · ✓ ' + display(selected.version)),
      '  ' + display(selected.path),
      ...(others ? [ui.muted('  + ' + others + (others === 1 ? ' other launcher' : ' other launchers') +
        (has('different_versions') ? ' · Different versions' : ''))] : []),
    ].join('\n');
  }
  let next = 'Check your shell with ' + ui.key(shellCheck(command));
  if (has('desktop_unverified')) {
    rows.push(ui.error('! Desktop publisher unverified'));
    next = 'Check the app publisher and location before running any launcher.';
  } else if (!selected) {
    rows.push(
      ui.warn(
        '! No usable default' + (report.selection_problem ? ' · ' + display(report.selection_problem) : ''),
      ),
    );
    if (report.selection_problem === 'invalid_override')
      next = 'Correct the explicit CLI path before changing PATH.';
    else if (!launchers.length && (!report.selection_problem || report.selection_problem === 'missing_cli'))
      next =
        'Check PATH, then run ' +
        ui.key(tool + ' fix ' + (command === 'codex' ? 'codex' : 'claude-code')) +
        ' and choose [i] to preview installation.';
  } else if (has('probe_failed') || has('probe_unavailable') || launchers.some(row => row.problem)) {
    rows.push(ui.error('! Review the flagged launcher before updating.'));
  } else if (projectBin(selected.path)) {
    rows.push(ui.warn('! Project launcher selected. npx and your shell can use different paths.'));
  } else if (!selected.owner && !selected.desktop && selected.on_path === false) {
    rows.push(ui.warn('! Installed but not on PATH. Your terminal may not find this launcher.'));
    next += ' and review any explicit CLI path before editing PATH.';
  } else if (has('older_selected_version')) {
    rows.push(ui.warn('! An older local version is selected.'));
  } else if (selected.owner) {
    next = 'Update this copy through ' + display(selected.owner) + '.';
  } else if (launchers.length === 1 && selected.version) {
    next = 'No competing launcher found. No repair needed for this check.';
  }
  for (const [i, row] of launchers.entries()) {
    const source =
      row.owner ||
      (row.desktop ? 'Unverified app' : projectBin(row.path) ? 'Project' : row.method || 'Unknown source');
    const failure = findings.find(
      f => f.launcher === i && ['probe_failed', 'probe_unavailable'].includes(f.code),
    );
    const issue = row.problem || failure?.code;
    const status = issue
      ? ui.error(display(issue).replaceAll('_', ' '))
      : row.version
        ? ui.bold(display(row.version))
        : ui.muted(report.probed ? 'Unavailable' : 'Not checked');
    rows.push(
      '',
      (row.selected ? ui.key('› ' + display(source)) : '  ' + display(source)) +
        '  ' +
        status +
        (row.selected ? ui.key('  Selected by Doctor') : ''),
    );
    rows.push(ui.muted('  ' + display(row.path)));
    if (row.owner) rows.push(ui.muted('  Managed by ' + display(row.owner)));
    if (findings.some(f => f.launcher === i && f.code === 'requires_pin'))
      rows.push('  Requires an explicit path.');
  }
  if (!report.probed) {
    rows.push(
      '',
      has('desktop_unverified') || !launchers.length
        ? 'Files only.'
        : 'Files only. Add --probe if you trust every launcher.',
    );
  } else if (launchers.length) {
    const count = launchers.filter(row => row.version).length;
    rows.push(
      '',
      (count === launchers.length
        ? ui.ok('✓ All versions checked')
        : ui.warn(count + '/' + launchers.length + ' versions checked')) + ui.muted(' · Local only'),
    );
  }
  rows.push('', ui.bold('Next') + '  ' + next);
  return rows.join('\n');
}

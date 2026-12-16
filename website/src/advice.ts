import type { DoctorReport } from '../../npm/protocol';

// The npm wrapper gained interactive repair in the stable 0.6.1 release.
export function supportsFix(version: string): boolean {
  if (!/^\d+\.\d+\.\d+$/.test(version)) return false;
  const [major, minor, patch] = version.split('.').map(Number);
  return major > 0 || minor > 6 || (minor === 6 && patch >= 1);
}

export type Step = {
  title: string;
  text: string;
  command?: string;
  probe?: boolean;
  update?: boolean;
  preview?: boolean;
  cleanup?: boolean;
  offPath?: boolean;
};
export type Advice = { status: string; tone: 'good' | 'review' | 'bad' | 'neutral'; steps: Step[] };

function shellLookup(data: DoctorReport) {
  const name = data.provider === 'Codex' ? 'codex' : 'claude';
  return data.os === 'windows' ? 'Get-Command ' + name + ' -All' : 'type -a ' + name;
}

// Use fixed names only. Neither a path nor a manager from pasted text becomes shell input.
export function installerCheck(data: DoctorReport, row: Launcher): Step {
  const manager =
    row.method === 'homebrew'
      ? 'brew'
      : row.method === 'winget'
        ? 'winget'
        : row.method === 'npm'
          ? 'npm'
          : undefined;
  if (data.manual_reason === 'missing_manager' && manager) {
    return {
      title: manager + ' not found',
      text: 'Check ' + manager + ' in the same terminal. Restore access to it before updating.',
      command: data.os === 'windows' ? 'Get-Command ' + manager + ' -All' : 'type -a ' + manager,
    };
  }
  if (data.manual_reason === 'requires_elevation')
    return {
      title: 'Administrator required',
      text: 'Ask an administrator to update this system installation with its original installer.',
    };
  if (data.manual_reason === 'custom_path')
    return {
      title: 'Check the custom path',
      text:
        'Compare the first result with AGENT_CLI_' +
        (data.provider === 'Codex' ? 'CODEX' : 'CLAUDE') +
        '_PATH before updating.',
      command: shellLookup(data),
    };
  return {
    title: 'Confirm the installer',
    text: 'Check the first path. Update that copy with its original installer.',
    command: shellLookup(data),
  };
}

// Windows npm can expose a shim on PATH while Doctor selects its nested
// package executable. The executable's own directory is not the shim's.
export function insidePackage(row: Launcher) {
  return /(?:^|[\\/])node_modules[\\/]/i.test(row.path);
}

// Only the official Windows package layout can be confirmed through a shim.
// This prefix is display text. Never interpolate it into shell commands.
export function npmShimPrefix(data: DoctorReport, row: Launcher) {
  if (data.os !== 'windows' || (row.method && row.method !== 'npm')) return;
  const parts = row.path.split(/[\\/]/);
  const i = parts.findIndex((part) => part.toLowerCase() === 'node_modules');
  if (i < 1 || !/^(?:[A-Za-z]:|~)$/.test(parts[0])) return;
  const pkg = data.provider === 'Claude Code' ? '@anthropic-ai/claude-code' : '@openai/codex';
  if (
    parts
      .slice(i + 1, i + 3)
      .join('/')
      .toLowerCase() !== pkg ||
    !/\.exe$/i.test(parts.at(-1)!) ||
    parts
      .slice(1)
      .some(
        (part, index) =>
          !part ||
          part === '.' ||
          part === '..' ||
          /\.app$|[\p{C}\p{Zl}\p{Zp}:]/iu.test(part) ||
          (index + 1 !== i && part.toLowerCase() === 'node_modules'),
      )
  )
    return;
  return parts.slice(0, i).join('\\') + (i === 1 ? '\\' : '');
}

export function confirmationSteps(
  data: DoctorReport,
  selected: Launcher,
  restored: boolean,
): Step[] {
  const lookup = {
    title: 'Confirm in a new terminal',
    text: 'Check the first result. If an alias, function or different path comes first, review your shell settings.',
    command: shellLookup(data),
  };
  const prefix = npmShimPrefix(data, selected);
  if (prefix)
    lookup.text =
      'Confirm the first result is the npm shim in ' +
      prefix +
      ' and it launches ' +
      selected.path +
      '.';
  else if (restored) lookup.text = 'Check that the first result matches ' + selected.path + '.';
  if (restored) return [lookup];
  return [
    lookup,
    {
      title: 'Confirm the version',
      text:
        'Run this only if you trust that path. If the version matches ' +
        selected.version +
        ', you’re done.',
      command: (data.provider === 'Codex' ? 'codex' : 'claude') + ' --version',
    },
  ];
}

// Commands use only build configuration and allowlisted constants. Pasted paths,
// versions, ownership labels and updater arguments never become shell input.
export function advice(
  data: DoctorReport,
  tool: string,
  guided: boolean,
  unchanged = false,
): Advice {
  const codex = data.provider === 'Codex';
  const agent = codex ? 'codex' : 'claude-code';
  const name = codex ? 'codex' : 'claude';
  const windows = data.os === 'windows';
  const rows = data.launchers;
  const selected = rows.find((row) => row.selected);
  const independent = rows.filter((row) => !row.owner && !row.desktop);

  const has = (code: string) => data.findings.some((f) => f.code === code);
  const untrusted = has('desktop_unverified') || rows.some((row) => row.desktop && !row.owner);
  const failed = has('probe_failed') || has('probe_unavailable') || rows.some((row) => row.problem);
  const older =
    has('older_selected_version') &&
    selected?.version &&
    !selected.owner &&
    !selected.desktop &&
    independent.some((row) => !row.selected && row.version);
  const multiple = independent.length > 1;
  const project = (path: string) => /(?:^|[\\/])node_modules[\\/]\.bin[\\/]/i.test(path);
  const localBin = selected && project(selected.path);
  const steps: Step[] = [];
  const result = (status: string, tone: Advice['tone']): Advice => ({ status, tone, steps });
  const path: Step = {
    title: 'Check the shell path',
    text: localBin
      ? 'Doctor selected a project launcher. npx may put it ahead of your usual CLI. Compare the first result in your original terminal with the selected path before changing anything.'
      : 'In the affected terminal, compare the first result with the path selected by Doctor. Aliases, npx and editor settings can change which copy runs.',
    command: shellLookup(data),
  };
  const verify: Step = {
    title: 'Verify the result',
    text: 'Open a fresh terminal. Once you trust the selected path, check its version, then recheck below and compare the two reports.',
    command: name + ' --version',
  };
  const pins = new Set(
    data.findings.filter((f) => f.code === 'requires_pin').map((f) => f.launcher),
  );
  const pinned = rows.some((row, i) => pins.has(i) && !row.desktop && !row.owner);
  const reorder =
    selected &&
    !selected.desktop &&
    !selected.owner &&
    !pins.has(rows.indexOf(selected)) &&
    rows.some(
      (row, i) =>
        !project(row.path) &&
        !pins.has(i) &&
        !row.selected &&
        !row.desktop &&
        !row.owner &&
        row.on_path !== false,
    );
  const switchPath: Step = {
    title: 'Switch the default',
    text:
      (windows
        ? 'In Environment Variables, save your user Path and move the preferred trusted bin directory earlier. Check system Path priority too.'
        : 'Save your shell profile, then put the preferred trusted bin directory before competing entries in PATH.') +
      ' Avoid app-internal paths. Restart the terminal and editor. Restore the old order to undo.',
    command: path.command,
  };
  if (untrusted) {
    steps.push(
      {
        title: 'Check the publisher first',
        text: 'Verify the app’s source and location before running any launcher. Recheck with Check versions off until you trust every entry.',
      },
      path,
    );
    return result('Unverified desktop app', 'bad');
  }
  if (!rows.length && (!data.selection_problem || data.selection_problem === 'missing_cli')) {
    steps.push(
      {
        title: 'Preview installation',
        text: guided
          ? 'Check your shell path first if you already installed this CLI. Choose [i] in the same terminal to preview the source and location. Confirm only if you trust the search paths. The preview may check a newly available CLI’s version.'
          : 'Check the publisher, source and location. This requests a plan and may check an existing CLI’s version. Trust the path first. If you already installed this CLI, check the shell path first.',
        command: tool + (guided ? ' fix ' : ' install-plan ') + agent,
      },
      path,
      verify,
    );
    return result('No installation found', 'neutral');
  }
  if (!selected || data.selection_problem || failed) {
    steps.push(
      {
        title: 'Review the affected launcher',
        text:
          data.selection_problem === 'invalid_override'
            ? 'Correct the explicit CLI path or remove its override before changing PATH.'
            : 'Review the flagged paths below. Repair the affected installation through its original installer or parent app. A failed version check alone does not prove the installation is broken.',
      },
      path,
    );
    const homeLink = rows.some(
      (row, index) =>
        row.problem === 'broken_launcher' &&
        !row.selected &&
        !row.method &&
        !row.owner &&
        !row.desktop &&
        !pins.has(index) &&
        (row.path === '~/bin/' + name || row.path === '~/.local/bin/' + name),
    );
    const selectedFailed = data.findings.some(
      (f) =>
        (f.code === 'probe_failed' || f.code === 'probe_unavailable') &&
        f.launcher != null &&
        rows[f.launcher]?.selected,
    );
    if (
      guided &&
      data.os === 'macos' &&
      selected &&
      !selected.problem &&
      !selectedFailed &&
      !data.selection_problem &&
      !localBin &&
      homeLink
    )
      steps.unshift({
        title: 'Review broken links',
        cleanup: true,
        text: 'Choose [c] first to check whether a broken link can be backed up. If prompted, confirm [v] only if you trust every launcher it lists. It runs each one to check versions. Once the selected launcher passes, choose [c] again. A backup requires separate confirmation.',
        command: tool + ' fix ' + agent,
      });
    return result(failed ? 'Launcher needs review' : 'No usable default', 'bad');
  }
  const app = !!(selected.owner || selected.desktop);
  const manager = selected.method;
  if (!app && !localBin && insidePackage(selected)) {
    steps.push(
      {
        title: 'Check the npm launcher',
        text: 'Check the first shell result. The npm shim can be on PATH even when the package executable is not. Keep node_modules off PATH.',
        command: shellLookup(data),
      },
      {
        title: 'Check the npm prefix',
        text: windows
          ? 'For a global install, look for ' +
            name +
            '.cmd in this prefix. Compare it with the shell result.'
          : 'For a global install, compare the shell result with the launcher in this prefix’s bin directory.',
        command: 'npm prefix -g',
      },
    );
    return result('Check the npm shim', 'review');
  }
  if (!app && selected.on_path === false) {
    steps.push({
      ...path,
      offPath: true,
      title: 'Check your terminal',
      text: 'Run this where the command failed. Check aliases and explicit CLI overrides before editing PATH.',
    });
    if (launcherDirectory(data, selected))
      steps.push({
        title: 'Review PATH',
        text:
          (windows
            ? 'Save your user Path in Environment Variables. Check the system Path too.'
            : 'Back up your shell profile.') +
          ' If you trust this installation, include its bin directory in PATH. Avoid app-internal paths. Reopen the terminal and editor, then recheck. Restore the saved settings to undo.',
      });
    return result('Not on PATH', 'review');
  }
  if (!data.probed) {
    steps.push({
      title: 'Confirm versions first',
      text: 'File checks can only give version hints. Review the paths below. If you trust every launcher, run a version check to measure them.',
      probe: true,
    });
  }
  if (localBin || multiple) steps.push(path);
  if (localBin) return result('Project launcher selected', 'review');
  if (!data.probed) {
    if (!multiple) steps.push(path);
    return result('Versions not confirmed', 'neutral');
  }
  const checkFirst = unchanged && !app && !multiple;
  if (checkFirst) steps.push(path);
  if (
    !unchanged &&
    !app &&
    manager &&
    data.automatic_update &&
    !multiple &&
    rows.length === 1 &&
    selected.version
  )
    steps.push({
      title: 'No repair needed for this check',
      text: 'Doctor read the version and found no competing launcher. It did not check the latest release.',
    });
  if (app || (!multiple && rows.some((r) => r.owner))) {
    steps.push({
      title: 'Keep app-managed copies',
      text: app
        ? 'Update this CLI through its parent application. To use a different terminal copy, check your shell path first.'
        : 'No cleanup needed for the app entries. The desktop app updates its own CLI. Leave those files in place even when their versions differ.',
    });
  }
  if (!app && (!manager || !data.automatic_update)) {
    steps.push(installerCheck(data, selected));
  }
  if (
    !app &&
    manager &&
    data.automatic_update &&
    selected.version &&
    !pins.has(rows.indexOf(selected))
  ) {
    const origin =
      manager === 'npm'
        ? 'npm prefix'
        : manager === 'homebrew'
          ? 'Homebrew cask'
          : manager === 'winget'
            ? 'WinGet package'
            : 'native installation';
    steps.push(
      guided
        ? {
            title: 'Review an update',
            update: true,
            preview: true,
            text:
              'Once the shell path matches, choose [u] to preview the update. Check the selected path and ' +
              origin +
              ' before confirming. The tool rechecks the target and verifies the result.',
            command: tool + ' fix ' + agent,
          }
        : {
            title: 'Preview an update',
            preview: true,
            text:
              'Match the plan’s executable to the intended path and confirm the ' +
              origin +
              '. This command makes no changes. Use the original installer for that copy, then verify it below.',
            command: tool + ' plan ' + agent,
          },
    );
  }
  if (pinned)
    steps.push({
      title: 'Use an explicit path',
      text:
        'For entries marked as requiring an override, choose the trusted executable explicitly in your app. Reordering PATH cannot separate two entries in the same directory. Check the AGENT_CLI_' +
        name.toUpperCase() +
        '_PATH override used by this tool.',
    });
  if (reorder) steps.push(switchPath);
  if (!multiple && !checkFirst) steps.push(path);
  if (multiple)
    steps.push({
      title: 'Review cleanup',
      text: 'Keep both if other apps use them. Check editor settings and other shells first. Only remove a confirmed unused copy via its original manager. Never delete bundled files or aliases by hand.',
    });
  if (!app && manager)
    steps.push({
      title: 'Compare with npm latest',
      text: 'Optional online lookup of the official npm package. Native, desktop and other release channels can differ. No report is sent.',
      command:
        "npm view '" +
        (codex ? '@openai/codex' : '@anthropic-ai/claude-code') +
        "@latest' version --registry=https://registry.npmjs.org/",
    });
  steps.push(verify);
  if (older) return result('Older local version selected', 'review');
  if (multiple) return result('Multiple independent installations', 'review');
  if (!app && !manager) return result('Unknown installation source', 'review');
  if (rows.some((r) => !r.version)) return result('Versions not confirmed', 'neutral');
  if (unchanged) return result('Version unchanged', 'neutral');
  if (app && independent.length) return result('App launcher selected', 'review');
  return result(rows.length > 1 ? 'Normal coexistence' : 'Version check passed', 'good');
}

// Only a validated registry goal can extend the guided npm preview. A
// different path, provider or platform must keep its own update instructions.
export function npmGoal(data: DoctorReport, pending?: { before: DoctorReport; goal: Goal }) {
  if (!pending) return;
  const { before, goal } = pending;
  const row = data.launchers.find((r) => r.selected);
  if (
    goal.action === 'update' &&
    goal.minimum &&
    stableVersion(goal.minimum) &&
    before.provider === data.provider &&
    before.os === data.os &&
    before.arch === data.arch &&
    row?.method === 'npm' &&
    goal.target.method === 'npm' &&
    row.path === goal.target.path
  )
    return goal.minimum;
}

export function updateStep(step: Step, minimum?: string): Step {
  return step.update && step.preview && step.command && minimum && stableVersion(minimum)
    ? { ...step, command: step.command + ' --npm-target ' + minimum }
    : step;
}

// Only order measured stable versions. Do not rank metadata, prereleases,
// or arbitrary strings in pasted reports.
export function stableVersion(version: string) {
  return /^(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})$/.test(version);
}
export function compareStable(from: string, to: string) {
  if (!stableVersion(from) || !stableVersion(to)) return null;
  const a = from.split('.').map(BigInt);
  const b = to.split('.').map(BigInt);
  const i = a.findIndex((v, index) => v !== b[index]);
  return i < 0 ? 0 : a[i] > b[i] ? -1 : 1;
}

function versionChange(from: string, to: string) {
  const order = compareStable(from, to);
  if (order === null) return 'Measured version changed';
  return order < 0 ? 'Selected version is lower' : 'Selected version is newer';
}

export function comparison(before: DoctorReport, after: DoctorReport) {
  if (before.provider !== after.provider || before.os !== after.os || before.arch !== after.arch)
    return null;
  const old = before.launchers.find((row) => row.selected);
  const current = after.launchers.find((row) => row.selected);
  const samePath = !!old && !!current && old.path === current.path;
  const path = !current
    ? 'No default now'
    : !old
      ? 'Default found'
      : samePath
        ? 'Same selected path'
        : 'Selected path changed';
  const pathChange =
    samePath &&
    !old.owner &&
    !old.desktop &&
    !current.owner &&
    !current.desktop &&
    old.on_path != null &&
    current.on_path != null &&
    old.on_path !== current.on_path;
  const unchanged = !!(samePath && !pathChange && old.version && old.version === current.version);
  const headline = pathChange
    ? current.on_path
      ? 'Now on PATH'
      : 'No longer on PATH'
    : !old || !current
      ? path
      : !old.version || !current.version
        ? 'Version comparison unavailable'
        : unchanged
          ? 'Same path and version'
          : old.version === current.version
            ? 'Different path, same version'
            : versionChange(old.version, current.version);
  const broken = (d: DoctorReport) =>
    d.launchers.filter((row) => row.problem === 'broken_launcher').length;
  const brokenCount = broken(before);
  const remaining = broken(after);
  const note =
    brokenCount !== remaining
      ? (brokenCount > remaining ? 'Fewer' : 'More') +
        ' broken launchers reported (' +
        brokenCount +
        ' → ' +
        remaining +
        ').'
      : '';
  return {
    headline,
    note,
    unchanged,
    pathChange,
    old,
    current,
    detail: path + ' · Launchers ' + before.launchers.length + ' → ' + after.launchers.length,
  };
}

type Launcher = DoctorReport['launchers'][number];
export type Goal = {
  action: 'switch' | 'update' | 'path' | 'repair';
  target: Launcher;
  minimum?: string;
  // An npm lookup remembers a comparison floor without claiming an update was attempted.
  previewOnly?: boolean;
};

export function installationName(data: DoctorReport, row: Launcher) {
  const names = {
    native: data.provider === 'Codex' ? 'Standalone' : 'Native',
    npm: 'npm',
    homebrew: 'Homebrew',
    winget: 'WinGet',
  };
  return row.method ? names[row.method] : 'Unknown source';
}

// A PATH hit can refer to an alias. Never suggest a directory order for an
// ambiguous path, a project shim, a pinned sibling or an app-internal binary.
function directory(data: DoctorReport, row: Launcher) {
  if (!row.on_path || !measured(row)) return;
  return launcherDirectory(data, row);
}

function measured(row: Launcher) {
  return !!row.version && /^[\dA-Za-z][\dA-Za-z.+-]{0,127}$/.test(row.version);
}

function independentTarget(data: DoctorReport, row: Launcher) {
  const index = data.launchers.indexOf(row);
  return (
    !!row.method &&
    !row.owner &&
    !row.desktop &&
    !row.aliases?.length &&
    !row.problem &&
    !data.findings.some((f) => f.code === 'requires_pin' && f.launcher === index)
  );
}

export function launcherDirectory(data: DoctorReport, row: Launcher) {
  if (!independentTarget(data, row)) return;
  const windows = data.os === 'windows';
  if (!windows && row.path.includes('\\')) return;
  const parts = row.path.split(windows ? /[\\/]/ : '/');
  const root = parts[0];
  if (windows ? !/^(?:[A-Za-z]:|~)$/.test(root) : data.os !== 'macos' || (root && root !== '~'))
    return;
  if (
    parts.length < 3 ||
    parts
      .slice(1)
      .some(
        (part) =>
          !part ||
          part === '.' ||
          part === '..' ||
          /\.app$|^node_modules$|[\p{C}\p{Zl}\p{Zp}]/iu.test(part) ||
          part.includes(windows ? ';' : ':'),
      )
  )
    return;
  const file = parts.pop()!;
  const name = data.provider === 'Codex' ? 'codex' : 'claude';
  if (windows ? ![name + '.exe', name + '.cmd'].includes(file.toLowerCase()) : file !== name)
    return;
  return parts.join(windows ? '\\' : '/');
}

// Only fixed, familiar directories have copyable tests. A pasted path is
// never shell syntax, even if the report claims the CLI was measured.
export function pathTest(data: DoctorReport, row: Launcher) {
  const dir = launcherDirectory(data, row);
  if (!dir) return;
  const windows = data.os === 'windows';
  const lookup = shellLookup(data);
  const directories = new Map([
    ['~/.local/bin', '$HOME/.local/bin'],
    ['~/bin', '$HOME/bin'],
    ['~/.npm-global/bin', '$HOME/.npm-global/bin'],
    ['/opt/homebrew/bin', '/opt/homebrew/bin'],
    ['/usr/local/bin', '/usr/local/bin'],
  ]);
  const winDirs = new Map([
    ['~\\.local\\bin', '$HOME\\.local\\bin'],
    ['~\\bin', '$HOME\\bin'],
    ['~\\appdata\\roaming\\npm', '$HOME\\AppData\\Roaming\\npm'],
  ]);
  const literal = windows ? winDirs.get(dir.toLowerCase()) : directories.get(dir);
  const exportLine =
    literal &&
    (windows ? '$env:Path = "' + literal + ';$env:Path"' : 'export PATH="' + literal + ':$PATH"');
  return { dir, windows, exportLine, command: exportLine && exportLine + '\n' + lookup };
}

export function reliableSelection(data: DoctorReport) {
  return (
    !data.selection_problem &&
    !data.findings.some(
      (f) =>
        f.severity === 'error' ||
        ['desktop_unverified', 'probe_failed', 'probe_unavailable'].includes(f.code),
    ) &&
    !data.launchers.some((r) => r.problem || (r.desktop && !r.owner))
  );
}

export function pathChoices(data: DoctorReport) {
  const current = data.launchers.find((r) => r.selected);
  if (!current || !data.probed || !reliableSelection(data)) return;
  const from = directory(data, current);
  if (!from) return;
  const alternatives = data.launchers.flatMap((row) => {
    const to = directory(data, row);
    if (!to || to.toLowerCase() === from.toLowerCase()) return [];
    const newer =
      data.findings.some((f) => f.code === 'older_selected_version') &&
      compareStable(current.version!, row.version!) === 1;
    return [{ row, to, newer }];
  });
  if (alternatives.length) return { current, from, alternatives };
}

export type Change = NonNullable<ReturnType<typeof comparison>>;

// A recheck describes the new report only. The shell still needs an independent check.
export function outcome(before: DoctorReport, after: DoctorReport, goal?: Goal) {
  const change = comparison(before, after);
  // An online lookup alone is never evidence of a repair attempt, even if the
  // new report shows another installation or an unrelated diagnostic.
  if (goal?.previewOnly) return change ? 'preview' : null;
  if (!change) return goal ? 'mismatch' : null;
  const { current, old, pathChange } = change;
  const missed = goal ? 'missed' : null;
  if (!current || !reliableSelection(after)) return missed;
  if (!old || goal?.action === 'repair') {
    const broken = before.launchers.find((row) => row.path === current.path);
    if (
      (goal && (goal.action !== 'repair' || goal.target.path !== current.path)) ||
      broken?.problem !== 'broken_launcher' ||
      broken.owner ||
      broken.desktop ||
      (broken.method && broken.method !== current.method) ||
      !independentTarget(after, current)
    )
      return missed;
    const direct = current.on_path && launcherDirectory(after, current);
    if (!direct && !npmShimPrefix(after, current)) return missed;
    if (!after.probed) return goal ? 'unmeasured' : null;
    return measured(current) ? 'repaired' : missed;
  }
  if (!after.probed) {
    if (
      goal &&
      current.on_path &&
      current.path === goal.target.path &&
      (!goal.target.method || current.method === goal.target.method) &&
      launcherDirectory(after, current)
    )
      return 'unmeasured';
    return missed;
  }
  if (!directory(after, current)) return missed;
  if (goal && (current.path !== goal.target.path || current.method !== goal.target.method))
    return 'missed';
  if (goal?.action === 'update') {
    if (goal.minimum) {
      const reached = compareStable(goal.minimum, current.version!);
      if (reached === null || reached < 0) return 'missed';
    }
    return old.version &&
      compareStable(old.version, current.version!) === 1 &&
      old.path === current.path
      ? 'updated'
      : 'missed';
  }
  if (pathChange && (!goal || goal.action === 'path') && old.method === current.method)
    return 'restored';
  if (goal?.action === 'path') return 'missed';
  const peer = pathChoices(before)?.alternatives.find(
    ({ row }) =>
      row.path === current.path && row.method === current.method && row.version === current.version,
  );
  if (peer && (goal || peer.newer)) return 'switched';
  return missed;
}

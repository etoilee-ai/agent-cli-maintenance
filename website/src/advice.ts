import type { DoctorReport } from '../../npm/protocol';

// The npm wrapper gained interactive repair in the stable 0.6.1 release.
export function supportsFix(version: string): boolean {
  if (!/^\d+\.\d+\.\d+$/.test(version)) return false;
  const [major, minor, patch] = version.split('.').map(Number);
  return major > 0 || minor > 6 || (minor === 6 && patch >= 1);
}

export type Step = { title: string; text: string; command?: string; probe?: boolean };
export type Advice = { status: string; tone: 'good' | 'review' | 'bad' | 'neutral'; steps: Step[] };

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
    command: windows ? 'Get-Command ' + name + ' -All' : 'type -a ' + name,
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
  const reorder = rows.some(
    (row, i) => !project(row.path) && !pins.has(i) && !row.selected && !row.desktop && !row.owner,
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
        text: 'Choose [c] first to check whether a broken link can be backed up. If prompted, confirm [v] only if you trust every launcher it lists. It runs each one to check versions. Once the selected launcher passes, choose [c] again. A backup requires separate confirmation.',
        command: tool + ' fix ' + agent,
      });
    return result(failed ? 'Launcher needs review' : 'No usable default', 'bad');
  }
  const app = !!(selected.owner || selected.desktop);
  const manager = selected.method;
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
    steps.push({
      title: 'Confirm the installer',
      text: 'Review the selected path and its original installer. Follow that installer’s instructions for manual updates.',
    });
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
            text:
              'Once the shell path matches, choose [u] to preview the update. Check the selected path and ' +
              origin +
              ' before confirming. The tool rechecks the target and verifies the result.',
            command: tool + ' fix ' + agent,
          }
        : {
            title: 'Preview an update',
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

// Only order measured stable versions. Do not rank metadata, prereleases,
// or arbitrary strings in pasted reports.
function versionChange(from: string, to: string) {
  const stable = /^(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})$/;
  if (!stable.test(from) || !stable.test(to)) return 'Measured version changed';
  const a = from.split('.').map(BigInt);
  const b = to.split('.').map(BigInt);
  const i = a.findIndex((v, index) => v !== b[index]);
  return a[i] > b[i] ? 'Selected version is lower' : 'Selected version is newer';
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
  const unchanged = !!(samePath && old.version && old.version === current.version);
  const headline =
    !old || !current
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
        ' broken launchers reported (' + brokenCount + ' → ' + remaining + ').'
      : unchanged
        ? 'Expected a newer version? Check that you updated this path.'
        : '';
  return {
    headline,
    note,
    unchanged,
    old,
    current,
    detail: path + ' · Launchers ' + before.launchers.length + ' → ' + after.launchers.length,
  };
}

import { t } from './locale.ts';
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
export type Advice = {
  status: string;
  checkedNpmVersion?: string;
  tone: 'good' | 'review' | 'bad' | 'neutral';
  steps: Step[];
};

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
      title: t(`${manager} not found`, `未找到 ${manager}`),
      text: t(
        `Check ${manager} in the same terminal. Restore access to it before updating.`,
        `在同一终端中检查 ${manager}。恢复访问后再更新。`,
      ),
      command: data.os === 'windows' ? 'Get-Command ' + manager + ' -All' : 'type -a ' + manager,
    };
  }
  if (data.manual_reason === 'requires_elevation')
    return {
      title: t('Administrator required', '需要管理员权限'),
      text: t(
        'Ask an administrator to update this system installation with its original installer.',
        '请管理员使用原安装工具更新这份系统级安装。',
      ),
    };
  if (data.manual_reason === 'custom_path')
    return {
      title: t('Check the custom path', '检查自定义路径'),
      text:
        t('Compare the first result with AGENT_CLI_', '更新前，请将第一条结果与 AGENT_CLI_') +
        (data.provider === 'Codex' ? 'CODEX' : 'CLAUDE') +
        t('_PATH before updating.', '_PATH 进行对比。'),
      command: shellLookup(data),
    };
  return {
    title: t('Confirm the installer', '确认安装方式'),
    text: t(
      'Check the first path. Update that copy with its original installer.',
      '核对第一条路径，用原安装工具更新对应的 CLI。',
    ),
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
    title: t('Confirm in a new terminal', '在新终端中确认'),
    text: t(
      'Check the first result. If an alias, function or different path comes first, review your shell settings.',
      '核对第一条结果。如果别名、函数或其他路径排在前面，请检查 Shell 设置。',
    ),
    command: shellLookup(data),
  };
  const prefix = npmShimPrefix(data, selected);
  if (prefix)
    lookup.text = t(
      `Confirm the first result is the npm shim in ${prefix} and it launches ${selected.path}.`,
      `确认第一条结果是 ${prefix} 中的 npm 转发脚本，且它启动的是 ${selected.path}。`,
    );
  else if (restored)
    lookup.text = t(
      `Check that the first result matches ${selected.path}.`,
      `确认第一条结果与 ${selected.path} 一致。`,
    );
  if (restored) return [lookup];
  return [
    lookup,
    {
      title: t('Confirm the version', '确认版本'),
      text: t(
        `Run this only if you trust that path. If the version matches ${selected.version}, you’re done.`,
        `请确认路径可信后再运行。若版本为 ${selected.version}，则验证完成。`,
      ),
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
  const failed =
    has('probe_failed') || has('probe_unavailable') || rows.some((row) => row.problem);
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
    title: t('Check the shell path', '检查 Shell 查找路径'),
    text: localBin
      ? t(
          'Doctor selected a project launcher. npx may put it ahead of your usual CLI. Compare the first result in your original terminal with the selected path before changing anything.',
          'Doctor 选中了项目内的启动器。npx 可能将它排在你常用的 CLI 之前。做任何改动前，请在原终端中将第一条结果与选中的路径对比。',
        )
      : t(
          'In the affected terminal, compare the first result with the path selected by Doctor. Aliases, npx and editor settings can change which copy runs.',
          '在出现问题的终端中，将第一条结果与 Doctor 选中的路径对比。别名、npx 和编辑器设置都可能改变实际运行的版本。',
        ),
    command: shellLookup(data),
  };
  const verify: Step = {
    title: t('Verify the result', '验证结果'),
    text: t(
      'Open a fresh terminal. Once you trust the selected path, check its version, then recheck below and compare the two reports.',
      '打开新终端。确认路径可信后，查看版本，再在下方重新检查并对比两次报告。',
    ),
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
    title: t('Switch the default', '切换默认启动器'),
    text:
      (windows
        ? t(
            'In Environment Variables, save your user Path and move the preferred trusted bin directory earlier. Check system Path priority too.',
            '在“环境变量”中备份用户 Path，将想优先使用的可信 bin 目录前移。同时检查系统 Path 的优先级。',
          )
        : t(
            'Save your shell profile, then put the preferred trusted bin directory before competing entries in PATH.',
            '备份 Shell 配置文件，再把想优先使用的可信 bin 目录移到 PATH 中其他同名命令所在目录之前。',
          )) +
      t(
        ' Avoid app-internal paths. Restart the terminal and editor. Restore the old order to undo.',
        '请勿使用应用内部路径。重启终端和编辑器。如需撤销，请恢复原来的顺序。',
      ),
    command: path.command,
  };
  if (untrusted) {
    steps.push(
      {
        title: t('Check the publisher first', '先核实发布者'),
        text: t(
          'Verify the app’s source and location before running any launcher. Recheck with Check versions off until you trust every entry.',
          '运行任何启动器前，请核实应用来源和位置。在确认所有条目可信之前，请取消勾选“检查版本”再复查。',
        ),
      },
      path,
    );
    return result(t('Unverified desktop app', '桌面应用尚未验证'), 'bad');
  }
  if (!rows.length && (!data.selection_problem || data.selection_problem === 'missing_cli')) {
    steps.push(
      {
        title: t('Preview installation', '预览安装'),
        text: guided
          ? t(
              'Check your shell path first if you already installed this CLI. Choose [i] in the same terminal to preview the source and location. Confirm only if you trust the search paths. The preview may check a newly available CLI’s version.',
              '如果已经安装了这个 CLI，请先检查 Shell 查找路径。在同一终端选择 [i] 预览来源和位置。仅在信任搜索路径时确认。预览过程中可能会检查新发现的 CLI 版本。',
            )
          : t(
              'Check the publisher, source and location. This requests a plan and may check an existing CLI’s version. Trust the path first. If you already installed this CLI, check the shell path first.',
              '核对发布者、来源和位置。此命令会请求安装方案，也可能检查已有 CLI 的版本，请先确认路径可信。如果已经安装，请先检查 Shell 查找路径。',
            ),
        command: tool + (guided ? ' fix ' : ' install-plan ') + agent,
      },
      path,
      verify,
    );
    return result(t('No installation found', '未找到安装'), 'neutral');
  }
  if (!selected || data.selection_problem || failed) {
    steps.push(
      {
        title: t('Review the affected launcher', '检查有问题的启动器'),
        text:
          data.selection_problem === 'invalid_override'
            ? t(
                'Correct the explicit CLI path or remove its override before changing PATH.',
                '修改 PATH 前，请修正显式指定的 CLI 路径，或移除该设置。',
              )
            : t(
                'Review the flagged paths below. Repair the affected installation through its original installer or parent app. A failed version check alone does not prove the installation is broken.',
                '检查下方标记的路径。通过原安装工具或所属应用修复对应的安装。仅凭版本检查失败无法判定安装已损坏。',
              ),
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
        title: t('Review broken links', '检查失效链接'),
        cleanup: true,
        text: t(
          'Choose [c] first to check whether a broken link can be backed up. If prompted, confirm [v] only if you trust every launcher it lists. It runs each one to check versions. Once the selected launcher passes, choose [c] again. A backup requires separate confirmation.',
          '先选择 [c] 检查能否备份失效链接。如果出现提示，请仅在信任列出的所有启动器时确认 [v]，它会逐个运行启动器以检查版本。选中的启动器通过检查后，再次选择 [c]。备份需要单独确认。',
        ),
        command: tool + ' fix ' + agent,
      });
    return result(
      failed
        ? t('Launcher needs review', '启动器需要检查')
        : t('No usable default', '没有可用的默认启动器'),
      'bad',
    );
  }
  const app = !!(selected.owner || selected.desktop);
  const manager = selected.method;
  if (!app && !localBin && insidePackage(selected)) {
    steps.push(
      {
        title: t('Check the npm launcher', '检查 npm 启动器'),
        text: t(
          'Check the first shell result. The npm shim can be on PATH even when the package executable is not. Keep node_modules off PATH.',
          '查看 Shell 的第一条结果。即使包内可执行文件不在 PATH 中，npm 的转发脚本也可能在。请勿将 node_modules 加入 PATH。',
        ),
        command: shellLookup(data),
      },
      {
        title: t('Check the npm prefix', '检查 npm 安装前缀'),
        text: windows
          ? t(
              `For a global install, look for ${name}.cmd in this prefix. Compare it with the shell result.`,
              `如果是全局安装，请在此前缀下查找 ${name}.cmd，与 Shell 结果对比。`,
            )
          : t(
              'For a global install, compare the shell result with the launcher in this prefix’s bin directory.',
              '如果是全局安装，请将 Shell 结果与该前缀下 bin 目录中的启动器对比。',
            ),
        command: 'npm prefix -g',
      },
    );
    // A measured package version does not prove which shim the shell runs.
    if (
      data.probed &&
      manager === 'npm' &&
      rows.length === 1 &&
      !selected.aliases?.length &&
      measured(selected) &&
      npmShimPrefix(data, selected) &&
      data.findings.length === 0
    )
      return {
        ...result(t('Version check passed', '版本检查成功'), 'neutral'),
        checkedNpmVersion: selected.version!,
      };
    return result(t('Check the npm shim', '检查 npm 转发脚本'), 'review');
  }
  if (!app && selected.on_path === false) {
    steps.push({
      ...path,
      offPath: true,
      title: t('Check your terminal', '检查终端'),
      text: t(
        'Run this where the command failed. Check aliases and explicit CLI overrides before editing PATH.',
        '在命令失败的终端中运行此命令。编辑 PATH 前，请检查别名和显式指定的 CLI 路径。',
      ),
    });
    if (launcherDirectory(data, selected))
      steps.push({
        title: t('Review PATH', '检查 PATH'),
        text:
          (windows
            ? t(
                'Save your user Path in Environment Variables. Check the system Path too.',
                '在“环境变量”中备份用户 Path。同时检查系统 Path。',
              )
            : t('Back up your shell profile.', '备份 Shell 配置文件。')) +
          t(
            ' If you trust this installation, include its bin directory in PATH. Avoid app-internal paths. Reopen the terminal and editor, then recheck. Restore the saved settings to undo.',
            '如果信任这份安装，请把它的 bin 目录加入 PATH。请勿使用应用内部路径。重新打开终端和编辑器后再检查。如需撤销，请恢复备份的设置。',
          ),
      });
    return result(t('Not on PATH', '不在 PATH 中'), 'review');
  }
  if (!data.probed) {
    steps.push({
      title: t('Confirm versions first', '先确认版本'),
      text: t(
        'File checks can only give version hints. Review the paths below. If you trust every launcher, run a version check to measure them.',
        '仅检查文件只能推测版本。请查看下方路径，确认每个启动器都可信后，再运行版本检查以获取实际版本。',
      ),
      probe: true,
    });
  }
  if (localBin || multiple) steps.push(path);
  if (localBin) return result(t('Project launcher selected', '选中了项目内的启动器'), 'review');
  if (!data.probed) {
    if (!multiple) steps.push(path);
    return result(t('Versions not confirmed', '尚未确认版本'), 'neutral');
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
      title: t('No repair needed for this check', '本次检查未发现需要修复的问题'),
      text: t(
        'Doctor read the version and found no competing launcher. It did not check the latest release.',
        'Doctor 已读取版本，未发现其他可能冲突的启动器。本次未查询最新发布版本。',
      ),
    });
  if (app || (!multiple && rows.some((r) => r.owner))) {
    steps.push({
      title: t('Keep app-managed copies', '保留由应用管理的 CLI'),
      text: app
        ? t(
            'Update this CLI through its parent application. To use a different terminal copy, check your shell path first.',
            '请通过所属应用更新此 CLI。如果想在终端使用单独安装的版本，请先检查 Shell 查找路径。',
          )
        : t(
            'No cleanup needed for the app entries. The desktop app updates its own CLI. Leave those files in place even when their versions differ.',
            '无需清理这些应用条目。桌面应用会自行更新其 CLI。即使版本不同，也请保留这些文件。',
          ),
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
        ? t('npm prefix', 'npm 安装前缀')
        : manager === 'homebrew'
          ? 'Homebrew cask'
          : manager === 'winget'
            ? t('WinGet package', 'WinGet 软件包')
            : t('native installation', '原生安装');
    steps.push(
      guided
        ? {
            title: t('Review an update', '查看更新方案'),
            update: true,
            preview: true,
            text: t(
              `Only run launchers you trust. Follow the prompts to preview the update. If needed, press d for Details and choose Preview update. Check the path and ${origin}, then type UPDATE to proceed or press Enter to cancel.`,
              `只运行可信的启动器。按终端提示预览更新，若未看到预览选项，按 d 打开 Details，选择 Preview update。核对路径及安装来源（${origin}）后，输入 UPDATE 执行更新，或直接按回车键取消。`,
            ),
            command: tool + ' fix ' + agent,
          }
        : {
            title: t('Preview an update', '预览更新'),
            preview: true,
            text:
              t(
                'Match the plan’s executable to the intended path and confirm the ',
                '将方案中的可执行文件与预期路径对比，并确认',
              ) +
              origin +
              t(
                '. This command makes no changes. Use the original installer for that copy, then verify it below.',
                '。此命令不会更改任何内容。请使用原安装工具更新，再在下方验证。',
              ),
            command: tool + ' plan ' + agent,
          },
    );
  }
  if (pinned)
    steps.push({
      title: t('Use an explicit path', '显式指定路径'),
      text:
        t(
          'For entries marked as requiring an override, choose the trusted executable explicitly in your app. Reordering PATH cannot separate two entries in the same directory. Check the AGENT_CLI_',
          '对于标记为需要指定路径的条目，请在应用中明确选择可信的可执行文件。调整 PATH 无法区分同一目录中的两个条目。请检查此工具使用的 AGENT_CLI_',
        ) +
        name.toUpperCase() +
        t('_PATH override used by this tool.', '_PATH 设置。'),
    });
  if (reorder) steps.push(switchPath);
  if (!multiple && !checkFirst) steps.push(path);
  if (multiple)
    steps.push({
      title: t('Review cleanup', '检查清理方案'),
      text: t(
        'Keep both if other apps use them. Check editor settings and other shells first. Only remove a confirmed unused copy via its original manager. Never delete bundled files or aliases by hand.',
        '如果其他应用仍在使用，请保留两份安装。先检查编辑器设置和其他 Shell。确认某份安装不再使用后，才可通过原安装工具移除。切勿手动删除内置文件或别名。',
      ),
    });
  if (!app && manager)
    steps.push({
      title: t('Compare with npm latest', '与 npm 最新版对比'),
      text: t(
        'Optional online lookup of the official npm package. Native, desktop and other release channels can differ. No report is sent.',
        '可选择联网查询官方 npm 包。原生安装、桌面应用和其他渠道的版本可能不同。不会发送报告。',
      ),
      command:
        "npm view '" +
        (codex ? '@openai/codex' : '@anthropic-ai/claude-code') +
        "@latest' version --registry=https://registry.npmjs.org/",
    });
  steps.push(verify);
  if (older) return result(t('Older local version selected', '选中了较旧的本地版本'), 'review');
  if (multiple)
    return result(t('Multiple independent installations', '存在多份独立安装'), 'review');
  if (!app && !manager) return result(t('Unknown installation source', '安装来源未知'), 'review');
  if (rows.some((r) => !r.version))
    return result(t('Versions not confirmed', '尚未确认版本'), 'neutral');
  if (unchanged) return result(t('Version unchanged', '版本未变'), 'neutral');
  if (app && independent.length)
    return result(t('App launcher selected', '选中了应用内的启动器'), 'review');
  return result(
    rows.length > 1
      ? t('Normal coexistence', '多份安装正常共存')
      : t('Version check passed', '版本检查通过'),
    'good',
  );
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
  if (order === null) return t('Measured version changed', '实测版本已变化');
  return order < 0
    ? t('Selected version is lower', '选中的版本更低')
    : t('Selected version is newer', '选中的版本更新');
}

export function comparison(before: DoctorReport, after: DoctorReport) {
  if (before.provider !== after.provider || before.os !== after.os || before.arch !== after.arch)
    return null;
  const old = before.launchers.find((row) => row.selected);
  const current = after.launchers.find((row) => row.selected);
  const samePath = !!old && !!current && old.path === current.path;
  const path = !current
    ? t('No default now', '当前没有默认启动器')
    : !old
      ? t('Default found', '已找到默认启动器')
      : samePath
        ? t('Same selected path', '选中的路径未变')
        : t('Selected path changed', '选中的路径已变化');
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
      ? t('Now on PATH', '已加入 PATH')
      : t('No longer on PATH', '已不在 PATH 中')
    : !old || !current
      ? path
      : !old.version || !current.version
        ? t('Version comparison unavailable', '无法对比版本')
        : unchanged
          ? t('Same path and version', '路径和版本均未变化')
          : old.version === current.version
            ? t('Different path, same version', '路径不同，版本相同')
            : versionChange(old.version, current.version);
  const broken = (d: DoctorReport) =>
    d.launchers.filter((row) => row.problem === 'broken_launcher').length;
  const brokenCount = broken(before);
  const remaining = broken(after);
  const note =
    brokenCount !== remaining
      ? t(
          `${brokenCount > remaining ? 'Fewer' : 'More'} broken launchers reported (${brokenCount} → ${remaining}).`,
          `损坏的启动器数量${brokenCount > remaining ? '减少' : '增加'}（${brokenCount} → ${remaining}）。`,
        )
      : '';
  return {
    headline,
    note,
    unchanged,
    pathChange,
    old,
    current,
    detail:
      path +
      t(' · Launchers ', ' · 启动器数量 ') +
      before.launchers.length +
      ' → ' +
      after.launchers.length,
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
    native: data.provider === 'Codex' ? t('Standalone', '独立安装') : t('Native', '原生安装'),
    npm: 'npm',
    homebrew: 'Homebrew',
    winget: 'WinGet',
  };
  return row.method ? names[row.method] : t('Unknown source', '来源未知');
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
      row.path === current.path &&
      row.method === current.method &&
      row.version === current.version,
  );
  if (peer && (goal || peer.newer)) return 'switched';
  return missed;
}

import { t } from './locale.ts';
import type { DoctorLauncher, DoctorReport } from '../../npm/protocol';
import {
  stableVersion,
  updateStep,
  confirmationSteps,
  installationName,
  installerCheck,
  compareStable,
  type Advice,
  type Goal,
  type Step,
} from './advice';
import { guide } from './guide';
import { shellChoice, testPath } from './shell';
import { add, instructions } from './presentation';
import { groupLaunchers, sharedEvidence } from './report';
import { npmLatest, type Result } from './results';

const paths = {
  ok: 'M5 12l4 4L19 6',
  update: 'M12 15V3m-5 5 5-5 5 5M4 15v5h16v-5',
  path: 'M11 3q1-2 2 0l9 16q1 2-1 2H3q-2 0-1-2zM12 9v4m0 4v.1',
  choose: 'M3 7h18l-4-4m4 4-4 4M21 17H3l4 4m-4-4 4-4',
  broken: 'M6 6l12 12M6 18 18 6',
  terminal: 'M4 3h16q2 0 2 2v14q0 2-2 2H4q-2 0-2-2V5q0-2 2-2M7 9l3 3-3 3m6 0h4',
  folder: 'M2 5q0-2 2-2h5l3 4h8q2 0 2 2v10q0 2-2 2H4q-2 0-2-2zM2 10h20',
  app: 'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2M3 9h18M9 9v12',
  link: 'M10 5l2-2a6 6 0 0 1 9 9l-2 2m-5 5-2 2a6 6 0 0 1-9-9l2-2M3 3l4 4m10 10 4 4',
  box: 'M12 2 2 7v10l10 5 10-5V7zM2 7l10 5 10-5M12 12v10M7 4.5l10 5V14',
  arrow: 'M3 12h18l-6-6m6 6-6 6',
  refresh: 'M21 4v6h-6m6 0a9 9 0 1 0-2 8',
  down: 'M6 9l6 6 6-6',
};
function icon(parent: HTMLElement, name: keyof typeof paths) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(svg.namespaceURI, 'path');
  path.setAttribute('d', paths[name]);
  svg.append(path);
  parent.append(svg);
}

function row(
  parent: HTMLElement,
  source: keyof typeof paths,
  name: string,
  path: string,
  version?: string | null,
  badge?: 'Selected' | 'Verified' | 'Newer',
) {
  const item = add(parent, 'div', '', 'result-item ' + source);
  icon(add(item, 'span', '', 'result-source'), source);
  const copy = add(item, 'div', '');
  const title = add(copy, 'div', '', 'result-name');
  add(title, 'strong', name);
  if (badge)
    add(
      title,
      'span',
      t(badge, { Selected: '已选中', Newer: '较新版本', Verified: '已验证' }[badge]),
      'result-tag ' + badge.toLowerCase(),
    );
  add(copy, source === 'app' ? 'small' : 'code', path);
  if (version) add(item, 'code', 'v' + version, 'result-version');
}

type Handlers = {
  unchanged: boolean;
  finish: () => void;
  remember: (goal?: Goal) => void;
  details: (back: () => void) => void;
  recheck: (goal?: Goal) => void;
};

export function overview(
  root: HTMLElement,
  state: Result,
  data: DoctorReport,
  plan: Advice,
  sample: boolean,
  actions: Handlers,
) {
  const preview = plan.steps.find((s) => s.preview);
  const name = data.provider;
  let back = home;
  const more = () => actions.details(back);
  function button(label: string, click: () => void, style = 'quiet') {
    const btn = add(root, 'button', label, style);
    btn.type = 'button';
    btn.onclick = click;
    return btn;
  }
  function primary(label: string, click: () => void, arrow = true) {
    const btn = button(label, click, 'pill primary result-action');
    if (arrow) icon(btn, 'arrow');
    return btn;
  }
  function heading(
    title: string,
    mark?: 'ok' | 'path' | 'update' | 'choose' | 'broken',
    verifying = false,
  ) {
    root.replaceChildren();
    root.className = 'report compact' + (mark ? '' : ' followup');
    if (sample) add(root, 'small', t('Example', '示例'), 'demo-flag');
    if (mark) {
      if (state.kind !== 'verify')
        button(
          actions.unchanged && (state.kind === 'ready' || state.kind === 'coexist')
            ? t('View changes', '查看变化')
            : t('View full report', '查看完整报告'),
          more,
          'quiet report-link',
        );
      icon(add(root, 'div', '', 'result-mark ' + mark), mark);
    } else if (verifying) button(t('View changes', '查看变化'), more, 'back');
    else button(t('← Back', '← 返回'), () => back(), 'back');
    const h = add(root, 'h2', title);
    h.tabIndex = -1;
    h.focus({ preventScroll: true });
    root.scrollIntoView({ block: 'start' });
  }
  function listing() {
    return add(root, 'div', '', 'result-list');
  }
  function installation(
    list: HTMLElement,
    launcher: DoctorLauncher,
    badge?: 'Selected' | 'Newer' | 'Verified',
  ) {
    const source =
      state.kind === 'path' ? 'folder' : launcher.method === 'npm' ? 'box' : 'terminal';
    row(list, source, installationName(data, launcher), launcher.path, launcher.version, badge);
  }
  function note(text: string) {
    add(root, 'p', text, 'result-note');
  }
  function step(s: Step) {
    add(root, 'h3', s.title);
    instructions(root, s, sample);
  }
  function finish() {
    primary(
      sample ? t('Check my setup', '检查本机安装') : t('Start new check', '开始新检查'),
      actions.finish,
      false,
    );
  }
  function recheck(goal?: Goal) {
    if (sample) finish();
    else primary(t('Recheck setup', '重新检查'), () => actions.recheck(goal));
  }
  function home() {
    back = home;
    if (state.kind === 'incomplete' || state.kind === 'available') {
      const { selected, minimum, previous } = state;
      const available = state.kind === 'available';
      heading(
        available ? t('Ready to update', '可以更新') : t('Update incomplete', '更新未完成'),
        available ? 'update' : 'path',
      );
      const change = compareStable(previous, selected.version!);
      if (available) add(root, 'code', selected.path, 'entry-path');
      else
        note(
          change === 1
            ? t(`${name} upgraded from ${previous}.`, `${name} 已从 ${previous} 升级。`)
            : change === 0
              ? t('Version unchanged.', '版本未变。')
              : t('Previous version · ', '上次版本 · ') + previous,
        );
      const diff = add(listing(), 'div', '', 'version-diff goal-diff');
      for (const [label, version, target] of [
        [t('Current', '当前版本'), selected.version!],
        [t('Target', '目标版本'), minimum, true],
      ] as const) {
        if (target) icon(diff, 'arrow');
        const cell = add(diff, 'div', '');
        add(cell, 'small', label);
        add(cell, 'code', version);
      }
      primary(
        preview
          ? available
            ? t('Preview update', '预览更新')
            : t('Review npm update', '查看 npm 更新方案')
          : t('Review installer', '检查安装工具'),
        () => update(selected, minimum),
      );
      button(t('Recheck against ', '对照目标版本复查 · ') + minimum, () => actions.recheck());
    } else if (state.kind === 'broken') {
      heading(
        state.selected && !state.selected.problem
          ? t('One launcher is broken', '有一个启动器已损坏')
          : name + t(' can’t start', ' 无法启动'),
        'broken',
      );
      row(listing(), 'link', t('Broken launcher', '损坏的启动器'), state.broken.path);
      primary(t('Review repair', '查看修复方案'), () => {
        heading(t('Review repair', '查看修复方案'));
        add(root, 'code', state.broken.path, 'entry-path');
        const cleanup = plan.steps.find((s) => s.cleanup);
        if (cleanup) step(cleanup);
        else {
          add(
            root,
            'p',
            t(
              'Repair or reinstall this copy with its original installer. Reopen your terminal and check the path.',
              '请使用原安装工具修复或重新安装这份 CLI。重新打开终端并检查路径。',
            ),
          );
          const [lookup] = confirmationSteps(data, state.broken, true);
          instructions(root, lookup, sample);
        }
        recheck(
          !state.selected || state.selected.problem
            ? { action: 'repair', target: state.broken }
            : undefined,
        );
      });
      note(t('No files will be changed.', '不会更改任何文件。'));
    } else if (state.kind === 'path') {
      heading(name + t(' is off PATH', ' 不在 PATH 中'), 'path');
      installation(listing(), state.selected);
      primary(t('Fix PATH', '修复 PATH'), () => {
        heading(t('Fix PATH', '修复 PATH'));
        testPath(root, data, state.selected, () =>
          actions.recheck({ action: 'path', target: state.selected }),
        );
      });
      note(t(`Your terminal may not find ${name}.`, `终端可能找不到 ${name}。`));
    } else if (state.kind === 'choose') {
      const choices = state.choices;
      heading(
        choices.alternatives.some((a) => a.newer)
          ? t('Older version selected', '选中了较旧版本')
          : t('Multiple installations found', '发现多份安装'),
        'choose',
      );
      const list = listing();
      installation(list, choices.current, 'Selected');
      for (const alt of choices.alternatives)
        installation(list, alt.row, alt.newer ? 'Newer' : undefined);
      primary(t('Choose a version', '选择版本'), () => {
        heading(t('Check the shell path', '检查 Shell 查找路径'));
        if (sample) instructions(root, plan.steps[0], true);
        let goal: Goal | undefined;
        guide(
          root,
          data,
          choices,
          plan.steps.find((s) => s.update),
          sample,
          (g) => {
            goal = g;
          },
          () => actions.recheck(goal),
          actions.finish,
        );
        if (sample) finish();
      });
      button(
        sample ? t('Check my setup', '检查本机安装') : t('Keep current version', '保留当前版本'),
        actions.finish,
      );
    } else if (state.kind === 'verify') {
      verify(state.selected, state.success);
    } else {
      const shared = state.kind === 'coexist';
      heading(
        shared ? t('No conflicts found', '未发现冲突') : name + t(' is ready', ' 已就绪'),
        'ok',
      );
      const list = listing();
      installation(list, state.selected, shared ? 'Selected' : undefined);
      if (shared)
        for (const group of groupLaunchers(data)) {
          if (!group.rows[0].owner) continue;
          row(
            list,
            'app',
            group.name,
            t('Updates with ', '随应用更新 · ') + group.name,
            sharedEvidence(group.rows)?.version,
          );
        }
      if (sample) finish();
      else {
        if (actions.unchanged) note(t('Same path and version', '路径和版本均未变化'));
        const target = state.selected;
        const label =
          target.method === 'npm' && target.version && stableVersion(target.version)
            ? shared
              ? t('Check for CLI updates', '检查 CLI 更新')
              : t('Check for updates', '检查更新')
            : t('Review ', '查看 ') +
              (target.method === 'native'
                ? t('native', '原生安装')
                : installationName(data, target)) +
              t(' update', ' 更新方案');
        const check = primary(label, () => checkUpdate(target, check));
        button(t('Start new check', '开始新检查'), actions.finish, 'quiet restart');
      }
    }
  }

  function update(target: DoctorLauncher, minimum?: string) {
    if (!preview) {
      const check = installerCheck(data, target);
      heading(check.title);
      add(root, 'code', target.path, 'entry-path');
      instructions(root, check, false, t('Copy check command', '复制检查命令'));
      button(
        t('Recheck setup', '重新检查'),
        () => actions.recheck(),
        check.command ? 'quiet' : 'pill primary result-action',
      );
      if (minimum)
        button(t('I updated · Verify version', '已更新，验证版本'), () =>
          actions.recheck({ action: 'update', target, minimum }),
        );
      return;
    }
    heading(t('Preview update', '预览更新'));
    add(root, 'code', target.path, 'entry-path');
    const panel = document.createElement('div');
    panel.hidden = true;
    const next = () => actions.recheck({ action: 'update', target, minimum });
    shellChoice(
      root,
      data,
      target,
      (active) => {
        panel.hidden = !active;
      },
      () => actions.recheck(),
    );
    root.append(panel);
    instructions(panel, updateStep(preview, minimum), false);
    panel.append(primary(t('I updated · Verify version', '已更新，验证版本'), next));
  }

  async function checkUpdate(target: DoctorLauncher, check: HTMLButtonElement) {
    if (target.method !== 'npm' || !target.version || !stableVersion(target.version))
      return update(target);
    check.disabled = true;
    check.textContent = t('Checking npm…', '正在查询 npm…');
    try {
      const { pkg, version, order } = await npmLatest(
        name,
        target.version,
        AbortSignal.timeout(10000),
      );
      // Restart, report navigation and a new analysis can all race the request.
      if (!check.isConnected) return;
      back = home;
      actions.remember(
        order === 1
          ? { action: 'update', target, minimum: version, previewOnly: true }
          : undefined,
      );
      if (order !== 1) {
        heading(
          order === 0
            ? t('Up to date', '已是最新版本')
            : t('Ahead of npm latest', '高于 npm 最新版'),
          'ok',
        );
        installation(listing(), target);
        finish();
        button(t('Back to result', '返回结果'), home);
        return;
      }
      function available() {
        back = available;
        heading(t('Update available', '有可用更新'), 'update');
        const list = listing();
        const pkgName = add(list, 'div', '', 'package-name');
        icon(pkgName, 'box');
        add(pkgName, 'code', pkg);
        const diff = add(list, 'div', '', 'version-diff');
        add(diff, 'code', 'v' + target.version);
        icon(diff, 'arrow');
        add(diff, 'code', 'v' + version);
        primary(
          preview ? t('Preview update', '预览更新') : t('Review installer', '检查安装工具'),
          () => update(target, version),
        );
        note(t('Nothing changes until you confirm.', '确认前不会进行任何更改。'));
        button(t('Back to result', '返回结果'), home);
      }
      available();
    } catch {
      if (!check.isConnected) return;
      check.disabled = false;
      check.textContent = t('Retry npm check', '重新查询 npm');
      const message = root.querySelector('.result-note') ?? add(root, 'p', '', 'result-note');
      message.textContent = t(
        'Couldn’t compare stable versions. Your installation is unchanged.',
        '无法对比稳定版本。你的安装未发生变化。',
      );
    }
  }

  function verify(
    target: DoctorLauncher,
    success: Extract<Result, { kind: 'verify' }>['success'],
  ) {
    const titles = {
      restored: name + t(' is back on PATH', ' 已重新加入 PATH'),
      repaired: name + t(' is ready', ' 已就绪'),
      switched: t('Switch verified', '已验证切换结果'),
      updated: t('Update verified', '已验证更新结果'),
    };
    const verified = () => {
      back = verified;
      heading(titles[success], 'ok');
      installation(listing(), target, 'Verified');
      if (data.findings.some((f) => f.code === 'older_selected_version'))
        note(t('A newer local copy is also available.', '本机还有一份更新的安装。'));
      primary(t('Finish', '完成'), actions.finish, false);
      icon(button(t('View changes', '查看变化'), more), 'down');
    };
    heading(t('Confirm in a new terminal', '在新终端中确认'), undefined, true);
    const [, version] = confirmationSteps(data, target, success === 'restored');
    const panel = document.createElement('div');
    panel.hidden = true;
    shellChoice(
      root,
      data,
      target,
      (active) => {
        if (active && !version) verified();
        else panel.hidden = !active;
      },
      () => actions.recheck(),
    );
    if (version) {
      root.append(panel);
      instructions(panel, version, false);
      panel.append(primary(t('I see ', '我看到的版本是 ') + target.version, verified, false));
      const retry = button(t('Different version · Recheck', '版本不同，重新检查'), () =>
        actions.recheck(),
      );
      panel.append(retry);
    }
  }
  home();
}

import { t } from './locale.ts';
import type { DoctorLauncher, DoctorReport } from '../../npm/protocol';
import {
  confirmationSteps,
  installationName,
  npmShimPrefix,
  pathChoices,
  pathTest,
} from './advice';
import { add, instructions } from './presentation';

function action(parent: HTMLElement, label: string, click: () => void, secondary = false) {
  const btn = add(parent, 'button', label, secondary ? 'quiet' : 'pill primary result-action');
  btn.type = 'button';
  btn.onclick = click;
  return btn;
}

export function testPath(
  parent: HTMLElement,
  data: DoctorReport,
  target: DoctorLauncher,
  recheck: () => void,
) {
  const test = pathTest(data, target);
  const [lookup] = confirmationSteps(data, target, true);
  const windows = data.os === 'windows';
  const shim = npmShimPrefix(data, target);
  const dir = shim || test?.dir;
  const panel = add(parent, 'section', '', 'path-test');
  const title = add(
    panel,
    'h3',
    windows
      ? t('Test PATH in PowerShell', '在 PowerShell 中测试 PATH')
      : t('Test PATH in zsh or bash', '在 zsh 或 bash 中测试 PATH'),
  );
  if (dir) {
    const row = add(panel, 'div', '', 'dir-row');
    add(row, 'span', t('Directory to check', '待检查的目录'));
    add(row, 'code', dir);
  }
  if (test?.command) {
    instructions(
      panel,
      {
        title: title.textContent!,
        command: test.command,
        text: t(
          'This session only. Trust this directory first. Other commands can change too.',
          '仅对当前会话生效。请先确认该目录可信。其他命令也可能受到影响。',
        ),
      },
      false,
      t('Copy test command', '复制测试命令'),
    );
    add(panel, 'p', t('Expected first result', '预期的第一条结果'), 'shell-note');
    add(panel, 'code', target.path, 'entry-path');
  } else {
    title.textContent = t('Check the shell settings', '检查 Shell 设置');
    instructions(
      panel,
      {
        ...lookup,
        text: shim
          ? t(
              'Check the npm shim in this prefix. Keep node_modules off PATH.',
              '检查此前缀下的 npm 转发脚本。请勿将 node_modules 加入 PATH。',
            )
          : dir
            ? t(
                'Check aliases and overrides. Test the trusted directory first in a temporary shell.',
                '检查别名和显式指定的路径。先在临时 Shell 中测试可信目录。',
              )
            : t(
                'Check aliases, overrides and your installer before editing PATH.',
                '编辑 PATH 前，请检查别名、显式指定的路径和安装工具。',
              ),
      },
      false,
    );
  }
  if (dir) {
    const save = add(panel, 'details', '', 'save-path');
    add(
      save,
      'summary',
      test?.command
        ? t('It worked · Show how to save', '测试成功，查看保存方法')
        : t('Review PATH settings', '检查 PATH 设置'),
    );
    if (windows) {
      add(
        save,
        'p',
        t(
          'Open Environment Variables → User variables → Path → Edit. Save the old order. Add or move the trusted folder first. Check system Path priority too.',
          '打开“环境变量 → 用户变量 → Path → 编辑”。保存原有顺序。将可信的文件夹添加或移至第一位。同时检查系统 Path 的优先级。',
        ),
      );
    } else {
      add(
        save,
        'p',
        t(
          'Back up ~/.zshrc (zsh) or ~/.bash_profile (bash login shell). Put the trusted directory first in PATH after other PATH settings.',
          '备份 ~/.zshrc（zsh）或 ~/.bash_profile（bash 登录 Shell）。在其他 PATH 设置之后加入配置，让可信目录排在 PATH 最前面。',
        ),
      );
      if (test?.exportLine) add(save, 'code', test.exportLine, 'entry-path');
    }
    add(
      save,
      'p',
      t(
        'Reopen the terminal and editor. To undo, restore your backup and reopen them.',
        '重新打开终端和编辑器。如需撤销，请恢复备份并再次打开它们。',
      ),
    );
  }
  action(panel, t('Recheck setup →', '重新检查 →'), recheck, !!test?.command);
  title.tabIndex = -1;
  title.focus({ preventScroll: true });
  panel.scrollIntoView({ block: 'nearest' });
}

// An alternative shell result cannot authorize an update or finish verification.
export function shellChoice(
  parent: HTMLElement,
  data: DoctorReport,
  target: DoctorLauncher,
  matched: (active: boolean) => void,
  recheck: () => void,
  keep?: () => void,
) {
  const [lookup] = confirmationSteps(data, target, false);
  const prefix = npmShimPrefix(data, target);
  const field = add(parent, 'fieldset', '', 'shell-picker');
  add(field, 'legend', t('Which path comes first?', '哪条路径排在第一位？'));
  instructions(field, { ...lookup, text: prefix ? lookup.text : '' }, false);
  const help = add(parent, 'div', '', 'shell-help');
  const name = 'shell-' + document.querySelectorAll('.shell-picker').length;
  function option(
    label: string,
    path?: string,
    kind: 'match' | 'other' | 'missing' | 'alias' = 'other',
    alternative?: DoctorLauncher,
    newer?: boolean,
  ) {
    const line = add(field, 'label', '');
    const radio = add(line, 'input', '');
    radio.type = 'radio';
    radio.name = name;
    add(line, 'span', label);
    if (path) add(line, 'code', path);
    radio.onchange = () => {
      help.replaceChildren();
      matched(kind === 'match');
      if (kind === 'match') return;
      // Only the chooser can accept a different copy. Never treat it as a
      // match in an update preview or a post-update verification.
      if (keep && alternative) {
        const heading = add(
          help,
          'h3',
          newer
            ? t('Your shell uses the newer version', 'Shell 正在使用更新的版本')
            : t('Your shell uses another copy', 'Shell 正在使用另一份安装'),
        );
        const list = add(help, 'div', '', 'result-list');
        for (const [source, row] of [
          [t('Terminal', '终端'), alternative],
          ['Doctor', target],
        ] as const) {
          const item = add(list, 'div', '', 'result-item shell-version');
          const detail = add(item, 'div', '');
          add(detail, 'strong', source + ' · ' + installationName(data, row));
          add(detail, 'code', row.path);
          add(
            item,
            'code',
            row.version!,
            'result-version' + (newer && row === alternative ? ' good' : ''),
          );
        }
        action(
          help,
          t('Keep ', '保留 ') + installationName(data, alternative) + ' ' + alternative.version,
          keep,
        );
        action(
          help,
          t('Review ', '查看 ') +
            installationName(data, target) +
            ' ' +
            target.version +
            t(' instead', ' 的切换方案'),
          () => {
            help.replaceChildren();
            testPath(help, data, target, recheck);
          },
          true,
        );
        heading.tabIndex = -1;
        heading.focus({ preventScroll: true });
        help.scrollIntoView({ block: 'nearest' });
        return;
      }
      if (kind === 'alias') {
        add(
          help,
          'p',
          t(
            'Check aliases, functions and explicit CLI overrides in the affected shell. Reopen it after any change.',
            '检查出现问题的 Shell 中的别名、函数和显式指定的 CLI 路径。修改后请重新打开 Shell。',
          ),
        );
      }
      action(
        help,
        kind === 'missing'
          ? t('Fix PATH →', '修复 PATH →')
          : t('Review PATH order →', '检查 PATH 顺序 →'),
        () => {
          help.replaceChildren();
          if (path) {
            add(
              help,
              'p',
              t(
                'The shell finds this copy before your target',
                'Shell 会先找到这份安装，再找到目标版本',
              ),
            );
            add(help, 'code', path, 'entry-path');
          }
          testPath(help, data, target, recheck);
        },
      );
    };
  }
  option(
    prefix
      ? t('npm shim', 'npm 转发脚本')
      : installationName(data, target) + t(' · Target', ' · 目标'),
    prefix || target.path,
    'match',
  );
  for (const { row, newer } of pathChoices(data)?.alternatives ?? [])
    option(installationName(data, row), row.path, 'other', row, newer);
  option(t('Other path or alias', '其他路径或别名'), undefined, 'alias');
  option(t('Command not found', '找不到命令'), undefined, 'missing');
}

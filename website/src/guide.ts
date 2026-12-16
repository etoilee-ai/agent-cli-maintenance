import { t } from './locale.ts';
import type { DoctorReport } from '../../npm/protocol';
import { installationName, type Goal, type pathChoices, type Step } from './advice';
import { shellChoice } from './shell';
import { add, instructions } from './presentation';

export function progress(parent: HTMLElement, stage: number) {
  const steps = add(parent, 'ol', '', 'journey');
  for (const [index, label] of [
    t('Choose', '选择'),
    t('Review', '核对'),
    t('Verify', '验证'),
  ].entries()) {
    const item = add(steps, 'li', '');
    if (index + 1 === stage) item.setAttribute('aria-current', 'step');
    add(item, 'span', index + 1 < stage ? '✓' : String(index + 1));
    add(item, 'strong', label);
  }
}

type Choices = NonNullable<ReturnType<typeof pathChoices>>;

export function guide(
  parent: HTMLElement,
  data: DoctorReport,
  { current, from, alternatives }: Choices,
  update: Step | undefined,
  sample: boolean,
  setGoal: (goal?: Goal) => void,
  recheck: () => void,
  finish?: () => void,
) {
  const name = installationName(data, current);
  const windows = data.os === 'windows';
  const area = document.createElement('section');
  area.className = 'choices';
  area.hidden = true;
  function toggle(active: boolean) {
    setGoal();
    area.hidden = !active;
    if (active) choose();
    else area.replaceChildren();
  }
  if (sample) {
    const label = add(parent, 'label', '', 'match');
    const box = add(label, 'input', '');
    box.type = 'checkbox';
    add(
      label,
      'span',
      t('Preview choices for these example paths', '预览这些示例路径的可选方案'),
    );
    box.onchange = () => toggle(box.checked);
  } else shellChoice(parent, data, current, toggle, recheck, finish);
  parent.append(area);

  function button(label: string, style: string, click: () => void) {
    const action = add(area, 'button', label, style);
    action.type = 'button';
    action.onclick = click;
    return action;
  }
  function title(text: string) {
    const heading = add(area, 'h3', text);
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
    area.scrollIntoView({ block: 'start' });
  }
  function choose() {
    setGoal();
    area.replaceChildren();
    progress(area, 1);
    title(t('Which copy do you want to use?', '你想使用哪一份？'));
    const inventory = add(area, 'div', '', 'inventory');
    for (const { row, newer } of [{ row: current, newer: false }, ...alternatives]) {
      const item = add(inventory, 'div', '');
      add(item, 'strong', installationName(data, row));
      if (row.selected || newer)
        add(
          item,
          'small',
          row.selected ? t('Current', '当前版本') : t('Newer', '较新版本'),
          row.selected ? 'active' : 'good',
        );
      add(item, 'code', row.version!, 'measured');
      add(item, 'code', row.path, 'entry-path');
    }
    function option(
      icon: string,
      label: string,
      text: string,
      click: () => void,
      preferred = false,
    ) {
      const action = button('', preferred ? 'choice preferred' : 'choice', click);
      add(action, 'span', icon).ariaHidden = 'true';
      add(action, 'strong', label);
      add(action, 'small', text);
      add(action, 'b', '→').ariaHidden = 'true';
    }
    for (const alternative of alternatives) {
      const { row, to, newer } = alternative;
      option(
        '⇄',
        t('Use ', '使用 ') + installationName(data, row) + ' ' + row.version,
        t('Give ', '优先使用 ') +
          to +
          t(' priority. Keep both installations.', '，保留两份安装。'),
        () => review(alternative),
        newer && alternatives.length === 1,
      );
    }
    if (update)
      option(
        '↑',
        t('Update ', '更新 ') + name,
        t('Preview an update to the copy you already use.', '预览当前使用的 CLI 的更新方案。'),
        () => review(),
      );
    option(
      'Ⅱ',
      t('Keep the current setup', '保留当前设置'),
      t('Leave your installations and PATH as they are.', '保持现有安装和 PATH 不变。'),
      () => {
        area.replaceChildren();
        title(t('Keep both installations', '保留两份安装'));
        add(
          area,
          'p',
          t(
            'No changes needed. Your terminal will keep using the current copy.',
            '无需更改。终端会继续使用当前版本。',
          ),
        );
        if (finish && !sample) button(t('Done', '完成'), 'pill primary', finish);
        button(t('Back to choices', '返回选择'), 'pill', choose);
      },
    );
  }
  function review(alternative?: Choices['alternatives'][number]) {
    area.replaceChildren();
    progress(area, 2);
    const target = alternative?.row ?? current;
    if (alternative) {
      const { to } = alternative;
      title(t('Use ', '使用 ') + installationName(data, target) + ' ' + target.version);
      add(
        area,
        'p',
        t(
          'You’ll change PATH yourself. Check both trusted directories in your shell first.',
          '请自行修改 PATH。先在 Shell 中核对两个目录，确保都可信。',
        ),
      );
      const order = add(area, 'div', '', 'compare');
      for (const [label, first, second] of [
        [t('Current order', '当前顺序'), from, to],
        [t('Preferred order', '预期顺序'), to, from],
      ]) {
        const col = add(order, 'div', '');
        add(col, 'strong', label);
        add(col, 'code', '1. ' + first);
        add(col, 'code', '2. ' + second);
      }
      const list = add(area, 'ol', '', 'directions');
      add(
        list,
        'li',
        windows
          ? t(
              'In Environment Variables, save your user Path and check system Path priority.',
              '在“环境变量”中备份用户 Path，并检查系统 Path 的优先级。',
            )
          : t(
              'Back up your shell profile and save the current PATH order.',
              '备份 Shell 配置文件并保存当前 PATH 顺序。',
            ),
      );
      add(
        list,
        'li',
        t(
          `Move ${to} before ${from}. Other commands in both folders can also change.`,
          `将 ${to} 移到 ${from} 之前。两个目录中的其他命令也可能受到影响。`,
        ),
      );
      add(
        list,
        'li',
        t(
          'Reopen the terminal and editor. Run the shell check above and confirm the preferred path comes first.',
          '重新打开终端和编辑器。运行上方的 Shell 检查命令，确认预期的路径排在第一位。',
        ),
      );
      add(
        area,
        'p',
        t(
          'To undo, restore the saved settings and reopen your terminal.',
          '如需撤销，请恢复备份的设置并重新打开终端。',
        ),
      );
    } else if (update) {
      title(t('Update ', '更新 ') + name);
      add(area, 'code', current.path, 'entry-path');
      instructions(area, update, sample);
      if (!sample)
        add(
          area,
          'p',
          t(
            'Only type UPDATE after confirming the target in the terminal.',
            '请先在终端确认更新目标，再输入 UPDATE。',
          ),
        );
    }
    button(t('Back to choices', '返回选择'), 'pill', choose);
    if (!sample) {
      setGoal({ action: alternative ? 'switch' : 'update', target });
      button(
        alternative
          ? t('Recheck setup →', '重新检查 →')
          : t('I updated · Verify version →', '已更新，验证版本 →'),
        'pill primary',
        recheck,
      );
    }
  }
}

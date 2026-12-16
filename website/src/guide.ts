import type { DoctorReport } from '../../npm/protocol';
import { installationName, type Goal, type pathChoices, type Step } from './advice';
import { shellChoice } from './shell';
import { add, instructions } from './presentation';

export function progress(parent: HTMLElement, stage: number) {
  const steps = add(parent, 'ol', '', 'journey');
  for (const [index, label] of ['Choose', 'Review', 'Verify'].entries()) {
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
    add(label, 'span', 'Preview choices for these example paths');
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
    title('Which copy do you want to use?');
    const inventory = add(area, 'div', '', 'inventory');
    for (const { row, newer } of [{ row: current, newer: false }, ...alternatives]) {
      const item = add(inventory, 'div', '');
      add(item, 'strong', installationName(data, row));
      if (row.selected || newer)
        add(item, 'small', row.selected ? 'Current' : 'Newer', row.selected ? 'active' : 'good');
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
        'Use ' + installationName(data, row) + ' ' + row.version,
        'Give ' + to + ' priority. Keep both installations.',
        () => review(alternative),
        newer && alternatives.length === 1,
      );
    }
    if (update)
      option('↑', 'Update ' + name, 'Preview an update to the copy you already use.', () =>
        review(),
      );
    option('Ⅱ', 'Keep the current setup', 'Leave your installations and PATH as they are.', () => {
      area.replaceChildren();
      title('Keep both installations');
      add(area, 'p', 'No changes needed. Your terminal will keep using the current copy.');
      if (finish && !sample) button('Done', 'pill primary', finish);
      button('Back to choices', 'pill', choose);
    });
  }
  function review(alternative?: Choices['alternatives'][number]) {
    area.replaceChildren();
    progress(area, 2);
    const target = alternative?.row ?? current;
    if (alternative) {
      const { to } = alternative;
      title('Use ' + installationName(data, target) + ' ' + target.version);
      add(
        area,
        'p',
        'You’ll change PATH yourself. Check both trusted directories in your shell first.',
      );
      const order = add(area, 'div', '', 'compare');
      for (const [label, first, second] of [
        ['Current order', from, to],
        ['Preferred order', to, from],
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
          ? 'In Environment Variables, save your user Path and check system Path priority.'
          : 'Back up your shell profile and save the current PATH order.',
      );
      add(
        list,
        'li',
        'Move ' + to + ' before ' + from + '. Other commands in both folders can also change.',
      );
      add(
        list,
        'li',
        'Reopen the terminal and editor. Run the shell check above and confirm the preferred path comes first.',
      );
      add(area, 'p', 'To undo, restore the saved settings and reopen your terminal.');
    } else if (update) {
      title('Update ' + name);
      add(area, 'code', current.path, 'entry-path');
      instructions(area, update, sample);
      if (!sample) add(area, 'p', 'Only type UPDATE after confirming the target in the terminal.');
    }
    button('Back to choices', 'pill', choose);
    if (!sample) {
      setGoal({ action: alternative ? 'switch' : 'update', target });
      button(
        alternative ? 'Recheck setup →' : 'I updated · Verify version →',
        'pill primary',
        recheck,
      );
    }
  }
}

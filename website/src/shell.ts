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
  const title = add(panel, 'h3', windows ? 'Test PATH in PowerShell' : 'Test PATH in zsh or bash');
  if (dir) {
    const row = add(panel, 'div', '', 'dir-row');
    add(row, 'span', 'Directory to check');
    add(row, 'code', dir);
  }
  if (test?.command) {
    instructions(
      panel,
      {
        title: title.textContent!,
        command: test.command,
        text: 'This session only. Trust this directory first. Other commands can change too.',
      },
      false,
      'Copy test command',
    );
    add(panel, 'p', 'Expected first result', 'shell-note');
    add(panel, 'code', target.path, 'entry-path');
  } else {
    title.textContent = 'Check the shell settings';
    instructions(
      panel,
      {
        ...lookup,
        text: shim
          ? 'Check the npm shim in this prefix. Keep node_modules off PATH.'
          : dir
            ? 'Check aliases and overrides. Test the trusted directory first in a temporary shell.'
            : 'Check aliases, overrides and your installer before editing PATH.',
      },
      false,
    );
  }
  if (dir) {
    const save = add(panel, 'details', '', 'save-path');
    add(save, 'summary', test?.command ? 'It worked · Show how to save' : 'Review PATH settings');
    if (windows) {
      add(
        save,
        'p',
        'Open Environment Variables → User variables → Path → Edit. Save the old order. Add or move the trusted folder first. Check system Path priority too.',
      );
    } else {
      add(
        save,
        'p',
        'Back up ~/.zshrc (zsh) or ~/.bash_profile (bash login shell). Put the trusted directory first in PATH after other PATH settings.',
      );
      if (test?.exportLine) add(save, 'code', test.exportLine, 'entry-path');
    }
    add(save, 'p', 'Reopen the terminal and editor. To undo, restore your backup and reopen them.');
  }
  action(panel, 'Recheck setup →', recheck, !!test?.command);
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
  add(field, 'legend', 'Which path comes first?');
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
          newer ? 'Your shell uses the newer version' : 'Your shell uses another copy',
        );
        const list = add(help, 'div', '', 'result-list');
        for (const [source, row] of [
          ['Terminal', alternative],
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
          'Keep ' + installationName(data, alternative) + ' ' + alternative.version,
          keep,
        );
        action(
          help,
          'Review ' + installationName(data, target) + ' ' + target.version + ' instead',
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
          'Check aliases, functions and explicit CLI overrides in the affected shell. Reopen it after any change.',
        );
      }
      action(help, kind === 'missing' ? 'Fix PATH →' : 'Review PATH order →', () => {
        help.replaceChildren();
        if (path) {
          add(help, 'p', 'The shell finds this copy before your target');
          add(help, 'code', path, 'entry-path');
        }
        testPath(help, data, target, recheck);
      });
    };
  }
  option(
    prefix ? 'npm shim' : installationName(data, target) + ' · Target',
    prefix || target.path,
    'match',
  );
  for (const { row, newer } of pathChoices(data)?.alternatives ?? [])
    option(installationName(data, row), row.path, 'other', row, newer);
  option('Other path or alias', undefined, 'alias');
  option('Command not found', undefined, 'missing');
}

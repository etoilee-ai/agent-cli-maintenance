import type { DoctorLauncher, DoctorReport } from '../../npm/protocol';
import {
  stableVersion,
  confirmationSteps,
  installationName,
  npmShimPrefix,
  type Advice,
  type Goal,
  type Step,
} from './advice';
import { confirmPath, guide } from './guide';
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
  if (badge) add(title, 'span', badge, 'result-tag ' + badge.toLowerCase());
  add(copy, source === 'app' ? 'small' : 'code', path);
  if (version) add(item, 'code', 'v' + version, 'result-version');
}

type Handlers = {
  finish: () => void;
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
    if (sample) add(root, 'small', 'Example', 'demo-flag');
    if (mark) {
      const info = button('•••', more, 'result-more');
      info.title = 'View full report';
      info.setAttribute('aria-label', info.title);
      icon(add(root, 'div', '', 'result-mark ' + mark), mark);
    } else if (verifying) button('View changes', more, 'back');
    else button('← Back', () => back(), 'back');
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
    primary(sample ? 'Check my setup' : 'Done', actions.finish, false);
  }
  function recheck(goal?: Goal) {
    if (sample) finish();
    else primary('Recheck setup', () => actions.recheck(goal));
  }
  function home() {
    back = home;
    if (state.kind === 'broken') {
      heading(
        state.selected && !state.selected.problem
          ? 'One launcher is broken'
          : name + ' can’t start',
        'broken',
      );
      row(listing(), 'link', 'Broken launcher', state.broken.path);
      primary('Review repair', () => {
        heading('Review repair');
        add(root, 'code', state.broken.path, 'entry-path');
        const cleanup = plan.steps.find((s) => s.cleanup);
        if (cleanup) step(cleanup);
        else {
          add(
            root,
            'p',
            'Repair or reinstall this copy with its original installer. Reopen your terminal and check the path.',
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
      note('No files will be changed.');
    } else if (state.kind === 'path') {
      heading(name + ' is off PATH', 'path');
      installation(listing(), state.selected);
      primary('Fix PATH', () => {
        heading('Fix PATH');
        add(root, 'code', state.selected.path, 'entry-path');
        for (const s of plan.steps) step(s);
        recheck({ action: 'path', target: state.selected });
      });
      note('Your terminal may not find ' + name + '.');
    } else if (state.kind === 'choose') {
      const choices = state.choices;
      heading(
        choices.alternatives.some((a) => a.newer)
          ? 'Older version selected'
          : 'Multiple installations found',
        'choose',
      );
      const list = listing();
      installation(list, choices.current, 'Selected');
      for (const alt of choices.alternatives)
        installation(list, alt.row, alt.newer ? 'Newer' : undefined);
      primary('Choose a version', () => {
        heading('Check the shell path');
        instructions(root, plan.steps[0], sample);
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
      button(sample ? 'Check my setup' : 'Keep current version', actions.finish);
    } else if (state.kind === 'verify') {
      verify(state.selected, state.success);
    } else {
      const shared = state.kind === 'coexist';
      heading(shared ? 'No conflicts found' : name + ' is ready', 'ok');
      const list = listing();
      installation(list, state.selected, shared ? 'Selected' : undefined);
      if (shared)
        for (const group of groupLaunchers(data)) {
          if (!group.rows[0].owner) continue;
          row(
            list,
            'app',
            group.name,
            'Updates with ' + group.name,
            sharedEvidence(group.rows)?.version,
          );
        }
      finish();
      if (!sample) {
        const label = shared ? 'Check for CLI updates' : 'Check for updates';
        const check = button('', () => checkUpdate(state.selected, check));
        icon(check, 'refresh');
        add(check, 'span', label);
      }
    }
  }

  function update(target: DoctorLauncher, minimum?: string) {
    heading('Preview update');
    add(root, 'code', target.path, 'entry-path');
    if (!preview) {
      add(root, 'p', 'Check for updates with the original installer for this path.');
      recheck(minimum ? { action: 'update', target, minimum } : undefined);
      return;
    }
    const [lookup] = confirmationSteps(data, target, false);
    step(lookup);
    const matched = confirmPath(root, target.path);
    const panel = add(root, 'div', '');
    panel.hidden = true;
    instructions(panel, preview, false);
    const next = primary('Recheck setup', () =>
      actions.recheck({ action: 'update', target, minimum }),
    );
    next.hidden = true;
    matched.onchange = () => {
      panel.hidden = next.hidden = !matched.checked;
    };
  }

  async function checkUpdate(target: DoctorLauncher, check: HTMLButtonElement) {
    if (target.method !== 'npm' || !target.version || !stableVersion(target.version))
      return update(target);
    check.disabled = true;
    check.textContent = 'Checking npm…';
    try {
      const { pkg, version, order } = await npmLatest(
        name,
        target.version,
        AbortSignal.timeout(10000),
      );
      // Done, report navigation and a new analysis can all race the request.
      if (!check.isConnected) return;
      back = home;
      if (order !== 1) {
        heading(order === 0 ? 'Up to date' : 'Ahead of npm latest', 'ok');
        installation(listing(), target);
        finish();
        button('Back to result', home);
        return;
      }
      function available() {
        back = available;
        heading('Update available', 'update');
        const list = listing();
        const pkgName = add(list, 'div', '', 'package-name');
        icon(pkgName, 'box');
        add(pkgName, 'code', pkg);
        const diff = add(list, 'div', '', 'version-diff');
        add(diff, 'code', 'v' + target.version);
        icon(diff, 'arrow');
        add(diff, 'code', 'v' + version);
        primary(preview ? 'Preview update' : 'Review installer', () => update(target, version));
        note('Nothing changes until you confirm.');
        button('Back to result', home);
      }
      available();
    } catch {
      if (!check.isConnected) return;
      check.disabled = false;
      check.textContent = 'Retry npm check';
      const message = root.querySelector('.result-note') ?? add(root, 'p', '', 'result-note');
      message.textContent = 'Couldn’t compare stable versions. Your installation is unchanged.';
    }
  }

  function verify(target: DoctorLauncher, success: Extract<Result, { kind: 'verify' }>['success']) {
    const titles = {
      restored: name + ' is back on PATH',
      repaired: name + ' is ready',
      switched: 'Switch verified',
      updated: 'Update verified',
    };
    const verified = () => {
      back = verified;
      heading(titles[success], 'ok');
      installation(listing(), target, 'Verified');
      if (data.findings.some((f) => f.code === 'older_selected_version'))
        note('A newer local copy is also available.');
      primary('Finish', actions.finish, false);
      icon(button('View changes', more), 'down');
    };
    heading('Confirm in a new terminal', undefined, true);
    const [lookup, version] = confirmationSteps(data, target, success === 'restored');
    instructions(root, lookup, false);
    const prefix = npmShimPrefix(data, target);
    const matched = confirmPath(root, prefix ? 'the npm shim in ' + prefix : target.path);
    if (!version) {
      matched.onchange = () => {
        if (matched.checked) verified();
      };
    } else {
      const panel = add(root, 'div', '');
      panel.hidden = true;
      instructions(panel, version, false);
      const confirm = primary('I see ' + target.version, verified, false);
      confirm.hidden = true;
      matched.onchange = () => {
        panel.hidden = confirm.hidden = !matched.checked;
      };
    }
  }
  home();
}

import type { DoctorLauncher, DoctorReport } from '../../npm/protocol';
import {
  advice,
  comparison,
  insidePackage,
  npmGoal,
  updateStep,
  type Step,
  outcome,
  pathChoices,
  type Goal,
  type Change,
} from './advice';
import { add, instructions } from './presentation';
import { guide } from './guide';
import { overview } from './overview';
import { resultFor } from './results';
import { agents, pageUrl, site, type Agent } from './site';
import { pageLocale, t } from './locale';
import {
  aliasPage,
  diagnosis,
  entryName,
  groupLaunchers,
  evidence,
  issues,
  manual,
  messages,
  parseReport,
  ReportMismatch,
  TerminalSummary,
  sizeError,
  tooLarge,
  sharedEvidence,
} from './report';

const { providers, url } = site(pageLocale);
const checker = document.querySelector<HTMLElement>('.checker')!;
let agent = checker.dataset.agent as Agent;
let product = providers[agent];
const form = document.querySelector('form')!;
const input = document.querySelector('textarea')!;
const paste = document.querySelector<HTMLButtonElement>('#paste')!;
const manualPaste = document.querySelector<HTMLButtonElement>('#manual-paste')!;
let readId = 0;
const error = document.querySelector<HTMLElement>('.alert')!;
const results = document.querySelector<HTMLElement>('#results')!;
const report = results.querySelector<HTMLElement>('.report')!;
const previous = document.querySelector<HTMLDetailsElement>('#previous')!;
const archive = document.querySelector<HTMLElement>('#archive')!;
const clear = document.querySelector<HTMLButtonElement>('#clear')!;
const rerun = document.querySelector<HTMLElement>('#rerun')!;
const analyzeButton = document.querySelector<HTMLButtonElement>('#analyze')!;
const analyzeLabel = analyzeButton.textContent!;
let suggestedAgent: Agent | undefined;
const copyLink = document.querySelector<HTMLButtonElement>('#copy-link')!;
const reset = document.querySelector<HTMLButtonElement>('#reset')!;
const recheck = document.querySelector<HTMLButtonElement>('#recheck')!;
let lastReport: DoctorReport | undefined;
let pending: { before: DoctorReport; goal: Goal } | undefined;
const command = document.querySelector<HTMLElement>('#command')!;
const probe = document.querySelector<HTMLInputElement>('#probe')!;
const probeOn = document.querySelector<HTMLElement>('#probe-on')!;
const probeOff = document.querySelector<HTMLElement>('#probe-off')!;
const copy = document.querySelector<HTMLButtonElement>('#copy')!;

function example(): DoctorReport {
  const claude = agent === 'claude-code';
  const [first, second] = product.paths;
  const owner = claude ? 'Claude Desktop' : 'ChatGPT';
  return {
    provider: product.provider,
    os: 'macos',
    arch: 'aarch64',
    probed: true,
    selection_problem: null,
    automatic_update: true,
    manual_reason: null,
    launchers: [
      {
        method: 'native',
        path: first[1],
        on_path: true,
        selected: true,
        version: first[2],
        problem: null,
        owner: null,
      },
      {
        method: claude ? 'homebrew' : 'npm',
        path: second[1],
        on_path: true,
        selected: false,
        version: second[2],
        problem: null,
        owner: null,
      },
      {
        method: null,
        path: claude
          ? '~/Library/Application Support/Claude/claude-code/2.1.90/example/claude.app/Contents/MacOS/claude'
          : '/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex',
        selected: false,
        version: second[2],
        problem: null,
        owner,
        desktop: {
          kind: 'native',
          maintenance: 'parent_application',
          publisher: claude ? null : 'openai',
          claude_desktop: claude
            ? { layout: 'download', publisher: 'anthropic', declared_version: second[2] }
            : null,
        },
      },
      {
        method: null,
        path: claude
          ? '~/Library/Application Support/Claude/claude-code-fixed/a/claude.app/Contents/MacOS/claude'
          : '/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex',
        selected: false,
        version: second[2],
        problem: null,
        owner,
        desktop: {
          kind: claude ? 'native' : 'wrapper',
          maintenance: 'parent_application',
          publisher: claude ? null : 'openai',
          claude_desktop: claude
            ? { layout: 'fixed', publisher: 'anthropic', declared_version: second[2] }
            : null,
        },
      },
    ],
    findings: [
      { code: 'multiple_launchers', severity: 'info', launcher: null },
      { code: 'different_versions', severity: 'info', launcher: null },
      { code: 'older_selected_version', severity: 'warning', launcher: null },
      { code: 'app_managed', severity: 'info', launcher: 2 },
      { code: 'app_managed', severity: 'info', launcher: 3 },
    ],
  };
}

function versionLabel(
  parent: HTMLElement,
  first: ReturnType<typeof sharedEvidence>,
  probed: boolean,
) {
  const box = add(parent, 'span', '', 'version-info');
  if (!first) {
    add(box, 'span', t('See versions', '查看版本'));
    return;
  }
  add(
    box,
    'code',
    first.version ? 'v' + first.version : t('Unknown', '未知'),
    first.source === 'Probed' ? 'good' : '',
  );
  if (first.source !== 'Probed')
    add(
      box,
      'small',
      first.version
        ? first.source
        : probed
          ? t('Unavailable', '无法获取')
          : t('Probe to check', '请运行版本检查'),
    );
}

function launcherDetails(
  parent: HTMLElement,
  row: DoctorLauncher,
  data: DoctorReport,
  grouped: boolean,
  separateVersions: boolean,
) {
  const item = add(parent, 'div', '', 'entry');
  const label = add(item, 'div', '', 'entry-label');
  if (row.desktop || grouped) add(label, 'strong', entryName(row));
  if (grouped && row.selected) add(label, 'span', t('Selected', '已选中'), 'active');
  if (row.on_path)
    add(
      label,
      'span',
      row.aliases?.length
        ? t('On PATH directly or via alias', '直接或通过别名出现在 PATH 中')
        : t('On PATH', '在 PATH 中'),
    );
  else if (row.on_path === false && !row.desktop && !row.owner)
    add(
      label,
      'span',
      insidePackage(row)
        ? t('Package executable', '包内可执行文件')
        : t('Not on PATH', '不在 PATH 中'),
      insidePackage(row) ? '' : 'bad',
    );
  if (separateVersions) versionLabel(label, evidence(row), data.probed);
  add(item, 'code', row.path || t('No path available', '没有可用路径'), 'entry-path');
  if (row.aliases?.length) {
    const aliases = row.aliases;
    const list = add(item, 'div', '');
    const more = add(item, 'button', '', 'more-aliases');
    more.type = 'button';
    let offset = 0;
    function nextPage() {
      const { items, remaining } = aliasPage(aliases, offset);
      for (const alias of items)
        add(list, 'code', t('Alias · ', '别名 · ') + alias, 'entry-path');
      offset += items.length;
      more.hidden = remaining === 0;
      more.textContent =
        t('Show more aliases (', '查看更多别名（还剩 ') + remaining + t(' remaining)', ' 个）');
    }
    more.onclick = nextPage;
    nextPage();
  }
  if (row.problem) add(item, 'p', issues[row.problem], 'bad');
  const index = data.launchers.indexOf(row);
  for (const f of data.findings.filter((f) => f.launcher === index)) {
    if (f.code === 'app_managed' || (f.code === 'launch_problem' && row.problem)) continue;
    add(item, 'p', messages[f.code], f.severity === 'info' ? '' : 'bad');
  }
  if (row.selected && !row.owner && !row.desktop && !data.automatic_update && data.manual_reason)
    add(item, 'p', manual[data.manual_reason]);
}

function showChange(change: Change) {
  const panel = add(report, 'section', '', 'change');
  add(panel, 'h3', change.headline);
  const columns = add(panel, 'div', '', 'compare');
  for (const [label, row] of [
    [t('Previous check', '上次检查'), change.old],
    [t('This check', '本次检查'), change.current],
  ] as const) {
    const cell = add(columns, 'div', '');
    add(cell, 'small', label);
    if (change.pathChange && row)
      add(
        cell,
        'strong',
        row.on_path ? t('On PATH', '在 PATH 中') : t('Not on PATH', '不在 PATH 中'),
        row.on_path ? 'good' : 'bad',
      );
    add(
      cell,
      'strong',
      row?.version ?? (row ? t('Not measured', '未实测') : t('No default', '无默认项')),
    );
    if (row) add(cell, 'code', row.path);
  }
  add(panel, 'p', change.detail);
  if (change.note) add(panel, 'p', change.note);
}

function launcherCount(count: number) {
  return t(`${count} ${count === 1 ? 'launcher' : 'launchers'}`, `${count} 个启动器`);
}

function launcherList(parent: HTMLElement, data: DoctorReport) {
  const groups = groupLaunchers(data);
  groups.forEach((group, index) => {
    const { rows, selected, attention, name } = group;
    const first = rows[0];
    const details = add(parent, 'details', '');
    details.open = selected || attention || (index === 0 && !groups[0].selected);
    const toggle = add(details, 'summary', '');
    const info = add(toggle, 'span', '', 'entry-name');
    add(info, 'strong', name);
    if (selected) add(info, 'span', t('Selected by Doctor', 'Doctor 已选中'), 'active');
    if (attention) add(info, 'span', t('Needs review', '需要检查'), 'bad');
    if (first.owner) {
      const types = [...new Set(rows.filter((r) => r.desktop).map(entryName))];
      add(info, 'small', [launcherCount(rows.length), ...types].join(' · '));
    } else if (!selected && first.method) {
      add(info, 'code', first.path, 'preview-path');
    }
    const shared = sharedEvidence(rows);
    versionLabel(toggle, shared, data.probed);
    if (first.owner)
      add(
        details,
        'p',
        t(
          `Managed by ${first.owner}. Update through the app.`,
          `由 ${first.owner} 管理。请通过该应用更新。`,
        ),
      );
    for (const row of rows) launcherDetails(details, row, data, rows.length > 1, !shared);
  });
}

function options(more: Step[], sample: boolean) {
  if (more.length) {
    const extras = add(report, 'details', '', 'more-actions');
    add(extras, 'summary', t('More options (', '更多选项 (') + more.length + ')');
    for (const step of more) {
      const item = add(extras, 'details', '');
      add(item, 'summary', step.title);
      instructions(item, step, sample);
    }
  }
}

const footer = results.querySelector<HTMLElement>('.formbuttons')!;

function show(data: DoctorReport, sample: boolean) {
  readId++;
  form.hidden = true;
  results.hidden = false;
  const change = !sample && lastReport ? comparison(lastReport, data) : null;
  const before = pending?.before ?? lastReport;
  const result = !sample && before ? outcome(before, data, pending?.goal) : null;
  const plan = advice(
    data,
    checker.dataset.tool!,
    checker.dataset.guided === 'true',
    change?.unchanged && !!pending && !pending.goal.previewOnly,
  );

  const state = resultFor(data, plan, result, sample ? undefined : pending?.goal);
  const goalForReport = () => (sample ? undefined : npmGoal(data, pending));
  function selectGoal(next?: Goal) {
    if (!next) return;
    if (next.action === 'update' && pending && goalForReport()) pending.goal.previewOnly = false;
    else pending = { before: data, goal: next };
  }
  const [firstStep, ...more] = plan.steps.map((step) => updateStep(step, goalForReport()));
  if (!sample) {
    input.value = '';
    // The most recent report drives the diff and probe defaults. Keep the
    // original target separately until the user finishes or chooses a new one.
    lastReport = data;
    previous.hidden = clear.hidden = true;
    archive.replaceChildren();
    setError('');
  }
  reset.dataset.sample = String(sample);
  reset.textContent = sample
    ? t('Check my setup →', '检查本机安装 →')
    : t('Clear & start over', '清空并重新开始');
  reset.classList.toggle('primary', sample);
  recheck.hidden = sample;
  const revisit = state?.kind === 'verify' && !!pathChoices(data);
  recheck.textContent = revisit
    ? t('Back to choices', '返回选择')
    : t('Recheck setup →', '重新检查 →');
  recheck.dataset.choices = String(revisit);
  recheck.dataset.filesOnly = String(!data.probed);
  recheck.classList.remove('primary');

  function details(back?: () => void) {
    report.replaceChildren();
    report.className = 'report';
    footer.hidden = false;
    if (back) {
      const action = add(report, 'button', t('← Back to result', '← 返回结果'), 'back');
      action.type = 'button';
      action.onclick = () => {
        footer.hidden = true;
        back();
      };
    }
    const count = data.launchers.length;
    const measured = data.launchers.filter((row) => row.version).length;
    const platform = data.os === 'macos' ? 'macOS' : data.os === 'windows' ? 'Windows' : data.os;
    const arch = data.os === 'macos' && data.arch === 'aarch64' ? 'Apple silicon' : data.arch;
    add(
      report,
      'div',
      [
        sample ? t('Example', '示例') : t('Your report', '你的报告'),
        platform,
        arch,
        launcherCount(count),
        ...(data.probed && count
          ? [
              measured === count
                ? t('Versions checked', '已检查版本')
                : t(
                    `${measured} of ${count} versions checked`,
                    `已检查 ${measured}/${count} 个版本`,
                  ),
            ]
          : []),
      ].join(' · '),
      'eyebrow',
    );

    if (back) {
      if (change) showChange(change);
      const info = add(report, 'h2', t('Report details', '报告详情'));
      launcherList(report, data);
      const minimum = goalForReport();
      if (minimum) add(report, 'p', t('npm target · ', 'npm 目标版本 · ') + minimum);
      options(
        plan.steps.map((step) => updateStep(step, minimum)),
        sample,
      );
      info.tabIndex = -1;
      info.focus({ preventScroll: true });
      report.scrollIntoView({ block: 'start' });
    }
  }

  if (state) {
    footer.hidden = true;
    overview(report, state, data, plan, sample, {
      unchanged: !!change?.unchanged && !pending,
      finish: returnToForm,
      remember: (goal) => {
        pending = goal ? { before: data, goal } : undefined;
      },
      details,
      recheck: (next) => {
        selectGoal(next);
        startRecheck(data.probed);
      },
    });
    return;
  }

  details();
  if (result === 'unmeasured') {
    const h = add(report, 'h2', t('Check the version to verify', '检查版本以验证更改'));
    if (change) showChange(change);
    add(
      report,
      'p',
      t(
        'Only check versions if you trust every launcher. This runs each available CLI.',
        '仅在信任每个启动器时检查版本。此操作会运行每个可用的 CLI。',
      ),
    );
    const action = add(
      report,
      'button',
      t('Get version check command →', '获取版本检查命令 →'),
      'pill primary',
    );
    action.type = 'button';
    action.onclick = () => startRecheck(true);
    launcherList(report, data);
    recheck.textContent = t('Recheck files only', '仅复查文件');
    h.tabIndex = -1;
    h.focus({ preventScroll: true });
    report.scrollIntoView({ block: 'start' });
    return;
  }
  const { title, summary, detail, warning } = diagnosis(data);
  const selected = data.launchers.find((row) => row.selected);
  const heading = document.createElement('h2');
  heading.tabIndex = -1;
  const panel = document.createElement('section');
  panel.className = 'next';
  if (change) showChange(change);
  if (result === 'preview' && goalForReport())
    add(report, 'p', t('npm target · ', 'npm 目标版本 · ') + goalForReport());
  if (pending && (result === 'missed' || result === 'mismatch')) {
    add(
      report,
      'code',
      t('Target · ', '目标 · ') +
        pending.goal.target.path +
        (pending.goal.minimum ? ' ≥ ' + pending.goal.minimum : ''),
      'entry-path',
    );
    add(
      report,
      'p',
      result === 'missed'
        ? t(
            'The requested change wasn’t confirmed. Review the current path and measured version.',
            '未能确认预期的更改。请核对当前路径和实测版本。',
          )
        : t(
            'Different agent or platform. This report can’t verify the previous choice.',
            'CLI 或平台不同。这份报告无法验证上次的选择。',
          ),
      'bad',
    );
  }
  const offPath = firstStep.offPath;
  const checkedVersion = result !== 'missed' && result !== 'mismatch' && plan.checkedNpmVersion;
  if (
    result !== 'missed' &&
    result !== 'mismatch' &&
    !checkedVersion &&
    (!change?.unchanged || plan.tone !== 'neutral')
  )
    add(report, 'strong', plan.status, 'health ' + plan.tone);
  heading.textContent = checkedVersion
    ? product.name + ' ' + checkedVersion + ' · ' + plan.status
    : offPath
      ? product.name + t(' is installed but off PATH', ' 已安装，但不在 PATH 中')
      : title;
  report.append(heading);
  const callout = add(report, 'div', '', warning ? 'callout warning' : 'callout');
  if (offPath) {
    add(
      callout,
      'p',
      t(
        `Doctor found this installation, but your shell may not find it when you type ${product.command}.`,
        `Doctor 找到了这份安装，但在终端输入 ${product.command} 时，Shell 可能找不到它。`,
      ),
    );
    add(callout, 'code', selected!.path, 'entry-path');
  } else if (checkedVersion) {
    add(
      callout,
      'strong',
      t('Confirm which copy your terminal runs.', '请确认终端实际运行的是哪一份安装。'),
    );
  } else {
    add(callout, 'strong', summary);
    add(callout, 'p', detail);
  }
  const choices = pathChoices(data);
  if ((result === 'missed' || result === 'mismatch') && plan.tone === 'good') {
    add(panel, 'h3', t('Review the selected launcher', '核对选中的启动器'));
    add(
      panel,
      'p',
      t(
        'Compare the path and version to the copy you intended to use. Check aliases and any explicit path overrides.',
        '将路径和版本与希望使用的安装对比。请检查别名和显式指定的路径。',
      ),
    );
  } else if (!choices || sample) {
    add(panel, 'h3', firstStep.title);
    instructions(panel, firstStep, sample);
  }
  report.append(panel);
  if (sample)
    add(
      panel,
      'small',
      t(
        'Example only. Check your setup for commands tailored to your report.',
        '这只是示例。检查本机安装后可获取适用于你的命令。',
      ),
    );
  if (choices) {
    let selection: Goal | undefined;
    guide(
      panel,
      data,
      choices,
      more.find((step) => step.update),
      sample,
      (selectedGoal) => {
        if (sample) return;
        selection = selectedGoal;
        recheck.hidden = !!selection;
      },
      () => {
        selectGoal(selection);
        startRecheck(true);
      },
      returnToForm,
    );
  }
  if (firstStep.offPath && more.length) {
    const review = more.shift()!;
    const action = add(panel, 'button', review.title + ' →', 'pill primary');
    action.onclick = () => {
      action.remove();
      instructions(panel, review, sample);
      recheck.classList.add('primary');
      recheck.focus({ preventScroll: true });
    };
  }

  launcherList(report, data);
  options(more, sample);
  const canProbe =
    !data.probed &&
    data.launchers.some((row) => !row.problem && (!row.desktop || row.owner)) &&
    !data.launchers.some((row) => row.desktop && !row.owner);
  if (firstStep.probe && canProbe && !sample) {
    const action = add(
      panel,
      'button',
      t('Get version check command →', '获取版本检查命令 →'),
      'pill primary',
    );
    action.type = 'button';
    action.onclick = () => startRecheck(true);
  }

  recheck.classList.toggle('primary', !firstStep.probe && !choices && !firstStep.offPath);
  heading.focus({ preventScroll: true });
  report.scrollIntoView({ block: 'start' });
}

// A new fragment entry could restore a stale checker or demo URL on Back
// after selectAgent or setDemo replaces the current history entry.
const toolsLink = document.querySelector<HTMLAnchorElement>('.tools-link')!;
toolsLink.onclick = (event) => {
  if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  event.preventDefault();
  location.replace(toolsLink.hash);
};

// Switch using only the known route. The pasted text never enters history or storage.
function selectAgent(next: Agent) {
  history.replaceState(null, '', url(next));
  document.body.classList.replace(agent, next);
  agent = next;
  checker.dataset.agent = agent;
  product = providers[agent];
  document.title =
    product.name + t(' Installation Checker | Agent Doctor', ' 安装检查 | Agent Doctor');
  const canonical = document.querySelector<HTMLLinkElement>('link[rel=canonical]')!;
  canonical.href = new URL(url(agent), canonical.href).href;
  const image = new URL(url() + agent + '.png', canonical.href).href;
  const alternateLinks = document.querySelectorAll<HTMLLinkElement>('link[rel=alternate]');
  for (const link of alternateLinks) {
    const path = pageUrl(link.hreflang === 'zh-CN' ? 'zh-CN' : 'en', agent);
    link.href = new URL(path, canonical.href).href;
  }
  document.querySelector<HTMLAnchorElement>('.language')!.href = pageUrl(
    pageLocale === 'en' ? 'zh-CN' : 'en',
    agent,
  );
  const metadata: Record<string, string> = {
    'og:title': document.title,
    'og:url': canonical.href,
    'og:image': image,
    'og:image:alt': document.title,
    description: product.description,
    'og:description': product.description,
  };
  document.querySelectorAll<HTMLMetaElement>('meta').forEach((tag) => {
    const key = tag.name || tag.getAttribute('property');
    if (key && Object.hasOwn(metadata, key)) tag.content = metadata[key];
  });
  const schema = document.querySelector<HTMLScriptElement>('script[type="application/ld+json"]')!;
  schema.textContent = JSON.stringify({
    ...JSON.parse(schema.textContent!),
    name: document.title,
    description: product.description,
    url: canonical.href,
    image,
  });
  document.querySelectorAll<HTMLAnchorElement>('nav a').forEach((link) => {
    if (!link.hash && link.pathname === url(agent)) link.setAttribute('aria-current', 'page');
    else link.removeAttribute('aria-current');
  });
  document.querySelector('#agent-name')!.textContent = product.name;
  document.querySelector('#intro')!.textContent = product.intro;
  document.querySelector('#faq-name')!.textContent =
    product.name + t(' troubleshooting', ' 故障排查');
  document.querySelectorAll<HTMLDetailsElement>('.faq details').forEach((item, i) => {
    item.open = false;
    if (i >= product.faq.length) return;
    const [question, answer] = product.faq[i];
    item.querySelector('summary')!.textContent = question;
    item.querySelector('p')!.textContent = answer;
  });
  input.placeholder = '{ "provider": "' + product.provider + '", "launchers": [ … ] }';
  setProbe(probe.checked);
}

function setError(message: string) {
  delete error.dataset.summary;
  suggestedAgent = undefined;
  analyzeButton.textContent = analyzeLabel;
  error.textContent = message;
  input.setAttribute('aria-invalid', String(!!message));
}

function summaryHelp(target: Agent) {
  input.hidden = analyzeButton.hidden = paste.hidden = true;
  manualPaste.hidden = false;
  manualPaste.textContent = t('Paste a new report', '粘贴新报告');
  error.replaceChildren();
  error.dataset.summary = target;
  const name = providers[target].provider;
  const title = name + t(' needs a JSON report', ' 需要 JSON 报告');
  add(error, 'strong', title);
  instructions(
    error,
    {
      title,
      text: probe.checked
        ? t('Runs ', '将运行 ') +
          name +
          t(' launchers. Use only if trusted.', ' 启动器。请确认可信后再使用。')
        : t('Files only. Paste the JSON output here.', '只检查文件。将输出的 JSON 粘贴到这里。'),
      command: command.dataset.prefix! + target + (probe.checked ? ' --probe' : ''),
    },
    false,
    t('Copy ', '复制 ') + name + t(' JSON command', ' 的 JSON 命令'),
  );
}

function analyze(target: Agent) {
  try {
    const data = parseReport(input.value, providers[target].provider);
    if (target === agent && !previous.hidden && probe.checked && !data.probed) {
      setError(
        t(
          'This report has no version checks. Run the command above with --probe and paste the new JSON, or uncheck Check versions to use this report.',
          '这份报告未检查版本。请使用上方带有 --probe 的命令重新运行并粘贴新的 JSON，或取消勾选“检查版本”以使用当前报告。',
        ),
      );
      input.focus();
      return;
    }
    if (target !== agent) selectAgent(target);
    show(data, false);
  } catch (err) {
    setError(
      err instanceof Error ? err.message : t('Check the report format.', '请检查报告格式。'),
    );
    if (err instanceof TerminalSummary) {
      if (err.filesOnly) setProbe(false);
      summaryHelp(agents.find((key) => providers[key].provider === err.provider) ?? agent);
      error.querySelector('button')?.focus();
      return;
    } else if (err instanceof ReportMismatch) {
      const next = agents.find((key) => providers[key].provider === err.provider);
      if (next) {
        error.textContent =
          t('This is a ', '这是一份 ') + providers[next].name + t(' report.', ' 报告。');
        suggestedAgent = next;
        analyzeButton.textContent =
          t('Analyze with ', '切换并分析 ') + providers[next].name + ' →';
      }
    }
    if (suggestedAgent) analyzeButton.focus();
    else input.focus();
  }
}

function pasteMode(manual: boolean) {
  readId++;
  paste.disabled = false;
  input.hidden = analyzeButton.hidden = !manual;
  manualPaste.hidden = paste.hidden = manual;
  manualPaste.textContent = t('Paste manually', '手动粘贴');
}

manualPaste.onclick = () => {
  const retry = !!error.dataset.summary;
  setError('');
  input.value = '';
  pasteMode(!retry);
  (retry ? paste : input).focus();
};
paste.onclick = async () => {
  const id = ++readId;
  paste.disabled = true;
  let value: string;
  try {
    value = await navigator.clipboard.readText();
  } catch {
    if (id !== readId) return;
    pasteMode(true);
    setError(
      t('Clipboard unavailable. Paste the JSON manually.', '无法读取剪贴板，请手动粘贴 JSON。'),
    );
    input.focus();
    return;
  }
  if (id !== readId) return;
  pasteMode(true);
  setError('');
  if (tooLarge(value)) {
    setError(sizeError);
    input.focus();
    return;
  }
  input.value = value;
  analyze(agent);
};
form.onsubmit = (event) => {
  event.preventDefault();
  if (input.hidden) return;
  analyze(suggestedAgent ?? agent);
};
input.onpaste = (event) => {
  const text = event.clipboardData?.getData('text/plain');
  if (!text) return;
  const next =
    input.value.slice(0, input.selectionStart) +
    text.replace(/\r\n?/g, '\n') +
    input.value.slice(input.selectionEnd);
  if (tooLarge(next)) {
    event.preventDefault();
    setError(sizeError);
  }
};
input.oninput = () => setError(tooLarge(input.value) ? sizeError : '');
const sampleLinks = document.querySelector<HTMLElement>('#sample-links')!;
const copyDemo = document.querySelector<HTMLButtonElement>('#copy-demo')!;
const languageLink = document.querySelector<HTMLAnchorElement>('.language')!;

// Only share a fixed demo flag. Never put report data or incoming query values into links.
function setDemo(active: boolean) {
  sampleLinks.hidden = !active;
  const search = active ? '?demo=1' : '';
  languageLink.search = search;
  if (location.protocol === 'https:' || location.protocol === 'http:') {
    history.replaceState(null, '', url(agent) + search);
  }
}

function openDemo() {
  setDemo(true);
  show(example(), true);
}
document.querySelector<HTMLButtonElement>('#example')!.onclick = openDemo;

function clearPrevious() {
  lastReport = undefined;
  pending = undefined;
  previous.hidden = clear.hidden = true;
  previous.open = false;
  archive.replaceChildren();
  rerun.hidden = true;
}

recheck.onclick = () => {
  if (recheck.dataset.choices === 'true' && lastReport) {
    const current = lastReport;
    clearPrevious();
    show(current, false);
  } else startRecheck(recheck.dataset.filesOnly !== 'true');
};

function startRecheck(withVersions: boolean) {
  if (!lastReport) return;
  pasteMode(false);
  report.replaceChildren();
  archive.replaceChildren();
  const card = add(archive, 'div', '', 'report');
  add(card, 'div', t('Previous report · ', '上次报告 · ') + product.name, 'eyebrow');
  launcherList(card, lastReport);
  previous.hidden = clear.hidden = false;
  previous.open = false;
  results.hidden = true;
  form.hidden = false;
  const unverified =
    lastReport?.launchers.some((row) => row.desktop && !row.owner) ||
    lastReport?.findings.some((f) => f.code === 'desktop_unverified');
  setProbe(!unverified && withVersions);
  copy.focus({ preventScroll: true });
  form.scrollIntoView({ block: 'start' });
}

function resetChecker() {
  pasteMode(false);
  clearPrevious();
  setProbe(probe.defaultChecked);
  input.value = '';
  setError('');
  results.hidden = true;
  report.replaceChildren();
  form.hidden = false;
}
function returnToForm() {
  if (reset.dataset.sample === 'true' && !results.hidden) {
    setDemo(false);
    paste.disabled = false;
    results.hidden = true;
    report.replaceChildren();
    form.hidden = false;
  } else {
    resetChecker();
  }
  copy.focus({ preventScroll: true });
  form.scrollIntoView({ block: 'start' });
}
reset.onclick = clear.onclick = returnToForm;

function setProbe(enabled: boolean) {
  probe.checked = enabled;
  probeOn.hidden = !enabled;
  probeOff.hidden = enabled;
  rerun.hidden = previous.hidden;
  rerun.textContent =
    pending && !enabled
      ? t(
          'Files only. To verify the change, turn on Check versions if you trust every launcher.',
          '只检查文件。要验证更改，请在确认所有启动器可信后勾选“检查版本”。',
        )
      : pending?.goal.previewOnly
        ? t('Check the selected path again before updating.', '更新前请再次核对选中的路径。')
        : pending?.goal.minimum
          ? t(
              `Recheck ${pending.goal.target.path} against ${pending.goal.minimum}. Paste the new JSON below.`,
              `重新检查 ${pending.goal.target.path} 是否已达到目标版本 ${pending.goal.minimum}。请在下方粘贴新的 JSON。`,
            )
          : t(
              'Run the command again and paste the new JSON to compare with your previous report.',
              '再次运行命令，粘贴新的 JSON，与上次报告对比。',
            );
  command.textContent =
    command.dataset.prefix! +
    agent +
    (enabled ? ' --probe' : '') +
    (command.dataset.interactive === 'true' ? ' --interactive' : '');
  copy.textContent = t('Copy', '复制');
}
probe.onchange = () => {
  setProbe(probe.checked);
  const target = agents.find((key) => key === error.dataset.summary);
  if (target) summaryHelp(target);
  else if (!previous.hidden) setError('');
};
window.addEventListener('pageshow', () => {
  setProbe(probe.checked);
  if (results.hidden && new URLSearchParams(location.search).get('demo') === '1') openDemo();
});
copy.onclick = async () => {
  try {
    await navigator.clipboard.writeText(command.textContent!);
    copy.textContent = t('Copied ✓', '已复制 ✓');
  } catch {
    window.getSelection()?.selectAllChildren(command);
    copy.textContent = '⌘C / Ctrl+C';
  }
  setTimeout(() => (copy.textContent = t('Copy', '复制')), 2300);
};
for (const button of [copyLink, copyDemo]) {
  const label = button.textContent;
  button.onclick = async () => {
    const link = new URL(url(agent), location.origin);
    if (button === copyDemo) link.search = '?demo=1';
    try {
      await navigator.clipboard.writeText(link.href);
      button.textContent = t('Link copied ✓', '链接已复制 ✓');
      setTimeout(() => (button.textContent = label), 2300);
    } catch {
      window.prompt(t('Copy this link', '复制此链接'), link.href);
    }
  };
}
window.addEventListener('pagehide', resetChecker);

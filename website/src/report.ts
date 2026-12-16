import { t } from './locale.ts';
import type {
  DoctorLauncher,
  DoctorReport,
  FindingCode,
  LaunchProblem,
  CliUpdateReason,
} from '../../npm/protocol';

export const issues: Record<LaunchProblem, string> = {
  invalid_override: t(
    'The configured override is invalid. Verify the path before changing PATH.',
    '指定的路径无效。修改 PATH 前，请先核对该路径。',
  ),
  missing_cli: t(
    'No default launcher was found. Check the install directory and your PATH.',
    '未找到默认启动器。请检查安装目录和 PATH。',
  ),
  not_executable: t(
    'This file cannot run. Verify its source and permissions.',
    '此文件无法运行。请核实来源和权限。',
  ),
  broken_launcher: t(
    'This launcher is broken. Check its link and package files.',
    '此启动器已损坏。请检查链接和软件包文件。',
  ),
  missing_runtime: t(
    'Node.js is missing from the launcher environment.',
    '启动器的运行环境中缺少 Node.js。',
  ),
};
export const messages: Record<FindingCode, string> = {
  no_launchers: t(
    'No launchers were found in the searched locations.',
    '在已搜索的位置中未找到启动器。',
  ),
  no_selection: t(
    'No candidate could be matched to a usable default in this environment.',
    '当前环境中没有合适的默认启动器。',
  ),
  multiple_launchers: t(
    'Multiple launchers can coexist. Compare their paths before updating.',
    '多个启动器可以共存。更新前请对比路径。',
  ),
  different_versions: t(
    'The local version checks returned different versions.',
    '本机检查发现多个不同版本。',
  ),
  older_selected_version: t(
    'The selected version is older than another local copy. Check which path your app uses before updating.',
    '选中的版本比本机另一份安装旧。更新前请检查应用实际使用的路径。',
  ),
  launch_problem: t('This launcher has a startup problem.', '此启动器启动时出现问题。'),
  probe_failed: t(
    'Version check failed. Check this launcher before trying to update it.',
    '版本检查失败。尝试更新前请检查此启动器。',
  ),
  probe_unavailable: t(
    'Version check unavailable. Review the launcher and its publisher.',
    '无法检查版本。请核实启动器及其发布者。',
  ),
  desktop_unverified: t(
    'App ownership could not be verified. Review the publisher and app location before running this launcher.',
    '无法确认所属应用。运行此启动器前，请核实发布者和应用位置。',
  ),
  app_managed: t('Use the parent app to update this copy.', '通过所属应用更新这一份 CLI。'),
  requires_pin: t(
    'This path requires an explicit override to reproduce the selection.',
    '要再次选中这一项，需要显式指定此路径。',
  ),
};
export const manual: Record<CliUpdateReason, string> = {
  unknown_installation: t(
    'Confirm how this copy was installed before updating.',
    '更新前请确认安装方式。',
  ),
  custom_path: t('Review the custom path before updating.', '更新前请检查自定义路径。'),
  missing_manager: t('The required package manager is missing.', '缺少所需的包管理器。'),
  requires_elevation: t('This update requires elevated permissions.', '此次更新需要提升权限。'),
  unsupported: t('No supported automatic updater was identified.', '未找到支持的自动更新工具。'),
};
function object(o: unknown): o is Record<string, unknown> {
  return typeof o === 'object' && o !== null && !Array.isArray(o);
}
function text(s: unknown): s is string {
  return typeof s === 'string' && s.length <= 4096;
}
function nullable(s: unknown) {
  return s === null || text(s);
}
function known(o: object, s: unknown) {
  return text(s) && Object.hasOwn(o, s);
}
function evidenceFields(r: Record<string, unknown>) {
  if (r.aliases !== undefined && (!Array.isArray(r.aliases) || !r.aliases.every(text)))
    return false;
  if (r.on_path != null && typeof r.on_path !== 'boolean') return false;
  if (r.owner_path != null && !text(r.owner_path)) return false;
  if (r.inferred_version != null && !text(r.inferred_version)) return false;
  const d = r.desktop;
  if (d == null) return true;
  if (
    !object(d) ||
    (d.kind !== 'wrapper' && d.kind !== 'native') ||
    (d.publisher !== null && d.publisher !== 'openai') ||
    (d.maintenance !== null && d.maintenance !== 'parent_application')
  )
    return false;
  const slot = d.claude_desktop;
  if (
    slot != null &&
    !(
      object(slot) &&
      text(slot.declared_version) &&
      (slot.layout === 'fixed' || slot.layout === 'download') &&
      (slot.publisher === null || slot.publisher === 'anthropic')
    )
  )
    return false;
  return (
    !r.owner ||
    (d.maintenance === 'parent_application' &&
      (slot ? slot.publisher === 'anthropic' : d.publisher === 'openai'))
  );
}
function valid(o: unknown): o is DoctorReport {
  if (!object(o) || !Array.isArray(o.launchers) || !Array.isArray(o.findings)) return false;
  const list = o.launchers;
  return (
    text(o.provider) &&
    text(o.os) &&
    text(o.arch) &&
    typeof o.probed === 'boolean' &&
    typeof o.automatic_update === 'boolean' &&
    (o.manual_reason === null || known(manual, o.manual_reason)) &&
    (o.selection_problem === null || known(issues, o.selection_problem)) &&
    list.length <= 256 &&
    list.every(
      (r) =>
        object(r) &&
        text(r.path) &&
        evidenceFields(r) &&
        (o.probed || r.version === null) &&
        typeof r.selected === 'boolean' &&
        nullable(r.owner) &&
        nullable(r.version) &&
        (r.problem === null || known(issues, r.problem)) &&
        (r.method === null ||
          (text(r.method) && ['native', 'npm', 'homebrew', 'winget'].includes(r.method))),
    ) &&
    list.filter((r) => r.selected).length <= 1 &&
    o.findings.length <= 1536 &&
    o.findings.every(
      (f) =>
        object(f) &&
        known(messages, f.code) &&
        text(f.severity) &&
        ['error', 'warning', 'info'].includes(f.severity) &&
        (f.launcher === null ||
          (typeof f.launcher === 'number' &&
            Number.isInteger(f.launcher) &&
            f.launcher >= 0 &&
            f.launcher < list.length)),
    )
  );
}

export class ReportMismatch extends Error {
  provider: string;

  constructor(provider: string) {
    super(t('This report belongs to a different agent.', '这份报告属于另一个 CLI。'));
    this.provider = provider;
  }
}

export const sizeError = t(
  'This report exceeds 1 MiB. Paste a single agent’s report.',
  '报告超过 1 MiB。请只粘贴一个 CLI 的报告。',
);
export function tooLarge(input: string) {
  const limit = 1024 * 1024;
  return input.length > limit || new TextEncoder().encode(input).length > limit;
}

export class TerminalSummary extends Error {
  readonly filesOnly: boolean;
  readonly provider?: string;
  constructor(text: string, names: Set<string>) {
    super(t('You pasted a terminal summary', '你粘贴的是终端摘要'));
    if (names.size === 1) this.provider = [...names][0];
    // Older summaries omit the mode when no launchers were found.
    this.filesOnly =
      /^✓ Report ready · Files only\b/m.test(text) ||
      /^Files only\.|^! Desktop publisher unverified|^Agent Doctor[^\n]*·\s*0 launchers?\b/m.test(
        text,
      );
  }
}

export function parseReport(input: string, provider: string): DoctorReport {
  if (tooLarge(input)) throw new Error(sizeError);
  if (!input.trim())
    throw new Error(
      t('Paste the output from step 1, or try the example.', '请粘贴第 1 步的输出，或试用示例。'),
    );
  let data: unknown;
  try {
    data = JSON.parse(input);
  } catch {
    const plain = input.trimStart().replace(/\u001b\[[\d;]*m/g, '');
    // Human summaries include a count. Interactive reports put the mode on line two.
    const headings = plain.matchAll(
      /^Agent Doctor[ \t]*\/[ \t]*(Codex|Claude Code)[ \t]*(?:·|(?=\r?\n✓ Report ready\b))/gm,
    );
    const first = headings.next().value;
    if (first?.index === 0)
      throw new TerminalSummary(plain, new Set([first[1], ...Array.from(headings, (m) => m[1])]));
    throw new Error(
      t(
        'Invalid JSON. Copy the entire object, without the terminal prompt.',
        'JSON 格式无效。请复制完整对象，不要包含终端提示符。',
      ),
    );
  }
  if (object(data) && Array.isArray(data.reports)) {
    const reports = data.reports;
    data =
      reports.find((r) => r?.provider === provider) ??
      reports.find((r) => valid(r) && (r.provider === 'Codex' || r.provider === 'Claude Code'));
  }
  if (!valid(data))
    throw new Error(
      t(
        'Expected a doctor report. Run the command above and paste its JSON output.',
        '需要 Doctor 报告。请运行上方命令并粘贴输出的 JSON。',
      ),
    );
  if (data.provider !== provider) throw new ReportMismatch(data.provider);
  return data;
}

export function evidence(row: DoctorLauncher) {
  if (row.version) return { version: row.version, source: 'Probed' };
  const metadata = row.desktop?.claude_desktop;
  if (metadata?.publisher && row.owner)
    return { version: metadata.declared_version, source: t('App metadata', '应用元数据') };
  if (row.inferred_version && row.method === 'native' && !row.desktop)
    return { version: row.inferred_version, source: t('Inferred from path', '根据路径推测') };
  return { version: null, source: t('Unknown', '未知') };
}

export function sharedEvidence(rows: DoctorLauncher[]) {
  const first = evidence(rows[0]);
  return rows.every((row) => {
    const value = evidence(row);
    return value.version === first.version && value.source === first.source;
  })
    ? first
    : null;
}

export function entryName(row: DoctorLauncher) {
  const layout = row.desktop?.claude_desktop?.layout;
  if (layout) return layout === 'fixed' ? t('Fixed', '内置版本') : t('Downloaded', '下载版本');
  if (row.desktop)
    return row.desktop.kind === 'native'
      ? t('Native binary', '原生可执行文件')
      : t('Wrapper', '包装脚本');
  return (
    row.path.split(/[\\/]/).filter(Boolean).slice(-3).join('/') || t('Unknown path', '未知路径')
  );
}

export function groupLaunchers(data: DoctorReport) {
  const methods = {
    native: data.provider === 'Codex' ? t('Standalone', '独立安装') : t('Native', '原生安装'),
    npm: 'npm',
    homebrew: 'Homebrew',
    winget: 'WinGet',
  };
  type Group = { name: string; rows: DoctorLauncher[]; selected: boolean; attention: boolean };
  const groups = new Map<string, Group>();
  data.launchers.forEach((row, i) => {
    // Group verified owners only. Different copies of the same app can coexist.
    const key = row.owner ? JSON.stringify([row.owner, row.owner_path]) : String(i);
    const name =
      row.owner ||
      (row.desktop
        ? t('Unverified app', '未验证的应用')
        : row.method
          ? methods[row.method]
          : entryName(row));
    let group = groups.get(key);
    if (!group) {
      group = { name, rows: [], selected: false, attention: false };
      groups.set(key, group);
    }
    group.rows.push(row);
    group.selected ||= row.selected;
    group.attention ||=
      !!row.problem || data.findings.some((f) => f.launcher === i && f.severity !== 'info');
  });
  return [...groups.values()].sort((a, b) => Number(b.selected) - Number(a.selected));
}

// Bound DOM work even for reports with many short aliases below the byte limit.
export function aliasPage(aliases: string[], offset: number) {
  const items = aliases.slice(offset, offset + 8);
  return { items, remaining: aliases.length - offset - items.length };
}

export function diagnosis(data: DoctorReport) {
  const groups = groupLaunchers(data);
  const rows = data.launchers;
  const selected = rows.find((r) => r.selected);
  const has = (code: FindingCode) => data.findings.some((f) => f.code === code);
  const others = rows.filter((r) => !r.selected && !r.owner && !r.desktop);
  const apps = groups.filter((g) => g.rows[0].owner);
  const name = data.provider === 'Codex' ? 'Codex CLI' : data.provider;
  const title = !rows.length
    ? t(`${name} was not found`, `未找到 ${name}`)
    : !selected
      ? t('No default launcher', '没有默认启动器')
      : selected.owner
        ? t(`${selected.owner} launcher selected`, `已选中 ${selected.owner} 的启动器`)
        : selected.method
          ? t(`${groups[0].name} ${name} selected`, `已选中 ${groups[0].name} 的 ${name}`)
          : t(`Selected ${name} launcher`, `已选中 ${name} 启动器`);
  const older =
    !!selected &&
    !selected.owner &&
    !selected.desktop &&
    has('older_selected_version') &&
    others.some((r) => r.version);
  // The finding is global. Only name the newer installation when it is unambiguous.
  const peers = groups.filter((g) => !g.selected && !g.rows[0].owner && g.rows[0].version);
  const peer = peers.length === 1 ? peers[0] : null;
  const comparison =
    selected?.version && peer && selected.method && peer.rows[0].method
      ? t(
          `${groups[0].name} ${selected.version} is selected. ${peer.name} has ${peer.rows[0].version}.`,
          `当前选中的是 ${groups[0].name} ${selected.version}，${peer.name} 的版本为 ${peer.rows[0].version}。`,
        )
      : t('Another independent installation is newer.', '本机另有一份更新的独立安装。');
  function withVersionWarning(detail: string) {
    return older ? detail + ' ' + comparison : detail;
  }
  function result(summary: string, detail: string, warning = false) {
    return { groups, title, summary, detail, warning };
  }
  if (!selected || data.selection_problem)
    return result(
      data.selection_problem ? issues[data.selection_problem] : messages.no_selection,
      rows.length
        ? t(
            'Check your override and search paths before choosing a launcher.',
            '选择启动器前，请检查指定的路径和搜索路径。',
          )
        : t(
            'Check your install directory or install the CLI, then run Doctor again.',
            '检查安装目录或安装 CLI，然后重新运行 Doctor。',
          ),
      true,
    );
  if (has('desktop_unverified') || rows.some((r) => r.desktop && !r.owner))
    return result(
      t('Review the desktop installation.', '请检查桌面应用的安装情况。'),
      withVersionWarning(messages.desktop_unverified),
      true,
    );
  if (groups.some((g) => g.attention)) {
    const affected = groups.find((g) => g.attention)!;
    const failure = data.findings.find(
      (f) =>
        f.launcher !== null && affected.rows.includes(rows[f.launcher]) && f.severity !== 'info',
    );
    const problem = affected.rows.find((r) => r.problem)?.problem;
    return result(
      affected.name + t(' needs attention.', ' 需要检查。'),
      withVersionWarning(
        problem ? issues[problem] : failure ? messages[failure.code] : messages.launch_problem,
      ),
      true,
    );
  }
  if (rows.some((r) => !r.owner && !r.desktop && !r.method && r.on_path == null))
    return result(
      t('Some installation sources are unknown.', '部分安装来源未知。'),
      t(
        'Run the current Doctor command again to check app ownership and version hints.',
        '重新运行当前的 Doctor 命令，检查应用归属和版本信息。',
      ),
    );
  if (selected.owner)
    return result(
      selected.owner + t(' manages the selected CLI.', ' 管理着选中的 CLI。'),
      t(
        'Update this copy through the app. Check your shell path if you expected an independent installation.',
        '请通过该应用更新这份 CLI。如果原本想使用独立安装，请检查 Shell 查找路径。',
      ),
    );
  if (others.length) {
    const competing = selected.on_path && others.some((r) => r.on_path);
    return result(
      older
        ? comparison
        : competing
          ? t('Several independent launchers are on PATH.', 'PATH 中有多个独立启动器。')
          : t('Several independent launchers are available.', '有多个可用的独立启动器。'),
      (competing
        ? t('Check PATH order and any overrides. ', '请检查 PATH 顺序和显式指定的路径。')
        : '') +
        t(
          'Confirm which path you updated before changing the selected copy.',
          '切换安装前，请先确认刚才更新的是哪一条路径。',
        ),
      older,
    );
  }
  if (!selected.method)
    return result(
      t('Installation source unknown.', '安装来源未知。'),
      t(
        'Verify the file location and installer before updating.',
        '更新前请核对文件位置和安装方式。',
      ),
    );
  if (apps.length) {
    const owner = apps.length === 1 ? apps[0].name : t('Desktop apps', '桌面应用');
    const extra = apps.some((g) => g.rows.some((r) => r.on_path));
    const differing = has('different_versions');
    const preview = apps.some((g) => g.rows.some((r) => r.version?.split('+')[0].includes('-')));
    return result(
      owner +
        (apps.length === 1
          ? t(' manages its own CLI.', ' 会管理自己的 CLI。')
          : t(' manage their own CLIs.', ' 会各自管理自己的 CLI。')),
      (preview
        ? t('The app includes a pre-release version. ', '该应用包含预发布版本。')
        : differing
          ? t('Versions can differ across update channels. ', '不同更新渠道的版本可能不同。')
          : '') +
        (extra
          ? t(
              'An app launcher is also on PATH. Check the order if your shell differs.',
              'PATH 中还有应用提供的启动器。如果 Shell 的结果不同，请检查顺序。',
            )
          : t(
              'You can keep both installations. Update the app and your selected CLI separately.',
              '可以保留两份安装。请分别更新应用和选中的 CLI。',
            )),
    );
  }
  return result(
    t('One launcher selected.', '已选中一个启动器。'),
    selected.version
      ? t(
          'The version check succeeded. No other launcher was found.',
          '版本检查成功，未找到其他启动器。',
        )
      : t(
          'No competing launcher was found. Check the version to confirm what runs.',
          '未发现其他可能冲突的启动器。请检查版本，确认实际运行的是哪一份。',
        ),
  );
}

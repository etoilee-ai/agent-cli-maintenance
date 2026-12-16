import type {
  DoctorLauncher,
  DoctorReport,
  FindingCode,
  LaunchProblem,
  CliUpdateReason,
} from '../../npm/protocol';

export const issues: Record<LaunchProblem, string> = {
  invalid_override: 'The configured override is invalid. Verify the path before changing PATH.',
  missing_cli: 'No default launcher was found. Check the install directory and your PATH.',
  not_executable: 'This file cannot run. Verify its source and permissions.',
  broken_launcher: 'This launcher is broken. Check its link and package files.',
  missing_runtime: 'Node.js is missing from the launcher environment.',
};
export const messages: Record<FindingCode, string> = {
  no_launchers: 'No launchers were found in the searched locations.',
  no_selection: 'No candidate could be matched to a usable default in this environment.',
  multiple_launchers: 'Multiple launchers can coexist. Compare their paths before updating.',
  different_versions: 'The local version checks returned different versions.',
  older_selected_version:
    'The selected version is older than another local copy. Check which path your app uses before updating.',
  launch_problem: 'This launcher has a startup problem.',
  probe_failed: 'Version check failed. Check this launcher before trying to update it.',
  probe_unavailable: 'Version check unavailable. Review the launcher and its publisher.',
  desktop_unverified:
    'App ownership could not be verified. Review the publisher and app location before running this launcher.',
  app_managed: 'Use the parent app to update this copy.',
  requires_pin: 'This path requires an explicit override to reproduce the selection.',
};
export const manual: Record<CliUpdateReason, string> = {
  unknown_installation: 'Confirm how this copy was installed before updating.',
  custom_path: 'Review the custom path before updating.',
  missing_manager: 'The required package manager is missing.',
  requires_elevation: 'This update requires elevated permissions.',
  unsupported: 'No supported automatic updater was identified.',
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
    super('This report belongs to a different agent.');
    this.provider = provider;
  }
}

export const sizeError = 'This report exceeds 1 MiB. Paste a single agent’s report.';
export function tooLarge(input: string) {
  const limit = 1024 * 1024;
  return input.length > limit || new TextEncoder().encode(input).length > limit;
}

export class TerminalSummary extends Error {
  readonly filesOnly: boolean;
  readonly provider?: string;
  constructor(text: string, names: Set<string>) {
    super('You pasted a terminal summary');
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
  if (!input.trim()) throw new Error('Paste the output from step 1, or try the example.');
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
    throw new Error('Invalid JSON. Copy the entire object, without the terminal prompt.');
  }
  if (object(data) && Array.isArray(data.reports)) {
    const reports = data.reports;
    data =
      reports.find((r) => r?.provider === provider) ??
      reports.find((r) => valid(r) && (r.provider === 'Codex' || r.provider === 'Claude Code'));
  }
  if (!valid(data))
    throw new Error('Expected a doctor report. Run the command above and paste its JSON output.');
  if (data.provider !== provider) throw new ReportMismatch(data.provider);
  return data;
}

export function evidence(row: DoctorLauncher) {
  if (row.version) return { version: row.version, source: 'Probed' };
  const metadata = row.desktop?.claude_desktop;
  if (metadata?.publisher && row.owner)
    return { version: metadata.declared_version, source: 'App metadata' };
  if (row.inferred_version && row.method === 'native' && !row.desktop)
    return { version: row.inferred_version, source: 'Inferred from path' };
  return { version: null, source: 'Unknown' };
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
  if (layout) return layout === 'fixed' ? 'Fixed' : 'Downloaded';
  if (row.desktop) return row.desktop.kind === 'native' ? 'Native binary' : 'Wrapper';
  return row.path.split(/[\\/]/).filter(Boolean).slice(-3).join('/') || 'Unknown path';
}

export function groupLaunchers(data: DoctorReport) {
  const methods = {
    native: data.provider === 'Codex' ? 'Standalone' : 'Native',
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
      (row.desktop ? 'Unverified app' : row.method ? methods[row.method] : entryName(row));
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
    ? name + ' was not found'
    : !selected
      ? 'No default launcher'
      : selected.owner
        ? selected.owner + ' launcher selected'
        : selected.method
          ? groups[0].name + ' ' + name + ' selected'
          : 'Selected ' + name + ' launcher';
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
      ? `${groups[0].name} ${selected.version} is selected. ${peer.name} has ${peer.rows[0].version}.`
      : 'Another independent installation is newer.';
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
        ? 'Check your override and search paths before choosing a launcher.'
        : 'Check your install directory or install the CLI, then run Doctor again.',
      true,
    );
  if (has('desktop_unverified') || rows.some((r) => r.desktop && !r.owner))
    return result(
      'Review the desktop installation.',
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
      affected.name + ' needs attention.',
      withVersionWarning(
        problem ? issues[problem] : failure ? messages[failure.code] : messages.launch_problem,
      ),
      true,
    );
  }
  if (rows.some((r) => !r.owner && !r.desktop && !r.method && r.on_path == null))
    return result(
      'Some installation sources are unknown.',
      'Run the current Doctor command again to check app ownership and version hints.',
    );
  if (selected.owner)
    return result(
      selected.owner + ' manages the selected CLI.',
      'Update this copy through the app. Check your shell path if you expected an independent installation.',
    );
  if (others.length) {
    const competing = selected.on_path && others.some((r) => r.on_path);
    return result(
      older
        ? comparison
        : competing
          ? 'Several independent launchers are on PATH.'
          : 'Several independent launchers are available.',
      (competing ? 'Check PATH order and any overrides. ' : '') +
        'Confirm which path you updated before changing the selected copy.',
      older,
    );
  }
  if (!selected.method)
    return result(
      'Installation source unknown.',
      'Verify the file location and installer before updating.',
    );
  if (apps.length) {
    const owner = apps.length === 1 ? apps[0].name : 'Desktop apps';
    const extra = apps.some((g) => g.rows.some((r) => r.on_path));
    const differing = has('different_versions');
    const preview = apps.some((g) => g.rows.some((r) => r.version?.split('+')[0].includes('-')));
    return result(
      owner + (apps.length === 1 ? ' manages its own CLI.' : ' manage their own CLIs.'),
      (preview
        ? 'The app includes a pre-release version. '
        : differing
          ? 'Versions can differ across update channels. '
          : '') +
        (extra
          ? 'An app launcher is also on PATH. Check the order if your shell differs.'
          : 'You can keep both installations. Update the app and your selected CLI separately.'),
    );
  }
  return result(
    'One launcher selected.',
    selected.version
      ? 'The version check succeeded. No other launcher was found.'
      : 'No competing launcher was found. Check the version to confirm what runs.',
  );
}

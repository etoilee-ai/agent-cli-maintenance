import type { DoctorLauncher, DoctorReport } from '../../npm/protocol';
import { compareStable, pathChoices, type Advice, type outcome } from './advice.ts';

type Outcome = ReturnType<typeof outcome>;
type Success = Exclude<Outcome, 'missed' | 'mismatch' | 'unmeasured' | null>;
type Selection = { selected: DoctorLauncher };
export type Result =
  | ({ kind: 'ready' | 'coexist' | 'path' } & Selection)
  | ({ kind: 'choose'; choices: NonNullable<ReturnType<typeof pathChoices>> } & Selection)
  | ({ kind: 'verify'; success: Success } & Selection)
  | { kind: 'broken'; broken: DoctorLauncher; selected?: DoctorLauncher };

// Use the full diagnosis for ambiguous reports. A compact success must never
// cover a wrong target, a publisher warning or an incomplete version check.
export function resultFor(data: DoctorReport, plan: Advice, result: Outcome): Result | undefined {
  const rows = data.launchers;
  const selected = rows.find((row) => row.selected);
  if (
    result === 'missed' ||
    result === 'unmeasured' ||
    result === 'mismatch' ||
    data.findings.some((f) => f.code === 'desktop_unverified') ||
    rows.some((r) => r.desktop && !r.owner) ||
    data.selection_problem === 'invalid_override'
  )
    return;

  const broken = rows.find((r) => r.problem === 'broken_launcher');
  if (
    broken &&
    !broken.owner &&
    !broken.desktop &&
    !rows.some((r) => r.problem && r !== broken) &&
    !data.findings.some((f) => f.code === 'probe_failed' || f.code === 'probe_unavailable')
  )
    return { kind: 'broken', broken, selected };

  if (
    !selected ||
    selected.owner ||
    selected.desktop ||
    data.selection_problem ||
    rows.some((r) => r.problem) ||
    data.findings.some((f) => f.severity === 'error')
  )
    return;
  if (result) return { kind: 'verify', success: result, selected };
  if (plan.steps[0].offPath && plan.steps.length > 1 && !selected.aliases?.length)
    return { kind: 'path', selected };

  const choices = pathChoices(data);
  if (choices) return { kind: 'choose', choices, selected };
  if (
    plan.tone !== 'good' ||
    !data.probed ||
    !selected.method ||
    !selected.on_path ||
    rows.some((r) => !r.version || (!r.selected && (!r.owner || r.on_path))) ||
    selected.aliases?.length ||
    data.findings.some((f) => f.severity !== 'info' || f.code === 'requires_pin')
  )
    return;
  return { kind: rows.length === 1 ? 'ready' : 'coexist', selected };
}

export function packageFor(provider: string) {
  if (provider === 'Codex') return '@openai/codex';
  if (provider === 'Claude Code') return '@anthropic-ai/claude-code';
  throw new Error('Unknown provider');
}

// Only reachable from an explicit action. No user paths, versions, credentials,
// report content or redirects are part of the request.
export async function npmLatest(
  provider: string,
  installed: string,
  signal: AbortSignal,
  request = fetch,
) {
  const pkg = packageFor(provider);
  const response = await request(
    'https://registry.npmjs.org/' + pkg.replace('/', '%2f') + '/latest',
    {
      credentials: 'omit',
      referrerPolicy: 'no-referrer',
      redirect: 'error',
      cache: 'no-store',
      signal,
    },
  );
  if (!response.ok) throw new Error('npm unavailable');
  const value = await response.json();
  if (value?.name !== pkg || typeof value.version !== 'string' || value.version.length > 64)
    throw new Error('Unexpected package');
  const version: string = value.version;
  const order = compareStable(installed, version);
  if (order === null) throw new Error('Only stable versions can be compared');
  return { pkg, version, order };
}

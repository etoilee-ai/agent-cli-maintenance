// The npm UI is a host of the existing JSON protocol. Reports and shell display
// strings never authorize execution. Only a fresh native plan can do that.
import { createInterface } from 'node:readline/promises';
import { lstatSync, mkdtempSync, readlinkSync, realpathSync, renameSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, dirname, join, isAbsolute, relative } from 'node:path';
import { run } from './client.mjs';
import { display, palette, projectBin, shellCheck, unsafe } from './terminal.mjs';

const providers = {
  codex: { command: 'codex', package: '@openai/codex' },
  'claude-code': { command: 'claude', package: '@anthropic-ai/claude-code' },
};
const usage = 'Usage: agent-cli-maintenance fix <codex|claude-code> [--npm-target X.Y.Z] (interactive terminal only)';
const yes = answer => answer.trim().toLowerCase() === 'y';

const stable = /^(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})$/;
async function latest(pkg, request, signal) {
  const url = 'https://registry.npmjs.org/' + pkg.replace('/', '%2f') + '/latest';
  const controller = new AbortController();
  const abort = () => controller.abort();
  const timer = setTimeout(abort, 8000);
  signal.addEventListener('abort', abort, { once: true });
  let data;
  try {
    const response = await request(url, { redirect: 'error', signal: controller.signal });
    if (!response.ok) throw new Error('Registry unavailable');
    data = await response.json();
  } finally {
    clearTimeout(timer);
    signal.removeEventListener('abort', abort);
  }
  if (
    data.name !== pkg ||
    typeof data.version !== 'string' ||
    data.version.length > 64 ||
    !stable.test(data.version)
  )
    throw new Error('Invalid registry response');
  return data.version;
}

function compareStable(installed, published) {
  if (!installed || !stable.test(installed) || !stable.test(published)) return null;
  const a = installed.split('.').map(BigInt);
  const b = published.split('.').map(BigInt);
  const i = a.findIndex((v, index) => v !== b[index]);
  return i < 0 ? 0 : a[i] < b[i] ? -1 : 1;
}

function comparison(installed, published) {
  const order = compareStable(installed, published);
  if (order === null) return 'Only measured stable versions are compared.';
  return order === 0 ? 'Matches npm latest.' : order < 0 ? 'Below npm latest.' : 'Above npm latest.';
}

function offPath(row) {
  if (!row || row.desktop || row.application_owner || !row.launch.executable) return false;
  const dirs = (process.env.PATH ?? '').split(delimiter).filter(isAbsolute);
  return ![row.launch.executable, ...(row.aliases ?? [])].some(file =>
    dirs.some(dir => relative(dir, dirname(file)) === ''),
  );
}

function pathGuide(command, rows, selected, print) {
  const windows = process.platform === 'win32';
  print('Check the shell you actually use. Run this at the shell prompt.');
  print(shellCheck(command));
  if (selected)
    print('Compare the first result with ' + display(selected.launch.executable));
  else print('Check the first result for an alias, function or unexpected path.');
  if (offPath(selected))
    print(
      'The selected launcher is outside PATH. Check explicit overrides and the trusted installation directory.',
    );
  if (projectBin(selected?.launch.executable)) {
    print('Check the project path in your original shell before changing PATH.');
    return;
  }
  if (rows.some(row => row.requires_pin))
    print(
      'Pinned entries need an explicit trusted executable in your app. PATH cannot distinguish launchers in the same directory. Check any AGENT_CLI_' +
        command.toUpperCase() +
        '_PATH override.',
    );
  for (const row of rows) {
    if (!row.desktop && !row.application_owner && row.search_dir && !row.requires_pin && !row.launch.problem)
      print('  ' + (row.launch.method ?? 'Check source') + ' directory  ' + display(row.search_dir));
  }
  if (
    rows.some(
      row =>
        row !== selected &&
        !row.requires_pin &&
        !projectBin(row.launch.executable) &&
        row.search_dir &&
        !row.launch.problem &&
        !row.desktop &&
        !row.application_owner,
    )
  ) {
    print(
      windows
        ? 'Move the preferred trusted directory earlier in your user Path using Environment Variables. Check system Path precedence.'
        : 'In your shell profile, put the preferred trusted bin directory before competing entries in PATH.',
    );
    print('Save the old order first. Reopen the terminal and editor, then check the path again.');
    print('If you trust that path, run ' + command + ' --version. Restore the old order to undo.');
  }
}

// Conservative cleanup: quarantine only a broken, user-owned link in a private
// user bin directory. Never touch its target, an app, a working CLI or a package.
function staleLink(row, command, home) {
  if (
    process.platform !== 'darwin' ||
    row.launch.problem !== 'broken_launcher' ||
    row.desktop ||
    row.application_owner ||
    row.requires_pin ||
    row.launch.method ||
    !isAbsolute(home) ||
    unsafe.test(home)
  )
    return;
  const path = row.launch.executable;
  if (![join(home, 'bin', command), join(home, '.local/bin', command)].includes(path)) return;
  try {
    const parent = dirname(path);
    if (realpathSync(parent) !== parent) return;
    for (let dir = parent; ; dir = dirname(dir)) {
      const info = lstatSync(dir);
      if (!info.isDirectory() || info.uid !== process.getuid() || info.mode & 0o022) return;
      if (dir === home) break;
      if (dirname(dir) === dir) return;
    }
    const stat = lstatSync(path, { bigint: true });
    if (!stat.isSymbolicLink() || stat.uid !== BigInt(process.getuid())) return;
    const target = readlinkSync(path);
    if (unsafe.test(target) || /\.app\/|node_modules\/|Cellar\/|Caskroom\//i.test(target)) return;
    try {
      statSync(path);
    } catch (error) {
      if (error.code === 'ENOENT')
        return { path, target, dev: stat.dev, ino: stat.ino, changed: stat.ctimeNs };
    }
  } catch {
    /* Inaccessible or changing entries require manual review. */
  }
}

// A rename may change ctime. Verify the moved inode and link contents before
// reporting success. A concurrent installer may already own the original name.
export function verifyBackup(backup, link) {
  try {
    const moved = lstatSync(backup, { bigint: true });
    if (
      moved.isSymbolicLink() &&
      moved.dev === link.dev &&
      moved.ino === link.ino &&
      readlinkSync(backup) === link.target
    )
      return;
  } catch {
    /* Give the recovery location even if the backup cannot be read. */
  }
  throw new Error(
    'Backup identity mismatch. Inspect ' +
      backup +
      ' and ' +
      link.path +
      ' before restoring. No automatic restore was attempted to avoid overwriting another entry.',
  );
}

async function cleanup(state, command, home, ask, print, call) {
  const { candidates: rows, selected: keep, reviewed } = state;
  const selected = keep?.launch.executable;
  const links = rows
    .filter(row => row.launch.executable !== selected)
    .map(row => staleLink(row, command, home))
    .filter(Boolean);
  if (!links.length) {
    print(
      'Keep app-owned copies. Review editor settings and other shells before removing a working copy with its original manager.',
    );
    print('No eligible unused broken links. No changes made.');
    return 'menu';
  }
  const key = reviewed.get(keep);
  if (!selected || !key) {
    print('No verifiable default launcher. Check PATH and the installation first. No changes made.');
    return 'menu';
  }
  if (keep.probe.status !== 'ok') {
    print('The selected launcher must pass a version check first. No changes made.');
    print('Choose [v] only if you trust every path on the confirmation list. Then choose [c] again.');
    return 'menu';
  }
  async function checkSelection() {
    const fresh = await call('resolve', { rememberedLauncher: selected, bindProbe: true });
    if (!fresh || fresh.problem || fresh.executable !== selected || fresh.probe_key !== key)
      throw new Error('Selection changed. Review the selected path and run fix again.');
  }
  const [link] = links;
  print('Keep       ' + display(selected));
  print('Back up    ' + display(link.path));
  print('Missing    ' + display(link.target));
  print('Only the dangling link moves to a new folder beside it.');
  print('To undo, move it back only if the original name is free.');
  print('Continue only if you own the link and no longer use it.');
  if ((await ask('Type MOVE to back up this link, or press Enter to cancel: ')) !== 'MOVE') {
    print('Cancelled. No changes made.');
    return 'menu';
  }
  await checkSelection();
  const row = rows.find(r => r.launch.executable === link.path);
  function recheck() {
    const fresh = staleLink(row, command, home);
    if (
      !fresh ||
      fresh.dev !== link.dev ||
      fresh.ino !== link.ino ||
      fresh.changed !== link.changed ||
      fresh.target !== link.target
    )
      throw new Error('Link changed. No move performed.');
  }
  recheck();
  const backup = join(mkdtempSync(join(dirname(link.path), '.agent-doctor-')), command);
  recheck();
  renameSync(link.path, backup);
  verifyBackup(backup, link);
  print(
    'Backup: ' + backup + '. To undo, move it back to ' + link.path + ' only if that name is still free.',
  );
  await checkSelection();
  print('Selected launcher unchanged.');
}

// Never rescan the entire search path with probes enabled after confirmation.
// Resolve and inspect each exact launcher under the same exclusive override.
function pin(command, path) {
  const key = 'AGENT_CLI_' + command.toUpperCase() + '_PATH';
  const env = { ...process.env };
  for (const name of Object.keys(env)) if (name.toUpperCase() === key) delete env[name];
  env[key] = path;
  return env;
}

async function probeReviewed(state, command, call) {
  const versions = new Map();
  for (const [row, key] of state.reviewed) {
    const path = row.launch.executable;
    const result = await call('inspect', { env: pin(command, path), expectedProbe: key });
    if (!result) {
      versions.set(key, { status: 'failed' });
      continue;
    }
    if (result.executable !== path || result.resolved !== row.launch.resolved)
      throw new Error('Launcher changed. Run fix again.');
    versions.set(key, { status: 'ok', version: result.version });
  }
  return versions;
}

export async function guide(
  agent,
  {
    ask,
    print,
    ui = palette({ isTTY: false }),
    invoke = run,
    request = fetch,
    npmTarget,
    home = homedir(),
    signal = new AbortController().signal,
  },
) {
  if (!Object.hasOwn(providers, agent)) throw new Error(usage);
  if (npmTarget !== undefined && !stable.test(npmTarget)) throw new Error(usage);
  const { command, package: pkg } = providers[agent];
  async function call(op, options = {}) {
    signal.throwIfAborted();
    const result = await invoke(op, agent, { ...options, signal });
    signal.throwIfAborted();
    // Only these structured candidate failures can be handled locally. Never
    // suppress cancellation, changed identities, or an incompatible helper.
    if (result.kind === 'error' && result.error.error === 'failed') {
      if (op === 'resolve' && options.bindProbe && result.error.desktop_diagnostic) return null;
      if (
        op === 'inspect' &&
        options.expectedProbe &&
        result.error.probe &&
        ['probe', 'timeout'].includes(result.error.category)
      )
        return null;
    }
    if (result.kind === 'error')
      throw new Error(
        result.error.error +
          ' — ' +
          display(result.error.detail) +
          ' Review the current state before retrying.',
      );
    if (!result.ok) throw new Error(op + ' did not pass verification. Recheck the installation.');
    return result.value;
  }
  async function inventory(versions = new Map()) {
    const { candidates } = await call('discover', { probe: false });
    const reviewed = new Map();
    for (const row of candidates) {
      const { executable, resolved, node, problem } = row.launch;
      if (
        row.probe.status !== 'not_requested' ||
        problem ||
        !executable ||
        !resolved ||
        !isAbsolute(executable) ||
        [executable, resolved, node].some(part => part && unsafe.test(part))
      )
        continue;
      const bound = await call('resolve', {
        env: pin(command, executable),
        rememberedLauncher: executable,
        bindProbe: true,
      });
      if (!bound) {
        row.probe = { status: 'unavailable' };
        continue;
      }
      if (
        bound.executable !== executable ||
        bound.resolved !== resolved ||
        bound.node !== node ||
        bound.problem ||
        !bound.probe_key
      )
        throw new Error('Launcher changed. Run fix again to review the current paths.');
      reviewed.set(row, bound.probe_key);
      if (versions.has(bound.probe_key)) row.probe = versions.get(bound.probe_key);
    }
    const launch = await call('resolve');
    const selected = candidates.find(
      c =>
        !launch.problem &&
        !c.launch.problem &&
        c.launch.executable === launch.executable &&
        c.launch.resolved === launch.resolved &&
        c.launch.method === launch.method &&
        c.launch.node === launch.node,
    );
    return {
      candidates,
      selected,
      reviewed,
      missing: !candidates.length && launch.problem === 'missing_cli',
    };
  }
  const name = agent === 'codex' ? 'Codex CLI' : 'Claude Code';
  function show({ candidates, selected, reviewed }, details = false) {
    const path = selected?.launch.executable;
    const version = selected?.probe.version;
    const others = candidates.length - 1;
    if (!details && path) {
      const issue = !reviewed.has(selected) ? 'Unavailable' :
        selected.probe.status === 'failed' ? 'Version check failed' : undefined;
      print(ui.bold(name) + (issue ? ui.warn(' · ' + issue) : version ? ui.ok('  ' + display(version)) : ''));
      print('  ' + display(path));
      if (others) print(ui.muted('  + ' + others + (others === 1 ? ' other launcher' : ' other launchers')));
      if (candidates.some(row => row !== selected && (!reviewed.has(row) || row.probe.status === 'failed')))
        print(ui.warn('! Another launcher needs review. See details.'));
      if (selected.desktop || selected.application_owner) print('Update through the parent app.');
      if (projectBin(path)) print(ui.warn('! Project launcher selected. Check your shell before updating.'));
      else if (offPath(selected)) print(ui.warn('! Installed but not on PATH.'));
      return;
    }
    print(ui.bold(name) + ui.muted(' · ' + candidates.length + (candidates.length === 1 ? ' launcher' : ' launchers')));
    if (projectBin(selected?.launch.executable)) {
      print(ui.warn('! Project launcher selected. Check your shell path before updating.'));
      print('npx can put project launchers first on PATH.');
    } else if (offPath(selected))
      print(ui.warn('! Installed but not on PATH. Your shell may not find this launcher.'));
    for (const row of candidates) {
      const owner =
        row.application_owner?.name ?? (row.desktop?.claude_desktop?.publisher ? 'Claude Desktop' : null);
      const source =
        owner ||
        (row.desktop
          ? 'Check app publisher'
          : projectBin(row.launch.executable)
            ? 'Project'
            : (row.launch.method ?? 'Unknown source'));
      const issue =
        row.launch.problem ||
        (!reviewed.has(row) ? 'unavailable' : row.probe.status === 'failed' ? 'failed' : null);
      const status = issue
        ? ui.error(display(issue).replaceAll('_', ' '))
        : row.probe.version
          ? ui.ok(display(row.probe.version))
          : ui.muted('Not checked');
      const name = selected === row ? ui.key('› ' + display(source)) : '  ' + display(source);
      print(
        '\n' +
          name +
          '  ' +
          status +
          (selected === row ? ui.key('  Selected by Doctor') : '') +
          '\n  ' +
          ui.muted(display(row.launch.executable ?? '(no path)')),
      );
    }
    if (!selected)
      print(ui.warn('No usable default matched. Check PATH and overrides before installing or repairing.'));
    else if (selected.desktop || selected.application_owner)
      print('Review the parent app and update it through its publisher.');
    else if (candidates.some(c => c.desktop || c.application_owner))
      print('Keep app-managed copies. Update them separately through their parent apps.');
  }

  function showProbePaths(rows) {
    for (const { launch } of rows) {
      print('  ' + display(launch.executable) +
        (launch.resolved !== launch.executable ? ' → ' + display(launch.resolved) : ''));
      if (launch.node) print('  Node: ' + display(launch.node));
    }
  }

  async function chooseAction(prompt, menu, state) {
    const details = ui.muted('   [d] Details  ');
    let action = (await ask(prompt + details)).trim().toLowerCase();
    if (action === 'd' || action === 'm') {
      show(state, true);
      for (const [key, label] of menu) print(ui.key('[' + key + '] ') + label);
      action = (await ask('Choose an action or press Enter to go back: ')).trim().toLowerCase();
      if (!action) return null;
      // Consent at a different prompt never substitutes for a version check.
      if (action === 'y') return null;
    }
    return action;
  }

  let state = await inventory();
  let npmLatest;
  let retryPreview = false;
  let expectedPath = state.selected?.launch.executable;
  show(state);
  for (;;) {
    const { candidates, selected, missing } = state;
    const path = selected?.launch.executable;
    if (npmTarget && (!path || path !== expectedPath || selected.launch.method !== 'npm')) {
      print(ui.warn('Expected the same npm installation. Check the shell path and run Doctor again.'));
      return;
    }
    const canPlan =
      path &&
      state.reviewed.has(selected) &&
      !selected.desktop &&
      !selected.application_owner &&
      selected.launch.method &&
      !selected.requires_pin &&
      !unsafe.test(path) &&
      !projectBin(path) &&
      ['not_requested', 'ok'].includes(selected.probe.status);
    let action = 'u';
    let approved;
    if (retryPreview && !canPlan) throw new Error('Cannot preview this launcher. Run Doctor again.');
    if (!retryPreview) {
      const menu = new Map();
      if (state.reviewed.size) menu.set('v', 'Check versions');
      menu.set('p', 'Show PATH check and exit');
      menu.set('l', 'Check npm online');
      menu.set('c', 'Review cleanup');
      if (canPlan) menu.set('u', 'Preview update');
      if (missing) menu.set('i', 'Preview first installation');

      const single = selected && candidates.length === 1 && state.reviewed.has(selected) &&
        !selected.desktop && !selected.application_owner && !projectBin(path) && !offPath(selected);
      const goal = selected?.launch.method === 'npm' ? npmTarget ?? npmLatest : undefined;
      const measured = selected?.probe.status === 'ok' ? selected.probe.version : undefined;
      const order = goal && measured ? compareStable(measured, goal) : null;
      let next;
      let prompt = ui.key('[Enter] Finish');
      if (order !== null && order >= 0) {
        print(ui.ok('✓ Update goal reached') + ' · Target ' + goal);
        if (single) return;
      } else if (canPlan && order === -1 && (single || npmTarget)) {
        print(ui.warn('↑ npm update available  ' + display(measured) + ' → ' + goal));
        next = 'u';
        prompt = 'Review update? [y/N]';
      } else if (single && selected.probe.status === 'not_requested') {
        // The compact confirmation only covers this exact, visible launcher.
        if (selected.launch.resolved !== path) print('  → ' + display(selected.launch.resolved));
        if (selected.launch.node) print('  Node: ' + display(selected.launch.node));
        next = 'v';
        prompt = 'Trust this launcher and run it to check the version? [y/N]';
      } else if (single && measured) {
        if (goal && order === null) print(ui.warn('Cannot compare this version with ' + goal + '.'));
        else if (goal) print(ui.warn('Review this installation before updating to ' + goal + '.'));
        else if (canPlan && selected.launch.method === 'npm' && stable.test(measured)) {
          next = 'l';
          prompt = 'Check npm for updates online? [y/N]';
        } else {
          print(ui.ok('✓ Version checked'));
          return;
        }
      } else if (missing) {
        next = 'i';
        prompt = 'Preview installation? Allow a version probe only if you trust the search paths. [y/N]';
      } else if (!selected || offPath(selected) || projectBin(path)) {
        next = 'p';
        prompt = 'Show the PATH check and exit? [y/N]';
      }
      action = await chooseAction(prompt, menu, state);
      if (action === null) continue;
      if (action === 'y' && next) {
        action = next;
        approved = next;
      }
    }
    retryPreview = false;
    signal.throwIfAborted();
    if (!action || action === 'q' || action === 'n') return;
    if (action === 'v' && state.reviewed.size) {
      if (approved !== 'v') {
        print('Only these paths will be checked:');
        showProbePaths(state.reviewed.keys());
      }
      if (approved === 'v' || yes(await ask('Run these launchers for versions? Trust every path first. [y/N] '))) {
        const key = state.reviewed.get(selected);
        const versions = await probeReviewed(state, command, call);
        state = await inventory(versions);
        if (
          !state.selected ||
          state.selected.launch.executable !== path ||
          key !== state.reviewed.get(state.selected) ||
          !state.selected.probe.version
        )
          npmLatest = undefined;
        show(state);
      }
    } else if (action === 'l') {
      npmLatest = undefined;
      try {
        const version = await latest(pkg, request, signal);
        npmLatest = version;
        print(pkg + ' · npm latest ' + version + '. ' + comparison(selected?.probe.version, version));
        if (selected?.launch.method !== 'npm') print('Other release channels can differ.');
        if (npmTarget && npmTarget !== version) print('Keeping the original npm goal ' + npmTarget + '.');
      } catch {
        signal.throwIfAborted();
        print('Could not verify npm latest. No version assumed.');
        return;
      }
    } else if (action === 'p') {
      pathGuide(command, candidates, selected, print);
      return;
    } else if (action === 'c') {
      if ((await cleanup(state, command, home, ask, print, call)) === 'menu') continue;
      return;
    } else if (action === 'i' && missing) {
      npmLatest = undefined;
      state = await inventory();
      if (!state.missing) {
        show(state);
        continue;
      }
      if (
        approved !== 'i' && !yes(
          await ask(
            'The preview may run a version probe if a CLI appears. Continue only if you trust the search paths. [y/N] ',
          ),
        )
      )
        return;
      const plan = await call('install-plan');
      print(
        display(
          [plan.action, plan.publisher, plan.source, plan.location, plan.detail].filter(Boolean).join(' · '),
        ),
      );
      print('No installation requested. Review the source and location before using install.');
      return;
    } else if (action === 'u' && canPlan) {
      // A goal describes the expected outcome only. Every attempt still needs a
      // newly bound plan, user review and explicit confirmation.
      const plan = await call('plan', { rememberedLauncher: path });
      if (
        plan.executable !== path ||
        plan.method !== selected.launch.method ||
        plan.application_owner ||
        plan.desktop ||
        !plan.plan.automatic ||
        !plan.target_key ||
        !plan.program ||
        [plan.program, ...plan.args].some(s => unsafe.test(s))
      ) {
        print(
          'Manual review required: ' + (plan.plan.reason ?? 'cannot bind this update') + '. No changes made.',
        );
        return;
      }
      const target = plan.method === 'npm' ? npmTarget ?? npmLatest : undefined;
      print('\n' + ui.bold('Preview update') + '  ·  ' + display(plan.method));
      print('  Target    ' + ui.key(display(path)));
      print('  Version   ' + (selected.probe.version ? display(selected.probe.version) : 'Not checked'));
      const shown = [plan.program, ...plan.args].map(arg =>
        /^[a-zA-Z0-9@._:/+-]+$/.test(arg) ? arg : JSON.stringify(arg));
      print('  Updater   ' + shown.join(' '));
      if (target) print('  npm goal  ' + target);
      print(ui.warn('! Close active sessions first.'));
      if (plan.remove_env.length) print('Clears for the updater: ' + display(plan.remove_env.join(', ')));
      if (plan.method === 'homebrew') print('Homebrew metadata will be refreshed first.');
      if ((await ask(ui.warn('Type UPDATE to proceed') + '   [Enter] Cancel  ')) !== 'UPDATE') {
        print('Cancelled. No changes made.');
        continue;
      }
      const result = await call('update', {
        expectedTarget: plan.target_key,
        onProgress: event => print(display(event.phase)),
      });
      const after = result.after.installation;
      if (after.executable !== path || after.method !== plan.method)
        throw new Error('Selection changed after update. Recheck the installation.');
      const before = result.before?.version;
      const change = compareStable(before, after.version);
      const reached = target && compareStable(after.version, target);
      if (target && (reached === -1 || reached === null)) {
        print(ui.warn('! Update incomplete'));
        print('  Current  ' + display(after.version) + '   Target  ' + target);
        print('  ' + display(path) + ' · same path');
        const retry = await ask('Review another update? [y/N] ');
        if (!yes(retry) && retry.trim().toLowerCase() !== 'u') return;
        state = await inventory();
        if (state.selected?.launch.executable !== path || state.selected.launch.method !== 'npm')
          throw new Error('Selection changed. Run Doctor again before updating.');
        expectedPath = path;
        npmTarget = target;
        show(state);
        retryPreview = true;
        continue;
      }
      const detail = display(path) + ' · ' + display(before ?? 'unknown') + ' → ' + display(after.version);
      if (before === after.version) print(ui.warn('! Version unchanged · ') + detail);
      else if (change === 1) print(ui.warn('! Version is lower · ') + detail);
      else if (change === -1) print(ui.ok('✓ Verified update · ') + detail);
      else print(ui.warn('! Version comparison unavailable · ') + detail);
      if (change === -1) print('Open a new terminal to use the updated version.');
      else print('Check the first result in a new terminal with ' + ui.key(shellCheck(command)));
      return;
    } else print('Choose a listed action or press Enter to exit.');
  }
}

export async function interactiveFix(args) {
  if (args.length === 1 && ['-h', '--help'].includes(args[0])) return console.log(usage);
  if (
    !(args.length === 1 || (args.length === 3 && args[1] === '--npm-target' && stable.test(args[2]))) ||
    !Object.hasOwn(providers, args[0]) ||
    !process.stdin.isTTY ||
    !process.stdout.isTTY
  ) {
    console.error(usage);
    process.exitCode = 2;
    return;
  }
  const terminal = createInterface({ input: process.stdin, output: process.stdout });
  const stop = new AbortController();
  const cancel = () => stop.abort();
  terminal.on('SIGINT', cancel);
  terminal.on('close', cancel);
  process.on('SIGINT', cancel);
  process.on('SIGTERM', cancel);
  try {
    await guide(args[0], {
      npmTarget: args[2],
      ask: question => terminal.question(question, { signal: stop.signal }),
      print: line => console.log(line),
      ui: palette(),
      signal: stop.signal,
    });
  } catch (error) {
    console.error(
      palette(process.stderr).error(
        stop.signal.aborted ? 'Cancelled. Check the selected path before retrying.' : display(error.message),
      ),
    );
    process.exitCode = 1;
  } finally {
    terminal.close();
    process.off('SIGINT', cancel);
    process.off('SIGTERM', cancel);
  }
}

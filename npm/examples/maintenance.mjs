// A caller owns policy, presentation and signals. The library owns maintenance and cleanup.
import { run, TransportError } from '@etoilee-ai/agent-cli-maintenance/client';

const help = `node npm/examples/maintenance.mjs [--agent codex|claude-code] [--action ACTION]
  ACTION: inspect (default), verify, plan, install-plan, update, install, auth-status, login
  --minimum VERSION          Caller-owned minimum; no default
  --channel-version VERSION  Caller-known channel version; no default
  --cancel-after-ms N         Request cancellation after N milliseconds
  --cancel-stdin              First stdin line must be exactly cancel followed by LF
  --executable PATH          Use a locally built maintenance binary
Update/install/login explicitly authorize those operations. Ctrl-C/SIGTERM requests
cancellation and waits for cleanup. See docs/examples.md.`;

function argumentsForDemo(argv) {
  const args = { agent: 'codex', action: 'inspect', options: {}, cancelAfter: undefined, cancelStdin: false };
  for (let index = 0; index < argv.length; index++) {
    const flag = argv[index];
    if (flag === '--cancel-stdin') { args.cancelStdin = true; continue; }
    const value = argv[++index];
    if (!value || value.startsWith('--')) throw new TypeError(`Missing value for ${flag}`);
    switch (flag) {
      case '--agent': args.agent = value; break;
      case '--action': args.action = value; break;
      case '--minimum': args.options.minimum = version(value); break;
      case '--channel-version': args.options.channelVersion = version(value); break;
      case '--executable': args.options.executable = value; break;
      case '--cancel-after-ms': {
        const milliseconds = Number(value);
        if (!/^\d+$/.test(value) || !Number.isSafeInteger(milliseconds) || milliseconds > 2147483647) throw new TypeError('Invalid cancellation delay');
        args.cancelAfter = milliseconds;
        break;
      }
      default: throw new TypeError(`Unknown option: ${flag}`);
    }
  }
  if (!['codex', 'claude-code'].includes(args.agent)) throw new TypeError(`Unknown agent: ${args.agent}`);
  if (!['inspect', 'verify', 'plan', 'install-plan', 'update', 'install', 'auth-status', 'login'].includes(args.action)) throw new TypeError(`Unknown action: ${args.action}`);
  if ((args.options.minimum !== undefined || args.options.channelVersion !== undefined) && !['verify', 'update', 'install', 'install-plan'].includes(args.action)) throw new TypeError('Version requirements apply to verify, update, install and install-plan');
  return args;
}

function version(value) {
  // SemVer syntax and the native parser's u64 bounds, without adding a runtime dependency.
  const parts = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/.exec(value);
  if (!parts || parts[0] !== value || parts.slice(1, 4).some(part => BigInt(part) > 18446744073709551615n) || parts[4]?.split('.').some(part => /^0\d+$/.test(part))) throw new TypeError(`Invalid version: ${value}`);
  return value;
}

async function execute(args) {
  const controller = new AbortController();
  const stop = () => controller.abort();
  // Snapshot once so planning and execution receive the same host environment.
  const options = { ...args.options, env: { ...process.env }, signal: controller.signal,
    onProgress: event => console.error('progress:', event.phase) };
  process.on('SIGINT', stop);
  process.on('SIGTERM', stop);
  let control = '';
  const input = chunk => {
    control += chunk.toString('utf8');
    // Accept just one bounded control line; EOF alone is not cancellation.
    if (control.includes('\n') || control.length >= 32) {
      if (control.split('\n', 1)[0] === 'cancel' && control.includes('\n')) stop();
      process.stdin.removeListener('data', input);
      process.stdin.pause();
    }
    control = control.slice(0, 32);
  };
  if (args.cancelStdin) process.stdin.on('data', input);
  const timer = args.cancelAfter === undefined ? undefined : setTimeout(stop, args.cancelAfter);
  try {
    if (args.action === 'update') {
      // Identity planning does not accept version-policy flags; apply them at execution.
      const planned = await run('plan', args.agent, { ...options, minimum: undefined, channelVersion: undefined });
      if (planned.kind === 'error' || !planned.ok) return planned;
      console.error('plan:', JSON.stringify(planned.value));
      if (!planned.value.plan.automatic || !planned.value.target_key) {
        // A manual plan is a caller decision, never a command to execute automatically.
        return { kind: 'manual', ok: false, plan: planned.value };
      }
      options.expectedTarget = planned.value.target_key;
    } else if (args.action === 'install') {
      const planned = await run('install-plan', args.agent, options);
      if (planned.kind === 'error' || !planned.ok) return planned;
      console.error('install plan:', JSON.stringify(planned.value));
    }
    // Await even after abort: the native process must finish cleaning up its children.
    return await run(args.action, args.agent, options);
  } finally {
    clearTimeout(timer);
    process.removeListener('SIGINT', stop);
    process.removeListener('SIGTERM', stop);
    if (args.cancelStdin) { process.stdin.removeListener('data', input); process.stdin.pause(); }
  }
}

if (process.argv.includes('--help')) {
  console.log(help);
} else {
  let args;
  try { args = argumentsForDemo(process.argv.slice(2)); }
  catch (error) { console.error(`${error.message}\n${help}`); process.exitCode = 2; }
  if (args) {
    try {
      const result = await execute(args);
      console.log(JSON.stringify(result));
      process.exitCode = result.ok ? 0 : 1;
    } catch (error) {
      // No trustworthy native response: inspect/replan before any caller-authorized retry.
      console.error(JSON.stringify({ kind: error instanceof TransportError ? 'transport_error' : 'demo_error', message: error.message }));
      process.exitCode = 1;
    }
  }
}

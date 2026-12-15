import { isAbsolute } from 'node:path';
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
const schema = JSON.parse(readFileSync(new URL('./protocol.schema.json', import.meta.url)));
const shapes = { doctor: 'DoctorReport', discover: 'Discovery', check: 'Check', capabilities: 'Capabilities', resolve: 'LaunchInfo', inspect: 'Inspection', verify: 'Verification', plan: 'UpdatePlan', 'install-plan': 'CliInstallPlan', install: 'Install', update: 'Update', 'login-plan': 'LoginPlan', 'auth-status': 'Authentication', login: 'Authentication' };
const timeoutOperations = {
  probeMs: ['doctor', 'discover', 'check', 'verify', 'inspect', 'install-plan', 'install', 'update'],
  authenticationMs: ['check', 'auth-status', 'login-plan', 'login', 'install'],
  updateMs: ['update'],
  installMs: ['install'],
  downloadStallMs: ['install'],
  loginMs: ['login'],
  cleanupMs: ['doctor', 'discover', 'check', 'verify', 'inspect', 'install-plan', 'install', 'update', 'auth-status', 'login-plan', 'login'],
  totalMs: ['doctor', 'discover', 'check', 'verify', 'inspect', 'install-plan', 'install', 'update', 'auth-status', 'login-plan', 'login'],
};
function matches(value, shape) {
  if (Object.hasOwn(shape, 'const')) return value === shape.const;
  if (shape.$ref) return matches(value, schema.$defs[shape.$ref.split('/').at(-1)]);
  if (shape.enum) return shape.enum.includes(value);
  if (shape.anyOf || shape.oneOf) return (shape.anyOf ?? shape.oneOf).some(s => matches(value, s));
  if (shape.allOf) return shape.allOf.every(s => matches(value, s));
  if (Array.isArray(shape.type)) return shape.type.some(type => matches(value, { ...shape, type }));
  if (shape.type === 'null') return value === null;
  if (shape.type === 'array') return Array.isArray(value) && value.every(v => matches(v, shape.items));
  if (shape.type === 'object') return value !== null && typeof value === 'object' && !Array.isArray(value) && (shape.required ?? []).every(k => Object.hasOwn(value, k)) && Object.entries(shape.properties ?? {}).every(([k, s]) => !Object.hasOwn(value, k) || matches(value[k], s));
  if (shape.type === 'integer') return Number.isInteger(value);
  return typeof value === shape.type;
}

import { executablePath } from './index.mjs';

/** Transport failure: no trustworthy complete native response was received. */
export class TransportError extends Error {
  constructor(message, options) { super(message, options); this.name = 'TransportError'; }
}

function validVersion(value) {
  const parts = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/.exec(value);
  return parts && parts[0] === value && parts.slice(1, 4).every(part => BigInt(part) <= 18446744073709551615n) && !parts[4]?.split('.').some(part => /^0\d+$/.test(part));
}

/** Run one operation and wait for native cleanup, including after cancellation. */
export function run(operation, agent, options = {}) {
  if (typeof operation !== 'string' || !Object.hasOwn(shapes, operation) || typeof agent !== 'string' || !agent || agent.startsWith('-')) return Promise.reject(new TypeError('Invalid operation or agent'));
  if (options === null || typeof options !== 'object' || Array.isArray(options)) return Promise.reject(new TypeError('Invalid options'));
  const args = [operation, agent, '--cancel-stdin'];
  for (const [key, flag] of [['minimum', '--minimum'], ['channelVersion', '--channel-version'], ['expectedTarget', '--expect-target']]) {
    if (options[key] !== undefined) {
      const supported = key === 'expectedTarget' ? ['update', 'auth-status'].includes(operation) : ['check', 'verify', 'update', 'install', 'install-plan'].includes(operation);
      if (!supported) return Promise.reject(new TypeError(`${key} is not supported for ${operation}`));
      if (typeof options[key] !== 'string' || !options[key]) return Promise.reject(new TypeError(`Invalid ${key}`));
      if (key !== 'expectedTarget' && !validVersion(options[key])) return Promise.reject(new TypeError(`Invalid ${key} version`));
      args.push(flag, options[key]);
    }
  }
  if (options.bindProbe !== undefined) {
    if (operation !== 'resolve' || typeof options.bindProbe !== 'boolean') return Promise.reject(new TypeError('Invalid bindProbe'));
    if (options.bindProbe) args.push('--bind-probe');
  }
  if (options.expectedProbe !== undefined) {
    if (operation !== 'inspect' || typeof options.expectedProbe !== 'string' || !options.expectedProbe) return Promise.reject(new TypeError('Invalid expectedProbe'));
    args.push('--expect-probe', options.expectedProbe);
  }
  if (options.probe !== undefined) {
    if (!['doctor', 'discover'].includes(operation) || typeof options.probe !== 'boolean') return Promise.reject(new TypeError('Invalid probe'));
    if (options.probe) args.push('--probe');
  }
  if (options.searchDirs !== undefined) {
    if (operation === 'capabilities' || !Array.isArray(options.searchDirs)) return Promise.reject(new TypeError('Invalid searchDirs'));
    for (const dir of options.searchDirs) {
      if (typeof dir !== 'string' || !isAbsolute(dir) || dir.includes('\0')) return Promise.reject(new TypeError('Invalid search directory'));
      args.push('--search-dir', dir);
    }
  }
  if (options.rememberedLauncher !== undefined) {
    const path = options.rememberedLauncher;
    if (!['check', 'resolve', 'plan', 'login', 'login-plan', 'auth-status'].includes(operation) || typeof path !== 'string' || !isAbsolute(path) || path.includes('\0')) return Promise.reject(new TypeError('Invalid rememberedLauncher'));
    args.push('--remembered-launcher', path);
  }
  if (options.timeouts !== undefined) {
    const limits = options.timeouts;
    if (!limits || typeof limits !== 'object' || Array.isArray(limits) || ['plan', 'resolve', 'capabilities'].includes(operation)) return Promise.reject(new TypeError('Invalid timeouts'));
    for (const [key, ms] of Object.entries(limits)) {
      if (['doctor', 'discover'].includes(operation) && !options.probe && key !== 'totalMs') return Promise.reject(new TypeError('Phase timeouts require probe'));
      if (!Object.hasOwn(timeoutOperations, key) || !timeoutOperations[key].includes(operation)) return Promise.reject(new TypeError(`Unsupported timeout ${key} for ${operation}`));
      if (!Number.isInteger(ms) || ms < 1 || ms > 0xffffffff) return Promise.reject(new TypeError(`Invalid timeout ${key}`));
      const phase = key === 'downloadStallMs' ? 'download-stall' : key.slice(0, -2);
      args.push(`--${phase}-timeout-ms`, String(ms));
    }
  }
  if (options.timeoutMs !== undefined && (!Number.isFinite(options.timeoutMs) || options.timeoutMs < 0 || options.timeoutMs > 2 ** 31 - 1)) return Promise.reject(new TypeError('Invalid timeoutMs'));
  if (options.signal?.aborted) return Promise.reject(new TransportError('Operation cancelled before launch'));
  return new Promise((resolve, reject) => {
    let child;
    try { child = spawn(options.executable ?? executablePath(), args, { env: options.env ?? process.env, cwd: options.cwd, windowsHide: true, stdio: ['pipe', 'pipe', 'pipe'] }); }
    catch (error) { reject(new TransportError('Could not start maintenance', { cause: error })); return; }
    let output = '', pending = '', bytes = 0, failure, timer;
    let cancelled = false;
    const cancel = () => {
      if (!cancelled) { cancelled = true; child.stdin.end('cancel\n'); }
    };
    const fail = error => { failure ??= error; cancel(); };
    child.stdin.on('error', () => {}); // Early exit may close the cancellation pipe.
    const abort = () => cancel();
    options.signal?.addEventListener('abort', abort, { once: true });
    if (options.signal?.aborted) cancel();
    if (options.timeoutMs !== undefined) timer = setTimeout(cancel, options.timeoutMs);
    child.stdout.setEncoding('utf8');
    child.stderr.setEncoding('utf8');
    child.stdout.on('data', chunk => {
      bytes += Buffer.byteLength(chunk);
      if (bytes > 1024 * 1024) fail(new TransportError('Maintenance response exceeded 1 MiB'));
      else output += chunk;
    });
    child.stderr.on('data', chunk => {
      pending += chunk;
      if (Buffer.byteLength(pending) > 64 * 1024) { pending = ''; fail(new TransportError('Maintenance progress line exceeded 64 KiB')); return; }
      let newline;
      while ((newline = pending.indexOf('\n')) >= 0) {
        const line = pending.slice(0, newline); pending = pending.slice(newline + 1);
        let event;
        try { event = JSON.parse(line); } catch { continue; }
        // A newer installer can name an unfamiliar substep while keeping a
        // usable coarse phase and byte counts. Omit just that optional hint.
        if (typeof event?.step === 'string' && !matches(event.step, schema.$defs.InstallStep)) delete event.step;
        if (matches(event, schema.$defs.ProgressEvent)) {
          if (event.step != null && operation !== 'install') continue;
          if (event.bootstrap_bytes != null && (event.phase !== 'installing' || !Number.isSafeInteger(event.bootstrap_bytes) || event.bootstrap_bytes < 0)) continue;
          if (event.transfer != null) {
            const { id, received_bytes: bytes, total_bytes: total, state } = event.transfer;
            const exit = event.transfer.exit_code;
            if (exit != null && (!Number.isInteger(exit) || exit < 0 || exit >= 126 ||
                state === 'active' || (state === 'completed') !== (exit === 0))) continue;
            if (operation !== 'install' || event.phase !== 'installing' || event.bootstrap_bytes != null ||
                !Number.isSafeInteger(id) || id < 1 || !Number.isSafeInteger(bytes) || bytes < 0 ||
                (total != null && (!Number.isSafeInteger(total) || total <= 0 || total < bytes ||
                  (state === 'completed' && total !== bytes)))) continue;
          }
          try { options.onProgress?.(event); } catch (error) { fail(new TransportError('Progress callback failed', { cause: error })); }
        }
      }
    });
    child.on('error', error => { failure ??= new TransportError('Maintenance process failed', { cause: error }); });
    child.on('close', (code, signal) => {
      clearTimeout(timer); options.signal?.removeEventListener('abort', abort);
      if (failure) { reject(failure); return; }
      if (signal || code === null) { reject(new TransportError('Maintenance exited without confirmed completion')); return; }
      let response;
      try { response = JSON.parse(output); } catch (error) { reject(new TransportError('Invalid maintenance JSON response', { cause: error })); return; }
      if (!response || typeof response !== 'object' || Array.isArray(response)) { reject(new TransportError('Invalid maintenance response object')); return; }
      if (typeof response.error === 'string') {
        if (code === 0 || !matches(response, schema.$defs.ErrorResponse)) { reject(new TransportError('Inconsistent maintenance error response')); return; }
        resolve({ kind: 'error', ok: false, error: response });
      } else if ((options.bindProbe && (typeof response.probe_key !== 'string' || !response.probe_key)) ||
        !matches(response, schema.$defs[shapes[operation]])) reject(new TransportError('Maintenance response does not match the protocol'));
      else resolve({ kind: 'response', ok: code === 0, value: response });
    });
  });
}

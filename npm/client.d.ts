import type { Operation, LoginPlan, DoctorReport, Discovery, Check, Capabilities, LaunchInfo, Inspection, Verification, UpdatePlan, CliInstallPlan, Install, Update, Authentication, ErrorResponse, ProgressEvent } from './protocol.js';
export * from './protocol.js';
export interface Responses {
  doctor: DoctorReport;
  discover: Discovery;
  check: Check;
  capabilities: Capabilities;
  resolve: LaunchInfo & { probe_key?: string };
  inspect: Inspection;
  verify: Verification;
  plan: UpdatePlan;
  'install-plan': CliInstallPlan;
  install: Install;
  update: Update;
  'login-plan': LoginPlan;
  'auth-status': Authentication;
  login: Authentication;
}
export interface CommonRunOptions {
  signal?: AbortSignal;
  /** Requests cancellation at this time; resolution waits for native cleanup. */
  timeoutMs?: number;
  onProgress?: (event: ProgressEvent) => void;
  env?: Record<string, string | undefined>;
  cwd?: string;
  executable?: string;
}
/** Native positive millisecond budgets. Cleanup has its own allowance. */
export type NativeTimeouts<K extends Operation> = {
  totalMs?: number;
  cleanupMs?: number;
  probeMs?: K extends 'doctor' | 'discover' | 'check' | 'verify' | 'inspect' | 'install-plan' | 'install' | 'update' ? number : never;
  authenticationMs?: K extends 'check' | 'auth-status' | 'login-plan' | 'login' | 'install' ? number : never;
  updateMs?: K extends 'update' ? number : never;
  downloadStallMs?: K extends 'install' ? number : never;
  installMs?: K extends 'install' ? number : never;
  loginMs?: K extends 'login' ? number : never;
};
export type RunOptions<K extends Operation = Operation> = CommonRunOptions &
  (K extends 'doctor' | 'discover'
    ? { probe: true; timeouts?: NativeTimeouts<K> } | { probe?: false; timeouts?: { totalMs?: number; probeMs?: never; cleanupMs?: never } }
    : { probe?: never } & (K extends 'capabilities' | 'resolve' | 'plan' ? { timeouts?: never } : { timeouts?: NativeTimeouts<K> })) &
  (K extends 'capabilities' ? { searchDirs?: never } : { searchDirs?: readonly string[] }) &
  (K extends 'check' | 'verify' | 'update' | 'install' | 'install-plan'
    ? { minimum?: string; channelVersion?: string }
    : { minimum?: never; channelVersion?: never }) &
  (K extends 'check' | 'resolve' | 'plan' | 'login' | 'login-plan' | 'auth-status' ? { rememberedLauncher?: string } : { rememberedLauncher?: never }) &
  (K extends 'resolve' ? { bindProbe?: boolean } : { bindProbe?: never }) &
  (K extends 'inspect' ? { expectedProbe?: string } : { expectedProbe?: never }) &
  (K extends 'update' | 'auth-status' ? { expectedTarget?: string } : { expectedTarget?: never });
export type Result<T> = { kind: 'response'; ok: boolean; value: T } | { kind: 'error'; ok: false; error: ErrorResponse };
export declare class TransportError extends Error {}
export declare function run<K extends Operation>(operation: K, agent: string, options?: RunOptions<K>): Promise<Result<Responses[K]>>;

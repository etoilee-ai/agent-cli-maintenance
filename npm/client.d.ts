import type { Operation, Check, Capabilities, LaunchInfo, Inspection, Verification, UpdatePlan, CliInstallPlan, Install, Update, Authentication, ErrorResponse, ProgressEvent } from './protocol.js';
export * from './protocol.js';
export interface Responses {
  check: Check;
  capabilities: Capabilities;
  resolve: LaunchInfo;
  inspect: Inspection;
  verify: Verification;
  plan: UpdatePlan;
  'install-plan': CliInstallPlan;
  install: Install;
  update: Update;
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
export type RunOptions<K extends Operation = Operation> = CommonRunOptions &
  (K extends 'capabilities' ? { searchDirs?: never } : { searchDirs?: readonly string[] }) &
  (K extends 'check' | 'verify' | 'update' | 'install' | 'install-plan'
    ? { minimum?: string; channelVersion?: string }
    : { minimum?: never; channelVersion?: never }) &
  (K extends 'check' | 'resolve' | 'plan' | 'login' ? { rememberedLauncher?: string } : { rememberedLauncher?: never }) &
  (K extends 'update' ? { expectedTarget?: string } : { expectedTarget?: never });
export type Result<T> = { kind: 'response'; ok: boolean; value: T } | { kind: 'error'; ok: false; error: ErrorResponse };
export declare class TransportError extends Error {}
export declare function run<K extends Operation>(operation: K, agent: string, options?: RunOptions<K>): Promise<Result<Responses[K]>>;

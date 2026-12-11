import type { Operation, Inspection, Verification, UpdatePlan, CliInstallPlan, Install, Update, Authentication, ErrorResponse, ProgressEvent } from './protocol.js';
export * from './protocol.js';
export interface Responses {
  inspect: Inspection;
  verify: Verification;
  plan: UpdatePlan;
  'install-plan': CliInstallPlan;
  install: Install;
  update: Update;
  'auth-status': Authentication;
  login: Authentication;
}
export interface RunOptions {
  minimum?: string;
  channelVersion?: string;
  expectedTarget?: string;
  signal?: AbortSignal;
  /** Requests cancellation at this time; resolution waits for native cleanup. */
  timeoutMs?: number;
  onProgress?: (event: ProgressEvent) => void;
  env?: Record<string, string | undefined>;
  cwd?: string;
  executable?: string;
}
export type Result<T> = { kind: 'response'; ok: boolean; value: T } | { kind: 'error'; ok: false; error: ErrorResponse };
export declare class TransportError extends Error {}
export declare function run<K extends Operation>(operation: K, agent: string, options?: RunOptions): Promise<Result<Responses[K]>>;

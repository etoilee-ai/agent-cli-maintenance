# Changelog

## 0.3.0

- Refuse new work after unconfirmed cleanup or panic, including replacement clients sharing the same host gate. Expose read-only cleanup/admission status without confusing a waiting deadline with abandoned work.
- Derive environment snapshots with `with_environment` while preserving the client lifecycle and cancellation scope.
- Preserve typed invalid/oversized version probe errors, include optional structured `probe` diagnostics, and report final verification and cleanup stages directly. Worker panics report unconfirmed cleanup.
- Rust compatibility: `CliProbeError` gains variants and `ErrorResponse` gains an optional field; update exhaustive matches and struct literals. JSON protocol remains 2 with additive diagnostics.

## 0.2.1

- Prepared updates own runtime target names and can be stored or spawned across tasks without lifetime parameters.

- Compose high-level clients with host shutdown gates; account for queued workers and provide unified cancellation/confirmed cleanup.
- Prepare single-use updates with immutable environment, requirements and target identity.
- Add an independent desktop host with controller regressions and real window smoke tests on macOS and Windows.

## 0.2.0

- Independent maintenance library for Codex CLI and Claude Code, with caller-owned authorization, version requirements and recovery policy.
- Rust `MaintenanceClient` facade with environment snapshots, operation options, progress, cancellation, Tokio integration and bounded shutdown.
- Asynchronous Node `/client` API with operation-specific TypeScript options, validated inputs/results and cooperative cancellation on macOS and Windows.
- Explicit inspect, plan, install, update, verify and authentication operations. Target-bound updates retain the maintenance lock through final verification.
- JSON protocol 2 with shared Rust contract types, generated TypeScript declarations/schema and structured diagnostic categories, stages and recovery plans.
- Native environment/path handling, owned process-tree cleanup and selection checks around version probes.
- Runnable Rust and Node examples with isolated acceptance tests for maintenance, cancellation and caller-requested recovery.
- GitHub CI on macOS arm64 and Windows x64, Node.js 20/24 candidate tests, independent Rust/Node/TypeScript consumers, and published-archive integrity verification.
- Real upstream installation/update checks on relevant changes and scheduled runs; documentation and fixture changes retain candidate checks without unnecessary provider downloads.

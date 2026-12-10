# Changelog

## 0.2.0

- Minimum versions are supplied only by callers through `Requirements.minimum` or `--minimum`; provider metadata has no default floor. Authorization and user confirmation are caller policies.

- **Breaking:** use the `agent-cli-maintenance` executable, `AGENT_CLI_CODEX_PATH` / `AGENT_CLI_CLAUDE_PATH` overrides and the `agent-cli-maintenance` lock namespace; no legacy aliases or state migration are provided. Stop older maintenance processes before upgrading.
- **Breaking:** JSON protocol 2 removes host-only installation-plan fields and policy values. Rust probe errors use `CliProbeError` through `Error::Probe`; unconfirmed owned work reports `WORK_EXIT_UNCONFIRMED`.

- Reject selection and known npm payload changes during version verification, including the final update check.
- Cancel owned Unix processes on SIGTERM as well as Ctrl-C across maintenance and status probes.
- Retain cancellation across synchronous progress callbacks and phase transitions; document permanent Tokio signal dispositions.
- Preserve completed results after late cancellation and report signal-terminated authentication commands as failures.
- Isolate version probes to the supplied environment, home and working directory.
- Replace protected-system-shell fixtures with a native fixture and add shared macOS/Windows integration regressions.
- Document blocking Rust/Tokio integration, JSON results and recovery, installer trust and contributor checks.
- Add JSON `--help`/`--version` metadata, strict CI checks and Node.js 20/24 wrapper coverage.
- Update withdrawn pin-project-lite and serde lockfile entries to supported patch versions.
- Verify published npm/crates.io archives against tested candidates and run fresh registry consumers on macOS and Windows.
- Exercise real first installation and guarded native upgrades for both providers, with bootstrap drift checks and isolated CI homes.
- Add a stable required-checks branch gate and reject release tags outside merged main history.

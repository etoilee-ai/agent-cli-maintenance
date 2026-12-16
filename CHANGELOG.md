# Changelog

## Unreleased

## 0.6.7

- Healthy Codex and Claude Code checks with `doctor --probe --human` show the selected version and path, then exit.
- In `fix`, answer one question at a time. Press **d** to see other launchers and actions. **p** prints the PATH check once and returns to the shell.
- npm lookups remain optional. Review an available update with **y**. Each attempt still requires **UPDATE** after a fresh preview.
- A verified update shows the version change and exits. An incomplete npm update keeps its original goal for the next attempt.

## 0.6.6

- For both Codex and Claude Code, keep the copy your terminal already uses. Check the detected installer when a manual update is needed.
- Rechecking PATH keeps an available npm update separate from an attempted update. Unchanged healthy reports stay compact.
- Use npm `doctor <agent> --interactive` to copy or view the report. Choose **Paste & analyze** in the checker or paste manually. A terminal summary leads to the right JSON command.
- Follow **Check → Review → Verify** in `fix`. Use **m** for more options. A measured npm version at or above the goal can finish without another update. Check the result in a fresh terminal and choose **p** if it differs.

## 0.6.5

- Codex and Claude Code now keep your original update goal through repeated checks. See the installed and target versions together when an npm update falls short.
- The terminal and website both show **Update incomplete** below the npm goal. Choose **u** to review a fresh plan. Each attempt still requires **UPDATE**.
- Choose the first path your shell actually reports, another path or alias, or a missing command. Test a trusted PATH change in the current session before saving it.
- Review updates through the detected installer, open **View full report** directly, and get the right JSON command when a terminal summary belongs to the other checker.

## 0.6.4

- Both the Codex and Claude Code checkers show a single next step for a ready CLI, normal desktop coexistence, an available update, a missing PATH entry, competing versions, a broken launcher and a verified fix. Open **View full report** for paths and diagnostics.
- Choose **Check for updates** for a measured stable npm installation to compare it with the official package on npm. Only the package name is requested. Other installations keep their own update channel.
- Preview changes before applying them in your terminal. Recheck the intended installation and confirm the shell result before finishing. A version below the advertised update no longer counts as reaching that target.

## 0.6.3

- Agent Doctor flags independent installations outside PATH, even after a successful version check. Compare the shell result, review PATH and recheck to see when the same launcher becomes available.
- The web checkers recognize pasted `--human` summaries and offer a copyable JSON command. A files-only summary keeps version checks off.
- For multiple eligible installations, confirm the shell path and choose whether to switch, preview an update or keep the current setup. Review the current and preferred directory order, backup steps and how to undo the change.
- Recheck the selected path, installation method and measured version against your choice. Confirm the result in a fresh terminal before finishing.
- In npm `fix`, check a trusted npm launcher with **v** and compare it with npm latest using **l**. When a newer stable version is available, **u** previews the update. Applying it still requires **UPDATE**.
- The macOS cleanup preview separates the launcher to keep, the dangling link to back up and the missing target. Review the undo instructions before typing **MOVE**.

## 0.6.2

- The npm CLI restores the original PATH for recognizable npx prefixes in `doctor` and `fix`. Compare Doctor’s selection with the affected shell when aliases, overrides or project launchers are involved.
- Add `--human` to npm `doctor` for a readable terminal summary. Get color-coded next steps and update previews in `fix`. Cancel a preview to return to the menu. The default Doctor output and native protocol remain JSON.
- Agent Doctor now highlights one next step and compares measured versions, selected paths and broken launcher counts on recheck. Version checks stay enabled by default on the website. Uncheck before copying for a files-only report.
- Find both web checkers, terminal commands and developer integration instructions in the English and Chinese quick starts.

## 0.6.1

- Get provider-specific next steps in Agent Doctor and compare the selected path, measured version and launcher count on recheck. Both checkers now link to the guided repair command for eligible installations.
- The npm wrapper adds interactive `fix codex` and `fix claude-code`. Review trusted versions, npm latest, PATH and cleanup, then confirm a target-bound update and check the outcome. Native `resolve --bind-probe` and `inspect --expect-probe` provide an optional identity check for version probes.
- Swift `AgentCLIDiscovery` callers can replace the default Codex application roots, read application and bundle hints on candidates, and inspect skipped entries with `discoverDetailed`. Claude Desktop version rules and signature checks are unchanged.

## 0.6.0

- Run `agent-cli-maintenance doctor` to inspect Codex CLI and Claude Code together, or specify `codex` or `claude-code`. Add `--probe` only for trusted launchers to measure and compare versions.
- Identify the selected launcher, PATH matches, aliases and verified desktop owners. Separate app-managed versions from independent installations when reporting a newer local copy.
- Use the Agent Doctor website to simulate PATH order and analyze pasted reports in the browser. Suggested commands include `--probe` by default. Uncheck **Check versions** to inspect files only.
- **Upgrading from 0.5.0** — Update both Rust crates together and review exhaustive operation and result matches. JSON protocol 2 gains an optional `doctor` operation. Check the optional `capabilities.doctor` flag when using the Rust, Node or Swift client with older binaries.

## 0.5.0

- Discover Claude Desktop's fixed and downloaded Claude Code installations on macOS. Keep each path independently selectable, report the declared version and direct users to Claude Desktop for updates when publisher verification succeeds.
- Show Codex wrapper and native entry points separately, with independent launch and probe results. A verified native program can be recommended within its layout without changing an existing selection.
- Add the experimental `AgentCLIDiscovery` SwiftPM product for read-only macOS inventory and native signature verification without a helper. Use structured diagnostics to distinguish path, metadata, identity and signature failures.
- Revalidate CLI bundles on each verification. macOS signature checks can take several seconds. The Swift example shows how to coalesce requests and discard stale results when the selection changes. Cancelling a wait can leave a system check running in the background.
- **Upgrading from 0.4.0** — Update both Rust crates together and review struct literals for the new desktop and entry point fields. JSON protocol 2 remains in use. Allow for missing desktop fields when reading responses from older tools.

## 0.4.0

- Discover multiple Codex CLI and Claude Code installations, inspect launch paths and Node runtimes, and detect a missing or shadowed selection before login or maintenance. Use `check` to evaluate version, authentication and update options separately.
- On macOS, discover Codex bundled with ChatGPT or Codex. When signature checks confirm ownership, show the parent app as the update destination. Maintenance never updates a CLI inside an app bundle directly.
- Embed the SwiftPM client with matching Apple silicon and Intel Mac helpers, checksums and a revision-pinned manifest. Swift clients can opt into `.reuseForResolve` for trusted tools. The default checks every operation, and every resolve still checks the selected launcher.
- Use `login-plan` and guarded `auth-status` for host-managed sign-in. Configure native timeouts and optional download stall limits, and report installation steps, measured macOS transfer progress and per-attempt failure details.
- Add Intel Mac support alongside Apple silicon and Windows x64 in the npm package and native installation workflows.
- **Upgrading from 0.3.0** — Update both Rust crates together and review struct literals and exhaustive matches for new fields and variants, including `Timeouts`, `ErrorResponse` and operation results. JSON protocol 2 remains in use. Check `capabilities` before using the new operations with an older executable.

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

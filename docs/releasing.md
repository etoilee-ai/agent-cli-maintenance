# Release and upstream validation

## Prepare a version

Update the npm package, both Rust crate versions, the maintenance crate's contract dependency, Cargo.lock and CHANGELOG.md together. Versions must agree. Prepare these changes in a PR and wait for candidate validation before merging.

`required-checks` is the stable candidate-validation gate. Every PR must pass all of the following checks, including the runnable demos and their isolated provider fixtures.

- `changes` determines whether the installed-host tests must run a real npm CLI upgrade.
- `build` and `desktop` build and test the native CLI and the independent desktop controller and window on macOS arm64, macOS x64 and Windows x64.
- `pack-rust` verifies the Rust crates. `pack` packages the npm tarball and Swift tools from the tested native binaries.
- Both `embedded-swift` jobs (macOS arm64 and x64 with Node.js 24) compare the helper from the Swift tools archive byte for byte with the installed npm executable. They then build, sign and verify the Swift app.
- All six `installed-host` jobs test the installed candidate on the three platforms with Node.js 20 and 24.

A failed, skipped or cancelled prerequisite fails the gate, as does a missing or invalid upgrade decision from `changes`.

`upstream-checks` is the second main-branch gate: relevant source/installer changes must pass all real native compatibility jobs. Documentation, ordinary demo and fixture-only PRs skip those installations and still report a successful gate. Failed change detection never permits a skip. Both workflows still start on every PR, so required checks are never left pending by workflow-level path filters.

| Changed paths in a PR | Real native first install/upgrade | Real npm CLI upgrade in installed-host |
| --- | --- | --- |
| `src/`, `crates/`, Cargo manifests/lockfile, pinned Rust toolchain | Required | Required |
| Upstream manifest, compatibility driver/workflow, shared HTTP/process helpers, change detector | Required | Required |
| npm client/wrapper/protocol, package manifests/lockfile, packaging/consumer/smoke scripts, release workflow | Skipped | Required |
| Documentation, ordinary examples, demo/fixture/test-only changes | Skipped | Skipped |

The detector uses the PR's merge base, so unrelated updates to main do not trigger networked work. Renames and deletions out of a relevant directory are included. Main pushes, release tags and manual release-workflow runs always perform the real npm upgrade; scheduled/manual upstream runs always perform both providers' real native checks. Changing the detector itself runs both suites before merge.

The pack job checks each Mac binary's Mach-O CPU type and executable permissions and verifies the Windows PE machine type. Both macOS `installed-host` jobs on Node.js 24 compile the Swift example and exercise the installed executable selected by `executablePath()` with both isolated providers. The installed-host jobs run the same Node client and TypeScript consumers used after publication. On Node.js 24, all three targets also compile and run `examples/registry_consumer.rs` in a fresh project against extracted candidate crates. Only candidate verification uses local crate patches; published verification resolves exact versions from crates.io. These workflows use standard GitHub-hosted runners, read-only default permissions and credential-free checkout. PR work runs under `pull_request`, never `pull_request_target`; publication secrets are confined to publication jobs. GitHub's fork-contributor approval policy controls whether an external contribution needs maintainer approval before its jobs start.

The main protection policy is recorded in `.github/main-protection.json`: PRs, an up-to-date branch, both GitHub Actions gates, resolved conversations, no force pushes or deletion, and enforcement for administrators. It does not require a fixed approval count. An administrator can apply and then read back the policy using GitHub's branch-protection API; changing this JSON alone does not change GitHub settings.

## Configure publication

For npm trusted publishing, configure the package for GitHub repository `etoilee-ai/agent-cli-maintenance`, workflow `release.yml` and environment `npm`. For token-based publication, make a granular token with package publishing rights available to that job as `NPM_TOKEN`. Follow the npm account's two-factor authentication requirements.

Make `CARGO_REGISTRY_TOKEN` available to the `crates-io` job with publishing rights for both crates. First publication of a new crate requires permission to create it. The workflow publishes the contract first, followed by the maintenance crate.

For a rehearsal, run the release workflow manually with the default inputs and download the `npm-candidate` artifact. To publish just the Rust crates for an existing npm version, run it on `main` with `publish_crates` enabled.

## Publish only merged source

After the version PR is merged and its checks pass, create `vX.Y.Z` at the reviewed merge commit on main. Do not create a release tag on the unmerged feature branch. The tag workflow verifies both the version and ancestry in main before any publication job can run.

The tag pipeline builds one candidate set, exercises it on all three targets, publishes the exact npm tarball, and publishes the verified Rust archives in dependency order. Publish credentials are restricted to their publication jobs. Public registry verification runs afterwards without those credentials.

Restrict the `npm` and `crates-io` environments to tags matching `v*`. To enable the optional manual Rust publication mode, also allow the `main` branch in `crates-io`.

## Verify what users receive

For each supported OS and architecture pair, `verify-published`:

1. Waits up to three minutes for public registry metadata to propagate. Only missing metadata and transient transport errors are retried.
2. Checks npm's SHA-512 integrity and both crates.io SHA-256 records against the tested candidate archives, then downloads all three published archives and checks their bytes too. A changed checksum or a yanked release fails immediately.
3. Installs the exact npm version into a fresh consumer, with install scripts disabled, then checks the public `executablePath()` export, bundled CLI version, `/client` inspection/verification/cancellation, structured errors, and TypeScript declarations.
4. Resolves both exact Rust versions from crates.io into a fresh Cargo home, then compiles and runs the independent consumer without Git/path dependencies or workspace patches. The consumer exercises `MaintenanceClient`, caller requirements, cancellation, close/wait and shared contract types.
5. Uploads `release-verification-PLATFORM-ARCH.json`, recording versions, public artifact hashes and the consumers that passed.

The release is verified only after all three verification jobs succeed. Use the version's CHANGELOG.md section for its GitHub Release notes. If registry propagation or networking failed, retry only failed verification jobs; do not republish successful jobs. Published npm/crates.io versions are immutable. A real published-code defect needs a new patch version instead of replacing the old version or moving its tag.

## Swift native releases

The pack job takes the exact macOS helpers used for npm. The `swift-tools` artifact
contains two thin tar.gz archives, `SHA256SUMS` and `manifest.json`. The manifest
records the version, Git revision, protocol version and SHA-256 of each archive and
executable. Both Mac CI jobs compare the helper to the npm installation, verify its
version, build and sign a minimal app and exercise the bundled tool. The signed helper test uses a release build of the Swift SDK.
It alternates 40 warm guarded resolutions per public policy (`always` and `reuseForResolve`),
reports p50 and p95 without timing thresholds, then checks for a shadowed and a missing launcher. A manual run
with the default inputs rehearses this without publication.

After registry verification, a tag-only job with repository contents write permission
uploads these files to the matching GitHub release or creates one with generated notes.
It never replaces existing assets. Inspect a partial upload before retrying. Use the
[Swift app example](https://github.com/etoilee-ai/agent-cli-maintenance/tree/main/examples/swift-app)
to pin the manifest digest alongside the package revision.

## Track upstream compatibility

`Upstream native compatibility` runs daily at 02:23 UTC (10:23 Asia/Shanghai), on relevant PR changes, and through `workflow_dispatch`. Each provider runs independently on macOS arm64, macOS x64 and Windows x64.

Scheduled and manual checks each use a run-specific concurrency group, so overlapping requests do not replace active or pending runs. PR checks share a group for their PR ref; superseded PR checks are cancelled so the required gate tracks the latest commit.

The job obtains the current OS's trust anchors from the compiled `upstream_manifest` example, checks the actual bootstrap bytes, and tests a real first install into an isolated HOME. It then installs the explicit old native baseline using those same reviewed bootstrap bytes and exercises the library's guarded native upgrade and verification. A system-installed CLI shadowing the temporary home fails preflight instead of modifying that system installation.

After a fresh install and on both sides of the upgrade, the job checks `login-plan` against the inspected launcher and native release. It verifies the program, official arguments, working directory and PATH adjustments, then calls `auth-status` with the remembered launcher and login key. Each current plan must report `required`. After upgrade the same launcher must reject the previous key with `target_changed`. The driver never runs the login command. This covers planning and signed-out probes without testing interactive authorization or requiring an account.

On upstream-relevant PRs and manual runs, the Apple silicon build also runs
`scripts/upstream_apps.py`. It downloads the two pinned official archives, verifies their
reviewed SHA-256 digests before extraction and checks discovered ownership, version,
signed-out probes and manual plans in a temporary home. Refresh the pins from the
Homebrew chatgpt and codex-app cask records after reviewing new layouts. No GUI is launched.

The baseline versions live in `scripts/upstream_compat.mjs`. Refresh a baseline when it is no longer older than the selected channel or an upstream archive is retired, and record native-OS evidence in the PR. Bootstrap drift requires reviewing the source before changing a SHA-256 pin.

Run real compatibility checks through disposable GitHub Actions runners. The CLI driver refuses personal-machine execution and requires a scratch directory beneath RUNNER_TEMP. Ordinary release-tool unit tests use fake registries/providers, never real credentials or provider installations. Their tests cover corrupted bootstraps, replaced public archives, path escapes, manual/pinned update plans, registry propagation and release-tag ancestry.

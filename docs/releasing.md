# Release and upstream validation

## Prepare a version

Update the npm package, both Rust crate versions, the maintenance crate's contract dependency, Cargo.lock and CHANGELOG.md together. Versions must agree. Prepare these changes in a PR and wait for candidate validation before merging.

`required-checks` is the stable candidate-validation gate. It succeeds only when native builds/tests, Rust/npm packaging and all four macOS/Windows × Node.js 20/24 installed-candidate jobs succeed. A failed, skipped or cancelled prerequisite fails the gate. `upstream-checks` is the second main-branch gate: relevant source/installer changes must pass all real native compatibility jobs; documentation-only PRs skip installations and still report a successful gate. Failed change detection never permits a skip. The installed-host jobs run the same npm consumer source used after publication; `examples/registry_consumer.rs` is the Rust consumer source, compiled with the ordinary all-targets checks and reused after publication.

The main protection policy is recorded in `.github/main-protection.json`: PRs, an up-to-date branch, both GitHub Actions gates, resolved conversations, no force pushes or deletion, and enforcement for administrators. It does not require a fixed approval count. An administrator can apply and then read back the policy using GitHub's branch-protection API; changing this JSON alone does not change GitHub settings.

## Publish only merged source

After the version PR is merged and its checks pass, create `vX.Y.Z` at the reviewed merge commit on main. Do not create a release tag on the unmerged feature branch. The tag workflow verifies both the version and ancestry in main before any publication job can run.

The tag pipeline builds one candidate set, exercises it on both supported systems, publishes the exact npm tarball, and publishes the verified Rust archives in dependency order. Publish credentials are restricted to their publication jobs. Public registry verification runs afterwards without those credentials.

## Verify what users receive

For each supported OS, `verify-published`:

1. Waits up to three minutes for public registry metadata to propagate. Only missing metadata and transient transport errors are retried.
2. Checks npm's SHA-512 integrity and both crates.io SHA-256 records against the tested candidate archives, then downloads all three published archives and checks their bytes too. A changed checksum or a yanked release fails immediately.
3. Installs the exact npm version into a fresh consumer, with install scripts disabled, then checks the public `executablePath()` export, bundled CLI version/help and structured nonzero errors.
4. Resolves both exact Rust versions from crates.io into a fresh Cargo home, then compiles and runs the independent consumer without Git/path dependencies or workspace patches.
5. Uploads `release-verification-PLATFORM-ARCH.json`, recording versions, public artifact hashes and the consumers that passed.

The release is verified only after both OS jobs succeed. Use the version's CHANGELOG.md section for its GitHub Release notes. If registry propagation or networking failed, retry only failed verification jobs; do not republish successful jobs. Published npm/crates.io versions are immutable. A real published-code defect needs a new patch version instead of replacing the old version or moving its tag.

## Track upstream compatibility

`Upstream native compatibility` runs daily at 02:23 UTC (10:23 Asia/Shanghai), on relevant PR changes, and through `workflow_dispatch`. Each provider runs independently on macOS arm64 and Windows x64.

Scheduled and manual checks each use a run-specific concurrency group, so overlapping requests do not replace active or pending runs. PR checks share a group for their PR ref; superseded PR checks are cancelled so the required gate tracks the latest commit.

The job obtains the current OS's trust anchors from the compiled `upstream_manifest` example, checks the actual bootstrap bytes, and tests a real first install into an isolated HOME. It then installs the explicit old native baseline using those same reviewed bootstrap bytes and exercises the library's guarded native upgrade and verification. No login is performed; fresh homes must report the recognized signed-out state. A system-installed CLI shadowing the temporary home fails preflight instead of modifying that system installation.

The baseline versions live in `scripts/upstream_compat.mjs`. Refresh a baseline when it is no longer older than the selected channel or an upstream archive is retired, and record native-OS evidence in the PR. Bootstrap drift requires reviewing the source before changing a SHA-256 pin.

Run real compatibility checks through disposable GitHub Actions runners. The CLI driver refuses personal-machine execution and requires a scratch directory beneath RUNNER_TEMP. Ordinary release-tool unit tests use fake registries/providers, never real credentials or provider installations. Their tests cover corrupted bootstraps, replaced public archives, path escapes, manual/pinned update plans, registry propagation and release-tag ancestry.

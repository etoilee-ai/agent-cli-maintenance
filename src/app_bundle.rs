//! Application paths constrain maintenance. Only a valid signed bundle establishes ownership.
use crate::{ApplicationOwner, DesktopEntry, HostEnv};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Evidence {
    #[cfg(target_os = "macos")]
    pub codex_layout: Option<std::path::PathBuf>,
    pub owner: Option<ApplicationOwner>,
    pub desktop: Option<DesktopEntry>,
}

impl Evidence {
    pub fn rejected(&self) -> bool {
        self.desktop.as_ref().is_some_and(|entry| {
            entry.publisher.is_none()
                && entry
                    .claude_desktop
                    .as_ref()
                    .is_none_or(|slot| slot.publisher.is_none())
        })
    }
}

#[cfg(target_os = "macos")]
mod claude;

#[cfg(target_os = "macos")]
use crate::{
    DesktopDiagnostic, DesktopVerificationStage as Stage, DesktopVerificationTarget as Subject,
};

#[cfg(target_os = "macos")]
pub(crate) fn failure(stage: Stage) -> DesktopDiagnostic {
    DesktopDiagnostic {
        stage,
        target: Subject::Native,
        os_status: None,
    }
}

#[cfg(target_os = "macos")]
pub(crate) use claude::managed;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::{
        ApplicationMaintenance, DesktopEntryKind, DesktopPublisher, HostEnv, Target, providers,
    };
    use core_foundation::url::CFURL;
    use security_framework::os::macos::code_signing::{Flags, SecStaticCode};
    use std::path::PathBuf;

    pub(super) const DIRECT: &str = "Contents/Resources/codex";
    const SCRIPT: &str = "Contents/Resources/codex-cli/bin/codex";
    const PAYLOAD: &str = "Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";
    const ID: &str = "com.openai.codex";

    pub(crate) fn codex(target: Target<'_>) -> bool {
        target.cli.program == providers::CODEX.cli.program
    }

    pub(crate) fn directories(
        host: &HostEnv,
        target: Target<'_>,
        check: &dyn Fn() -> Result<(), crate::Error>,
    ) -> Result<Vec<PathBuf>, crate::Error> {
        if target.cli.program == providers::CLAUDE_CODE.cli.program {
            return claude::directories(host, check);
        }
        let mut dirs = Vec::new();
        if codex(target) {
            let mut nested = Vec::new();
            for root in [
                host.home.join("Applications"),
                PathBuf::from("/Applications"),
            ] {
                for name in ["ChatGPT.app", "Codex.app"] {
                    let mut native = root.join(name).join(PAYLOAD);
                    native.pop();
                    nested.push(native);
                    for layout in [SCRIPT, DIRECT] {
                        let mut directory = root.join(name).join(layout);
                        directory.pop();
                        dirs.push(directory);
                    }
                }
            }
            // Preserve first-working behavior across both existing search roots.
            dirs.extend(nested);
        }
        Ok(dirs)
    }

    // The wrapper and its payload are separate files. Bind both across login and probes.
    pub(crate) fn payload(path: &Path) -> Option<PathBuf> {
        let (root, _, kind) = layout(path)?;
        (kind == DesktopEntryKind::Wrapper).then(|| root.join(PAYLOAD))
    }

    // A renamed app loses verified ownership, but replacement of an existing
    // paired payload must still invalidate login keys and selection snapshots.
    // Only recognized wrappers require a payload for launch resolution.
    pub(crate) fn bound_payload(path: &Path) -> Option<PathBuf> {
        let inner = payload_location(path)?;
        (payload(path).is_some() || inner.is_file()).then_some(inner)
    }

    // Checking a captured selection must also find a payload that has disappeared.
    pub(super) fn payload_location(path: &Path) -> Option<PathBuf> {
        if !path.ends_with(SCRIPT) {
            return None;
        }
        let root = path.ancestors().nth(5)?;
        (root.extension()? == "app").then(|| root.join(PAYLOAD))
    }

    pub(crate) fn inside(path: &Path) -> bool {
        path.ancestors().any(|dir| {
            dir.ends_with("Contents")
                && dir
                    .parent()
                    .and_then(Path::extension)
                    .is_some_and(|e| e == "app")
        })
    }

    fn signed(path: &Path, bundle: bool, requirement: &str) -> Result<(), DesktopDiagnostic> {
        let failure = |stage, os_status| DesktopDiagnostic {
            target: if bundle {
                Subject::ParentApplication
            } else {
                Subject::Native
            },
            stage,
            os_status,
        };
        let url =
            CFURL::from_path(path, bundle).ok_or_else(|| failure(Stage::PathValidation, None))?;
        let code = SecStaticCode::from_path(&url, Flags::NONE)
            .map_err(|e| failure(Stage::CodeCreation, Some(e.code())))?;
        let rule = requirement
            .parse()
            .map_err(|e: security_framework::base::Error| {
                failure(Stage::RequirementCreation, Some(e.code()))
            })?;
        code.check_validity(
            Flags::NO_NETWORK_ACCESS | Flags::CHECK_ALL_ARCHITECTURES,
            &rule,
        )
        .map_err(|e| failure(Stage::SignatureValidation, Some(e.code())))
    }

    // Require an Apple-issued Developer ID Application certificate and the exact
    // executable identifier. A team may ship several unrelated signed binaries.
    pub(super) fn developer_id(
        path: &Path,
        team: &str,
        identifier: &str,
    ) -> Result<(), DesktopDiagnostic> {
        signed(
            path,
            false,
            &format!(
                r#"anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "{team}" and identifier "{identifier}""#
            ),
        )
    }

    fn layout(path: &Path) -> Option<(&Path, &'static str, DesktopEntryKind)> {
        let root = path
            .ancestors()
            .find(|p| p.ends_with("ChatGPT.app") || p.ends_with("Codex.app"))?;
        let name = if root.ends_with("ChatGPT.app") {
            "ChatGPT"
        } else {
            "Codex"
        };
        let kind = match path.strip_prefix(root).ok()?.to_str()? {
            DIRECT | PAYLOAD => DesktopEntryKind::Native,
            SCRIPT => DesktopEntryKind::Wrapper,
            _ => return None,
        };
        Some((root, name, kind))
    }

    fn desktop_root(path: &Path) -> bool {
        path.file_name().is_some_and(|n| {
            n.eq_ignore_ascii_case("ChatGPT.app") || n.eq_ignore_ascii_case("Codex.app")
        })
    }

    // Relative links are checked component by component after expansion. Absolute
    // links must restart inside the same bundle. Compare each directory itself
    // (without following links) so alternate case works only on matching volumes.
    fn contained(root: &Path, destination: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        if !destination.is_absolute() || destination.starts_with(root) {
            return true;
        }
        let mut actual = PathBuf::new();
        let mut expected = PathBuf::new();
        let mut parts = destination.components();
        for component in root.components() {
            let Some(part) = parts.next() else {
                return false;
            };
            if part == std::path::Component::ParentDir {
                return false;
            }
            actual.push(part);
            expected.push(component);
            let (Ok(a), Ok(b)) = (actual.symlink_metadata(), expected.symlink_metadata()) else {
                return false;
            };
            if !a.is_dir() || (a.dev(), a.ino()) != (b.dev(), b.ino()) {
                return false;
            }
        }
        true
    }

    pub(crate) fn entries(
        launch: &crate::LaunchInfo,
        evidence: &Evidence,
    ) -> Option<crate::CodexEntrypoints> {
        let desktop = evidence.desktop.as_ref()?;
        let path = evidence.codex_layout.as_ref()?;
        let (root, _, kind) = layout(path)?;
        let nested = path != &root.join(DIRECT);
        Some(crate::CodexEntrypoints {
            native: root.join(if nested { PAYLOAD } else { DIRECT }),
            wrapper: nested.then(|| root.join(SCRIPT)),
            recommended: kind == DesktopEntryKind::Native
                && desktop.publisher == Some(DesktopPublisher::Openai)
                && launch.problem.is_none(),
        })
    }

    // Inspect every link before following it. Looking at just the first and last
    // spelling misses PATH -> desktop entry -> external file, including directory links.
    pub(crate) fn blocked_link(host: &HostEnv, path: &Path) -> bool {
        let mut pending = path.to_owned();
        // Merely crossing a directory named Codex.app/.. on an ordinary PATH
        // route does not enter the trust boundary. Following an internal link does.
        let mut protected_depth = None;
        for _ in 0..=40 {
            let mut prefix = PathBuf::new();
            let mut parts = pending.components();
            let mut next = None;
            while let Some(part) = parts.next() {
                // Consume parents only after expanding preceding directory links.
                if part == std::path::Component::ParentDir {
                    if protected_depth == Some(prefix.components().count())
                        || (desktop_root(&prefix)
                            && pending
                                .canonicalize()
                                .is_ok_and(|real| layout(&real).is_some()))
                    {
                        return true;
                    }
                    if prefix.file_name().is_some() {
                        prefix.pop();
                        continue;
                    }
                }
                prefix.push(part);
                if !prefix.is_symlink() {
                    continue;
                }
                if claude::managed(host, &prefix) {
                    return true;
                }
                let Ok(link) = prefix.read_link() else {
                    return true;
                };
                // A link's own name never overrides an enclosing application.
                let enclosing = prefix.ancestors().skip(1).find(|p| desktop_root(p));
                if let Some(root) = enclosing.or_else(|| desktop_root(&prefix).then_some(&prefix)) {
                    // An app symlink is valid if its destination is a recognized bundle.
                    // Links below it must remain in that same resolved application.
                    if root != prefix {
                        if !contained(root, &link) {
                            return true;
                        }
                        // Absolute destinations have the same directory prefix
                        // (including its depth), even on case-insensitive volumes.
                        protected_depth = Some(root.components().count());
                    }
                    let (Ok(base), Ok(real)) = (root.canonicalize(), pending.canonicalize()) else {
                        return true;
                    };
                    // Use canonical paths only for comparison. Expand even a root
                    // alias one hop at a time below, since its destination may
                    // itself cross a link inside a different application.
                    match layout(&real) {
                        Some((app, _, _)) if app == base => {}
                        None if root == prefix
                            && protected_depth.is_none()
                            && desktop_root(&base)
                            && !real.starts_with(&base) => {}
                        _ => return true,
                    }
                }
                prefix.pop();
                prefix.push(link);
                prefix.extend(parts);
                next = Some(prefix);
                break;
            }
            let Some(expanded) = next else { return false };
            pending = expanded;
        }
        true
    }

    pub(super) fn rejected(path: &Path) -> Evidence {
        Evidence {
            codex_layout: Some(path.to_owned()),
            owner: None,
            desktop: Some(DesktopEntry {
                diagnostic: Some(failure(Stage::PathValidation)),
                kind: layout(path).map_or(DesktopEntryKind::Native, |(_, _, kind)| kind),
                publisher: None,
                maintenance: None,
                claude_desktop: None,
            }),
        }
    }

    pub(super) fn evidence(real: &Path, verifier: &mut Verifier) -> Evidence {
        let Some((root, name, kind)) = layout(real) else {
            return Evidence::default();
        };
        let mut entry = DesktopEntry {
            diagnostic: None,
            kind,
            publisher: None,
            maintenance: None,
            claude_desktop: None,
        };
        let mut owner = None;
        let native = payload(real).unwrap_or_else(|| real.to_owned());
        if !crate::cli::runnable(&native) || native.canonicalize().ok().as_ref() != Some(&native) {
            entry.diagnostic = Some(failure(Stage::PathValidation));
        } else if let Err(reason) = verifier.publisher(&native, "2DC432GLL2", "codex") {
            entry.diagnostic = Some(reason);
        } else {
            // Both reviewed apps use the same bundle identifier. Verify the signed name
            // and sealed resources separately from the publisher of the native code.
            if let Err(reason) = signed(
                root,
                true,
                &format!(
                    r#"anchor apple generic and certificate leaf[subject.OU] = "2DC432GLL2" and identifier "{ID}" and info[CFBundleIdentifier] = "{ID}" and info[CFBundleName] = "{name}""#
                ),
            ) {
                entry.diagnostic = Some(reason);
            } else {
                owner = Some(ApplicationOwner {
                    name: name.into(),
                    bundle_id: ID.into(),
                    bundle_path: root.into(),
                    maintenance: ApplicationMaintenance::ParentApplication,
                });
                entry.maintenance = Some(ApplicationMaintenance::ParentApplication);
            }
            if kind == DesktopEntryKind::Native || owner.is_some() {
                entry.publisher = Some(DesktopPublisher::Openai);
            }
        }
        Evidence {
            codex_layout: Some(real.to_owned()),
            owner,
            desktop: Some(entry),
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::{blocked_link, bound_payload, codex, directories, entries, inside, payload};

// Request-local only. Never retain this across operations or share between clients.
#[derive(Default)]
pub(crate) struct Verifier {
    #[cfg(target_os = "macos")]
    checked: std::collections::HashSet<PublisherKey>,
}

#[cfg(target_os = "macos")]
#[derive(Hash, Eq, PartialEq)]
pub(crate) struct Snapshot {
    launcher: crate::identity::FileIdentity,
    inner: Option<crate::identity::FileIdentity>,
    plist: Option<PlistIdentity>,
    launcher_state: (bool, i64, i64),
    inner_state: Option<(bool, i64, i64)>,
}

#[cfg(target_os = "macos")]
impl Snapshot {
    pub fn read(path: &Path) -> Option<Self> {
        let launcher = crate::identity::file_identity(path).ok()?;
        let inner = bound_payload(&launcher.0)
            .and_then(|inner| crate::identity::file_identity(&inner).ok());
        let state = |p: &Path| {
            use std::os::unix::fs::MetadataExt;
            let meta = p.metadata().ok()?;
            Some((crate::cli::runnable(p), meta.ctime(), meta.ctime_nsec()))
        };
        let launcher_state = state(path)?;
        let inner_state = inner.as_ref().and_then(|file| state(&file.0));
        Some(Self {
            plist: PlistIdentity::read(&launcher.0),
            launcher,
            inner,
            launcher_state,
            inner_state,
        })
    }

    pub fn confirm(
        expected: Option<&Self>,
        path: &Path,
        resolved: Option<&Path>,
    ) -> Result<(), crate::Error> {
        if Self::read(path).as_ref() != expected
            || resolved.is_some_and(|real| expected.is_none_or(|s| s.launcher.0 != real))
        {
            return Err(crate::Error::TargetChanged);
        }
        Ok(())
    }
}

// Bind the external signed metadata across selection, inventory and signature
// checks. A wrapper uses the plist of the CLI it launches.
#[cfg(target_os = "macos")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct PlistIdentity {
    pub(crate) file: crate::identity::FileIdentity,
    pub(crate) changed: (i64, i64),
}

#[cfg(target_os = "macos")]
impl PlistIdentity {
    pub(crate) fn read(path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let inner = bound_payload(path);
        let native = inner.as_deref().unwrap_or(path);
        if !native.ends_with("claude.app/Contents/MacOS/claude")
            && !native.ends_with("CodexCLI.app/Contents/MacOS/codex")
        {
            return None;
        }
        let plist = native.ancestors().nth(2)?.join("Info.plist");
        let info = plist.symlink_metadata().ok()?;
        let file = crate::identity::file_identity(&plist).ok()?;
        (info.is_file() && file.0 == plist && (file.1, file.2) == (info.dev(), info.ino()))
            .then_some(Self {
                file,
                changed: (info.ctime(), info.ctime_nsec()),
            })
    }
}

#[cfg(target_os = "macos")]
#[derive(PartialEq, Eq, Hash)]
struct PublisherKey {
    file: crate::identity::FileIdentity,
    changed: (i64, i64),
    team: &'static str,
    identifier: &'static str,
}

#[cfg(target_os = "macos")]
impl Verifier {
    fn publisher(
        &mut self,
        path: &Path,
        team: &'static str,
        identifier: &'static str,
    ) -> Result<(), DesktopDiagnostic> {
        self.publisher_with(path, team, identifier, || {
            mac::developer_id(path, team, identifier)
        })
    }

    fn publisher_with(
        &mut self,
        path: &Path,
        team: &'static str,
        identifier: &'static str,
        validate: impl FnOnce() -> Result<(), DesktopDiagnostic>,
    ) -> Result<(), DesktopDiagnostic> {
        use std::os::unix::fs::MetadataExt;
        // Only the direct Mach-O has no CLI bundle seal. A plist snapshot
        // cannot stand in for fresh verification of other sealed resources.
        let direct = path.ends_with(mac::DIRECT);
        let plist = PlistIdentity::read(path);
        if !direct && plist.is_none() {
            return Err(failure(Stage::Metadata));
        }
        let read = || {
            let file = crate::identity::file_identity(path).ok()?;
            let info = path.metadata().ok()?;
            Some(PublisherKey {
                file,
                changed: (info.ctime(), info.ctime_nsec()),
                team,
                identifier,
            })
        };
        let Some(key) = read() else {
            return Err(failure(Stage::Identity));
        };
        if direct && self.checked.contains(&key) {
            return Ok(());
        }
        validate()?;
        if read().as_ref() != Some(&key) || PlistIdentity::read(path) != plist {
            return Err(failure(Stage::Identity));
        }
        if direct {
            self.checked.insert(key);
        }
        Ok(())
    }

    fn evaluate(&mut self, host: &HostEnv, path: &Path, snapshot: &Snapshot) -> Evidence {
        if blocked_link(host, path) {
            return mac::rejected(path);
        }
        // Discovery uses the program name. Trust is always a property of the
        // selected location, including overrides and renamed host adapters.
        let mut result = claude::evidence(host, path, &snapshot.launcher.0, self);
        if result.desktop.is_none() {
            result = mac::evidence(&snapshot.launcher.0, self);
        }
        if result.desktop.is_some()
            && !result.rejected()
            && ((!snapshot.launcher.0.ends_with(mac::DIRECT) && snapshot.plist.is_none())
                || Snapshot::read(path).as_ref() != Some(snapshot)
                || blocked_link(host, path))
        {
            let mut invalid = mac::rejected(path);
            if let Some(desktop) = &mut invalid.desktop {
                desktop.diagnostic = Some(failure(Stage::Identity));
            }
            return invalid;
        }
        result
    }

    // A wrapper verification already covers its exact native payload. Produce
    // both rows from that one snapshot in a read-only inventory. Never reuse
    // the seal across probes, selections, plans or separate discovery calls.
    pub fn inventory_pair(
        &mut self,
        host: &HostEnv,
        target: crate::Target<'_>,
        wrapper: &Path,
        native: &Path,
        snapshot: &Snapshot,
        binary_snapshot: &Snapshot,
    ) -> Option<(Evidence, Evidence)> {
        if !mac::codex(target) || payload(wrapper).as_deref() != Some(native) {
            return None;
        }
        if snapshot.launcher.0 != wrapper
            || snapshot.plist.is_none()
            || snapshot.plist != binary_snapshot.plist
            || snapshot.inner.as_ref()? != &binary_snapshot.launcher
            || binary_snapshot.launcher.0 != native
            || Snapshot::read(wrapper).as_ref() != Some(snapshot)
            || blocked_link(host, native)
        {
            return None;
        }
        let script = self.evaluate(host, wrapper, snapshot);
        let owner = script.owner.clone()?;
        let mut entry = script.desktop.clone()?;
        if entry.kind != crate::DesktopEntryKind::Wrapper
            || script.rejected()
            || blocked_link(host, native)
            || Snapshot::read(wrapper).as_ref() != Some(snapshot)
        {
            return None;
        }
        entry.kind = crate::DesktopEntryKind::Native;
        let binary = Evidence {
            codex_layout: Some(native.to_owned()),
            owner: Some(owner),
            desktop: Some(entry),
        };
        Some((script, binary))
    }

    pub fn inventory_evidence(
        &mut self,
        host: &HostEnv,
        path: &Path,
        snapshot: Option<&Snapshot>,
    ) -> Evidence {
        if let Some(captured) = snapshot {
            return self.evaluate(host, path, captured);
        }
        if blocked_link(host, path) {
            return mac::rejected(path);
        }
        Evidence::default()
    }

    pub fn verify_selected(
        &mut self,
        host: &HostEnv,
        path: &Path,
        identity: &crate::identity::FileIdentity,
        plist: Option<&PlistIdentity>,
        payloads: &[(std::path::PathBuf, Option<crate::identity::FileIdentity>)],
    ) -> Result<Evidence, crate::Error> {
        let inner = mac::payload_location(&identity.0).and_then(|expected| {
            payloads
                .iter()
                .find(|(path, _)| *path == expected)
                .and_then(|(_, file)| file.clone())
        });
        if inner.is_none() && payload(&identity.0).is_some() {
            return Err(crate::Error::TargetChanged);
        }
        let captured = Snapshot::read(path).ok_or(crate::Error::TargetChanged)?;
        if captured.launcher != *identity
            || captured.plist.as_ref() != plist
            || captured.inner != inner
        {
            return Err(crate::Error::TargetChanged);
        }
        Ok(self.evaluate(host, path, &captured))
    }
}

impl Verifier {
    pub fn evidence(&mut self, host: &HostEnv, path: &Path) -> Evidence {
        #[cfg(target_os = "macos")]
        {
            self.inventory_evidence(host, path, Snapshot::read(path).as_ref())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (host, path);
            Evidence::default()
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_direct_programs_can_reuse_publisher_checks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let mut verifier = Verifier::default();
        let direct = root.join("Codex.app/Contents/Resources/codex");
        fs::create_dir_all(direct.parent().unwrap()).unwrap();
        fs::write(&direct, b"direct").unwrap();
        assert!(
            verifier
                .publisher_with(&direct, "team", "codex", || Ok(()))
                .is_ok()
        );
        assert!(
            verifier
                .publisher_with(&direct, "team", "codex", || unreachable!())
                .is_ok()
        );
        for relative in [
            "claude.app/Contents/MacOS/claude",
            "Codex.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
        ] {
            let cli = root.join(relative);
            fs::create_dir_all(cli.parent().unwrap()).unwrap();
            fs::write(&cli, b"program").unwrap();
            let contents = cli.ancestors().nth(2).unwrap();
            let plist = contents.join("Info.plist");
            fs::write(&plist, b"metadata").unwrap();
            let snapshot = Snapshot::read(&cli).unwrap();
            assert!(
                verifier
                    .publisher_with(&cli, "team", "cli", || Ok(()))
                    .is_ok()
            );
            fs::write(contents.join("resource"), b"changed").unwrap();
            assert!(
                verifier
                    .publisher_with(&cli, "team", "cli", || Err(failure(
                        Stage::SignatureValidation
                    )))
                    .is_err()
            );
            assert!(
                verifier
                    .publisher_with(&cli, "team", "cli", || {
                        let copy = contents.join("replacement");
                        fs::copy(&plist, &copy).unwrap();
                        fs::rename(copy, &plist).unwrap();
                        Ok(())
                    })
                    .is_err()
            );
            assert!(Snapshot::confirm(Some(&snapshot), &cli, Some(&cli)).is_err());
            fs::rename(&plist, contents.join("external")).unwrap();
            symlink("external", &plist).unwrap();
            assert!(
                verifier
                    .publisher_with(&cli, "team", "cli", || Ok(()))
                    .is_err()
            );
        }
    }

    #[test]
    fn bind_payload_only_for_a_recognized_openai_wrapper() {
        let path = |app: &str| Path::new(app).join("Contents/Resources/codex-cli/bin/codex");
        assert!(payload(&path("Other.app")).is_none());
        for app in ["ChatGPT.app", "Codex.app"] {
            assert_eq!(
                payload(&path(app)).unwrap(),
                Path::new(app)
                    .join("Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex")
            );
        }
    }

    #[test]
    fn renamed_app_tracks_an_existing_payload_without_claiming_ownership() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let mut host = HostEnv {
            home: temp.path().canonicalize().unwrap(),
            ..Default::default()
        };
        let base = host
            .home
            .join("Codex Beta.app/Contents/Resources/codex-cli");
        let script = base.join("bin/codex");
        let inner = base.join("CodexCLI.app/Contents/MacOS/codex");
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(payload(&script).is_none() && bound_payload(&script).is_none());
        let target = crate::providers::CODEX;
        host.vars
            .insert(target.cli.override_variable.into(), script.clone().into());
        let select = || {
            crate::selection::Selection::verified(&host, target, None, &mut Verifier::default())
                .unwrap()
        };
        let alone = select();
        fs::create_dir_all(inner.parent().unwrap()).unwrap();
        fs::write(&inner, b"first").unwrap();
        assert!(alone.recheck(&host, target).is_err());
        let paired = select();
        let key = paired.login_binding(&host, target).unwrap().0;
        assert!(
            Verifier::default()
                .evidence(&host, &script)
                .desktop
                .is_none()
        );
        fs::write(&inner, b"replaced").unwrap();
        assert!(paired.recheck(&host, target).is_err());
        assert_ne!(select().login_binding(&host, target).unwrap().0, key);
        let launcher = crate::identity::file_identity(&script).unwrap();
        let bound = [(
            inner.clone(),
            Some(crate::identity::file_identity(&inner).unwrap()),
        )];
        let verify =
            || Verifier::default().verify_selected(&host, &script, &launcher, None, &bound);
        assert!(verify().is_ok());
        let plist = inner.ancestors().nth(2).unwrap().join("Info.plist");
        let previous = select();
        let old_key = previous.login_binding(&host, target).unwrap().0;
        fs::write(&plist, b"metadata").unwrap();
        assert!(matches!(verify(), Err(crate::Error::TargetChanged)));
        assert!(previous.recheck(&host, target).is_err());
        let with_metadata = select();
        let new_key = with_metadata.login_binding(&host, target).unwrap().0;
        assert_ne!(new_key, old_key);
        let replacement = plist.with_extension("new");
        fs::copy(&plist, &replacement).unwrap();
        fs::rename(replacement, &plist).unwrap();
        assert!(with_metadata.recheck(&host, target).is_err());
        assert_ne!(new_key, select().login_binding(&host, target).unwrap().0);
        fs::remove_file(plist).unwrap();
        fs::remove_file(&inner).unwrap();
        assert!(matches!(verify(), Err(crate::Error::TargetChanged)));
        assert!(alone.recheck(&host, target).is_ok());
    }

    #[test]
    fn reject_each_escape_even_if_the_chain_returns_to_the_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let resources = home.join("Codex.app/Contents/Resources");
        let cli = resources.join("codex");
        let inner = resources.join("codex-cli/CodexCLI.app/Contents/MacOS/codex");
        fs::create_dir_all(inner.parent().unwrap()).unwrap();
        fs::write(&inner, b"native").unwrap();
        let outside = home.join("outside");
        symlink(&inner, &outside).unwrap();
        symlink("../../../outside", &cli).unwrap();
        assert_eq!(cli.canonicalize().unwrap(), inner);
        assert!(blocked_link(&HostEnv::default(), &cli));
        let script = resources.join("codex-cli/bin/codex");
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        symlink(&outside, &script).unwrap();
        let rejected = Verifier::default().evidence(&HostEnv::default(), &script);
        assert!(rejected.rejected());
        assert_eq!(
            rejected.desktop.unwrap().kind,
            crate::DesktopEntryKind::Wrapper
        );
        fs::remove_file(&outside).unwrap();
        assert!(
            Verifier::default()
                .evidence(&HostEnv::default(), &cli)
                .rejected()
        );
        fs::remove_file(&cli).unwrap();
        symlink(&inner, &cli).unwrap();
        assert!(!blocked_link(&HostEnv::default(), &cli));
    }

    #[test]
    fn directory_link_shortens_parent_traversal_and_absolute_case_uses_volume_identity() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let resources = home.join("Codex.app/Contents/Resources");
        let cli = resources.join("codex");
        let inner = resources.join("codex-cli/CodexCLI.app/Contents/MacOS/codex");
        fs::create_dir_all(inner.parent().unwrap()).unwrap();
        fs::write(&inner, b"native").unwrap();
        symlink("../..", resources.join("root")).unwrap();
        symlink(&inner, home.join("return")).unwrap();
        symlink("root/../return", &cli).unwrap();
        assert_eq!(cli.canonicalize().unwrap(), inner);
        assert!(blocked_link(&HostEnv::default(), &cli));

        fs::remove_file(&cli).unwrap();
        symlink(&inner, &cli).unwrap();
        let alternate = home.join("codex.app/Contents/Resources/codex");
        if !alternate.exists() {
            fs::create_dir_all(alternate.parent().unwrap()).unwrap();
            symlink(&inner, &alternate).unwrap();
            assert!(blocked_link(&HostEnv::default(), &alternate));
        } else {
            assert!(!blocked_link(&HostEnv::default(), &alternate));
        }
    }

    #[test]
    fn standalone_path_can_cross_an_app_directory_without_following_an_internal_link() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        fs::create_dir(home.join("Codex.app")).unwrap();
        fs::create_dir(home.join("bin")).unwrap();
        fs::write(home.join("bin/codex"), b"standalone").unwrap();
        let alias = home.join("codex");
        symlink("Codex.app/../bin/codex", &alias).unwrap();
        assert_eq!(alias.canonicalize().unwrap(), home.join("bin/codex"));
        assert!(!blocked_link(&HostEnv::default(), &alias));
        assert!(!blocked_link(
            &HostEnv::default(),
            &home.join("Codex.app/../bin/codex")
        ));
    }

    #[test]
    fn inventory_rejects_retargeting_and_replacement_at_the_same_path() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let original = home.join("original");
        let alias = home.join("codex");
        let replacement = home.join("next");
        fs::write(&original, b"first").unwrap();
        fs::write(&replacement, b"other").unwrap();
        symlink(&original, &alias).unwrap();
        let initial = Snapshot::read(&alias);
        let confirm = || Snapshot::confirm(initial.as_ref(), &alias, Some(&original));
        confirm().unwrap();
        fs::remove_file(&alias).unwrap();
        symlink(&replacement, &alias).unwrap();
        assert!(matches!(confirm(), Err(crate::Error::TargetChanged)));
        fs::remove_file(&alias).unwrap();
        symlink(&original, &alias).unwrap();
        fs::rename(&replacement, &original).unwrap();
        assert!(matches!(confirm(), Err(crate::Error::TargetChanged)));
    }

    #[test]
    fn inventory_checks_executable_access_for_both_members_of_a_pair() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let script = home.join("ChatGPT.app/Contents/Resources/codex-cli/bin/codex");
        let inner = payload(&script).unwrap();
        for path in [&script, &inner] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"executable").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        for path in [&script, &inner] {
            let initial = Snapshot::read(&script);
            Snapshot::confirm(initial.as_ref(), &script, Some(&script)).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(matches!(
                Snapshot::confirm(initial.as_ref(), &script, Some(&script)),
                Err(crate::Error::TargetChanged)
            ));
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn linked_app_keeps_its_boundary_and_a_retargeted_alias_loses_its_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let bundle = home.join("installed/Codex.app");
        let cli = bundle.join("Contents/Resources/codex");
        fs::create_dir_all(cli.parent().unwrap()).unwrap();
        fs::write(&cli, b"unsigned").unwrap();
        symlink(&bundle, home.join("Codex.app")).unwrap();
        symlink(&cli, home.join("installed/return")).unwrap();
        let bridge = home.join("first/Codex.app/Contents/bridge");
        fs::create_dir_all(bridge.parent().unwrap()).unwrap();
        symlink(&bundle, &bridge).unwrap();
        let alias_root = home.join("aliases/Codex.app");
        fs::create_dir_all(alias_root.parent().unwrap()).unwrap();
        symlink(&bridge, &alias_root).unwrap();
        let crossed = alias_root.join("Contents/Resources/codex");
        assert_eq!(crossed.canonicalize().unwrap(), cli);
        assert!(blocked_link(&HostEnv::default(), &crossed));
        for name in ["Codex.app", "ChatGPT.app"] {
            let inner_alias = bridge.with_file_name(name);
            symlink(&bundle, &inner_alias).unwrap();
            fs::remove_file(&alias_root).unwrap();
            symlink(&inner_alias, &alias_root).unwrap();
            assert_eq!(crossed.canonicalize().unwrap(), cli);
            assert!(blocked_link(&HostEnv::default(), &crossed));
        }
        let escape = home.join("Codex.app/../return");
        assert_eq!(escape.canonicalize().unwrap(), cli);
        assert!(blocked_link(&HostEnv::default(), &escape));
        fs::create_dir(home.join("installed/bin")).unwrap();
        fs::write(home.join("installed/bin/codex"), b"standalone").unwrap();
        let standalone = home.join("standalone");
        symlink("Codex.app/Contents/../../bin/codex", &standalone).unwrap();
        assert!(!blocked_link(&HostEnv::default(), &standalone));
        let alias = home.join("codex");
        symlink("Codex.app/Contents/Resources/codex", &alias).unwrap();
        assert!(!blocked_link(&HostEnv::default(), &alias));
        let id = crate::identity::file_identity(&alias).unwrap();
        let mut verifier = Verifier::default();
        assert!(
            verifier
                .verify_selected(&HostEnv::default(), &alias, &id, None, &[])
                .unwrap()
                .rejected()
        );
        fs::remove_file(&alias).unwrap();
        fs::write(&alias, b"standalone").unwrap();
        assert!(matches!(
            verifier.verify_selected(&HostEnv::default(), &alias, &id, None, &[]),
            Err(crate::Error::TargetChanged)
        ));
    }
}

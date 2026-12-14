//! Application paths constrain maintenance. Only a valid signed bundle establishes ownership.
use crate::{ApplicationOwner, DesktopEntry, HostEnv};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Evidence {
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

    const DIRECT: &str = "Contents/Resources";
    const WRAPPER: &str = "Contents/Resources/codex-cli/bin";
    const PAYLOAD: &str = "Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";
    const ID: &str = "com.openai.codex";

    pub(super) fn codex(target: Target<'_>) -> bool {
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
            for root in [
                host.home.join("Applications"),
                PathBuf::from("/Applications"),
            ] {
                for name in ["ChatGPT.app", "Codex.app"] {
                    for layout in [WRAPPER, DIRECT] {
                        dirs.push(root.join(name).join(layout));
                    }
                }
            }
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
        if let Some(required) = payload(path) {
            return Some(required);
        }
        if !path.ends_with("Contents/Resources/codex-cli/bin/codex") {
            return None;
        }
        let root = path.ancestors().nth(5)?;
        let inner = root.join(PAYLOAD);
        (root.extension()? == "app" && inner.is_file()).then_some(inner)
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

    fn signed(path: &Path, bundle: bool, requirement: &str) -> bool {
        let Some(url) = CFURL::from_path(path, bundle) else {
            return false;
        };
        let Ok(code) = SecStaticCode::from_path(&url, Flags::NONE) else {
            return false;
        };
        let Ok(rule) = requirement.parse() else {
            return false;
        };
        code.check_validity(
            Flags::NO_NETWORK_ACCESS | Flags::CHECK_ALL_ARCHITECTURES,
            &rule,
        )
        .is_ok()
    }

    // Require an Apple-issued Developer ID Application certificate and the exact
    // executable identifier. A team may ship several unrelated signed binaries.
    pub(super) fn developer_id(path: &Path, team: &str, identifier: &str) -> bool {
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
            "Contents/Resources/codex" | PAYLOAD => DesktopEntryKind::Native,
            "Contents/Resources/codex-cli/bin/codex" => DesktopEntryKind::Wrapper,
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
            owner: None,
            desktop: Some(DesktopEntry {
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
            kind,
            publisher: None,
            maintenance: None,
            claude_desktop: None,
        };
        let mut owner = None;
        let native = payload(real).unwrap_or_else(|| real.to_owned());
        if crate::cli::runnable(&native)
            && native.canonicalize().ok().as_ref() == Some(&native)
            && verifier.publisher(&native, "2DC432GLL2", "codex")
        {
            // Both reviewed apps use the same bundle identifier. Verify the signed name
            // and sealed resources separately from the publisher of the native code.
            if signed(
                root,
                true,
                &format!(
                    r#"anchor apple generic and certificate leaf[subject.OU] = "2DC432GLL2" and identifier "{ID}" and info[CFBundleIdentifier] = "{ID}" and info[CFBundleName] = "{name}""#
                ),
            ) {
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
            owner,
            desktop: Some(entry),
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::{blocked_link, bound_payload, directories, inside, payload};

// Request-local only. Never retain this across operations or share between clients.
#[derive(Default)]
pub(crate) struct Verifier {
    #[cfg(target_os = "macos")]
    checked: std::collections::HashSet<PublisherKey>,
}

#[cfg(target_os = "macos")]
#[derive(Hash, Eq, PartialEq)]
struct Snapshot {
    launcher: crate::identity::FileIdentity,
    inner: Option<crate::identity::FileIdentity>,
}

#[cfg(target_os = "macos")]
impl Snapshot {
    fn read(path: &Path) -> Option<Self> {
        let launcher = crate::identity::file_identity(path).ok()?;
        let inner = bound_payload(&launcher.0)
            .and_then(|inner| crate::identity::file_identity(&inner).ok());
        Some(Self { launcher, inner })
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
    fn publisher(&mut self, path: &Path, team: &'static str, identifier: &'static str) -> bool {
        use std::os::unix::fs::MetadataExt;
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
        let Some(key) = read() else { return false };
        if self.checked.contains(&key) {
            return true;
        }
        if !mac::developer_id(path, team, identifier) || read().as_ref() != Some(&key) {
            return false;
        }
        self.checked.insert(key);
        true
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
            && (Snapshot::read(path).as_ref() != Some(snapshot) || blocked_link(host, path))
        {
            return mac::rejected(path);
        }
        result
    }

    pub fn verify_selected(
        &mut self,
        host: &HostEnv,
        path: &Path,
        identity: &crate::identity::FileIdentity,
        payloads: &[(std::path::PathBuf, Option<crate::identity::FileIdentity>)],
    ) -> Result<Evidence, crate::Error> {
        let inner = bound_payload(&identity.0)
            .map(|expected| {
                payloads
                    .iter()
                    .find(|(path, _)| *path == expected)
                    .and_then(|(_, file)| file.clone())
                    .ok_or(crate::Error::TargetChanged)
            })
            .transpose()?;
        let captured = Snapshot {
            launcher: identity.clone(),
            inner,
        };
        if Snapshot::read(path).as_ref() != Some(&captured) {
            return Err(crate::Error::TargetChanged);
        }
        Ok(self.evaluate(host, path, &captured))
    }
}

impl Verifier {
    pub fn evidence(&mut self, host: &HostEnv, path: &Path) -> Evidence {
        #[cfg(target_os = "macos")]
        {
            if let Some(snapshot) = Snapshot::read(path) {
                return self.evaluate(host, path, &snapshot);
            }
            if blocked_link(host, path) {
                return mac::rejected(path);
            }
        }
        let _ = (host, path);
        Evidence::default()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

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
                .verify_selected(&HostEnv::default(), &alias, &id, &[])
                .unwrap()
                .rejected()
        );
        fs::remove_file(&alias).unwrap();
        fs::write(&alias, b"standalone").unwrap();
        assert!(matches!(
            verifier.verify_selected(&HostEnv::default(), &alias, &id, &[]),
            Err(crate::Error::TargetChanged)
        ));
    }
}

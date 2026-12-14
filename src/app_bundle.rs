//! Application paths constrain maintenance. Only a valid signed bundle establishes ownership.
use crate::{ApplicationOwner, DesktopEntry, HostEnv, Target};
use std::path::Path;

#[derive(Default)]
pub(crate) struct Evidence {
    pub owner: Option<ApplicationOwner>,
    pub desktop: Option<DesktopEntry>,
}

impl Evidence {
    pub fn rejected(&self) -> bool {
        self.desktop
            .as_ref()
            .is_some_and(|entry| entry.publisher.is_none())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::{ApplicationMaintenance, DesktopEntryKind, DesktopPublisher, providers};
    use core_foundation::url::CFURL;
    use security_framework::os::macos::code_signing::{Flags, SecStaticCode};
    use std::path::PathBuf;

    const DIRECT: &str = "Contents/Resources";
    const WRAPPER: &str = "Contents/Resources/codex-cli/bin";
    const PAYLOAD: &str = "Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex";
    const ID: &str = "com.openai.codex";

    pub(super) fn codex(target: Target<'_>) -> bool {
        target.cli == providers::CODEX.cli
    }

    pub(crate) fn directories(host: &HostEnv, target: Target<'_>) -> Vec<PathBuf> {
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
        dirs
    }

    // The wrapper and its payload are separate files. Bind both across login and probes.
    pub(crate) fn payload(path: &Path) -> Option<PathBuf> {
        let bin = path.parent()?;
        if !bin.ends_with(WRAPPER) || !path.ends_with("codex") {
            return None;
        }
        let root = bin.ancestors().nth(4)?;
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

    pub(super) fn evidence(path: &Path, real: &Path) -> Evidence {
        let Some((root, name, kind)) = layout(real).or_else(|| layout(path)) else {
            return Evidence::default();
        };
        let mut entry = DesktopEntry {
            kind,
            publisher: None,
            maintenance: None,
        };
        let mut owner = None;
        // A managed spelling must never confer trust on a symlink destination.
        let local = layout(path).is_none_or(|(base, _, _)| {
            base.parent().is_some_and(|p| {
                p.canonicalize()
                    .is_ok_and(|parent| parent.join(path.strip_prefix(p).unwrap()) == real)
            })
        });
        let native = payload(real).unwrap_or_else(|| real.to_owned());
        if local
            && layout(real).is_some()
            && crate::cli::runnable(&native)
            && native.canonicalize().ok().as_ref() == Some(&native)
            && developer_id(&native, "2DC432GLL2", "codex")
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
pub(crate) use mac::{directories, inside, payload};

#[cfg(target_os = "macos")]
pub(crate) fn selected(host: &HostEnv, target: Target<'_>, path: &Path, real: &Path) -> Evidence {
    let _ = host;
    if mac::codex(target) {
        return mac::evidence(path, real);
    }
    Evidence::default()
}

pub(crate) fn evidence(host: &HostEnv, target: Target<'_>, path: Option<&Path>) -> Evidence {
    #[cfg(target_os = "macos")]
    if let Some(path) = path
        && mac::codex(target)
        && let Ok(before) = crate::identity::file_identity(path)
    {
        let inner = payload(&before.0);
        let snapshot = || {
            inner
                .as_ref()
                .and_then(|p| crate::identity::file_identity(p).ok())
        };
        let original = snapshot();
        let mut result = selected(host, target, path, &before.0);
        if result.desktop.is_some()
            && (crate::identity::file_identity(path).ok() != Some(before) || original != snapshot())
        {
            result.owner = None;
            if let Some(entry) = result.desktop.as_mut() {
                entry.publisher = None;
                entry.maintenance = None;
            }
        }
        return result;
    }
    let _ = (host, target, path);
    Evidence::default()
}

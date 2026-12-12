//! Application paths constrain maintenance. Only a valid signed bundle establishes ownership.
use crate::{ApplicationOwner, Target};
use std::path::Path;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::{ApplicationMaintenance, HostEnv, providers};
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

    pub(super) fn identify(path: &Path) -> Option<ApplicationOwner> {
        if !path.ends_with("codex") {
            return None;
        }
        let root = path.ancestors().find(|p| {
            p.extension().is_some_and(|s| s == "app")
                && [DIRECT, WRAPPER]
                    .iter()
                    .any(|dir| path.parent() == Some(&p.join(dir)))
        })?;
        let name = match root.file_name()?.to_str()? {
            "ChatGPT.app" => "ChatGPT",
            "Codex.app" => "Codex",
            _ => return None,
        };
        if let Some(inner) = payload(path)
            && (!crate::cli::runnable(&inner) || inner.canonicalize().ok()? != inner)
        {
            return None;
        }
        // Both reviewed distributions use the same identifier. Check the signed name too.
        // Keep resource validation enabled: the entry can be an unsigned shell wrapper.
        let requirement = format!(
            r#"anchor apple generic and certificate leaf[subject.OU] = "2DC432GLL2" and identifier "{ID}" and info[CFBundleIdentifier] = "{ID}" and info[CFBundleName] = "{name}""#
        ).parse().ok()?;
        let code = SecStaticCode::from_path(&CFURL::from_path(root, true)?, Flags::NONE).ok()?;
        code.check_validity(
            Flags::NO_NETWORK_ACCESS | Flags::CHECK_ALL_ARCHITECTURES,
            &requirement,
        )
        .ok()?;
        Some(ApplicationOwner {
            name: name.into(),
            bundle_id: ID.into(),
            bundle_path: root.into(),
            maintenance: ApplicationMaintenance::ParentApplication,
        })
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::{directories, inside, payload};

pub(crate) fn owner(target: Target<'_>, executable: Option<&Path>) -> Option<ApplicationOwner> {
    #[cfg(target_os = "macos")]
    if mac::codex(target) {
        let path = executable?;
        let identity = crate::identity::file_identity(path).ok()?;
        let owner = mac::identify(&identity.0)?;
        return (crate::identity::file_identity(path).ok()? == identity).then_some(owner);
    }
    let _ = (target, executable);
    None
}

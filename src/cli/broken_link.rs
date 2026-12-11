//! Evidence for repair only. Executing a manager still requires normal executable discovery.
use crate::{HostEnv, Target};
use std::path::{Component, Path, PathBuf};

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in dunce::simplified(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            _ => result.push(part.as_os_str()),
        }
    }
    result
}

// Keep the path on both sides of every link. Package directories and individual launchers can
// each be aliases. Reading only the final path loses the package name when its root is mounted
// elsewhere. Preserve the unprocessed suffix when expanding a parent link or Windows junction.
fn next_link(path: &Path) -> Option<PathBuf> {
    let mut prefix = PathBuf::new();
    let mut parts = path.components();
    while let Some(part) = parts.next() {
        prefix.push(part.as_os_str());
        if let Component::Normal(_) = part
            && let Ok(link) = prefix.read_link()
        {
            return Some(prefix.parent()?.join(link).join(parts.as_path()));
        }
    }
    None
}

fn known_location(path: &Path, host: &HostEnv, target: Target<'_>) -> bool {
    let Some(recipe) = target.recipe else {
        return false;
    };
    if let Some(native) = recipe.native
        && path.starts_with(normalize(&host.home.join(native.versions)))
    {
        return true;
    }
    let filename = super::executable_name(target.cli.program);
    let executable = path
        .file_name()
        .is_some_and(|name| name == filename.as_str());
    let package_parent = path.ancestors().any(|dir| {
        dir.ends_with(Path::new("node_modules").join(recipe.npm_package))
            || dir.ends_with(Path::new("Cellar").join(target.cli.program))
            || recipe
                .brew_casks
                .iter()
                .any(|cask| dir.ends_with(Path::new("Caskroom").join(cask)))
    });
    if package_parent {
        return true;
    }
    if let Some(standalone) = recipe.standalone
        && executable
    {
        // The release tree has a stable layout even if CODEX_HOME no longer names its old location.
        let dir = path.parent().unwrap_or(path);
        let release = if dir.file_name().is_some_and(|n| n == "bin") {
            dir.parent()
        } else {
            Some(dir)
        };
        let root = Path::new(standalone.package_directory);
        if release.is_some_and(|r| {
            r.ends_with(root.join("current"))
                || r.parent()
                    .is_some_and(|p| p.ends_with(root.join("releases")))
        }) {
            return true;
        }
    }
    if cfg!(windows)
        && let Some(id) = recipe.winget_id
    {
        let user = host
            .var_os("LOCALAPPDATA")
            .map_or_else(|| host.home.join("AppData/Local"), PathBuf::from);
        let roots = [
            Some(user.join("Microsoft/WinGet/Packages")),
            host.var_os("PROGRAMFILES")
                .map(|dir| Path::new(dir).join("WinGet/Packages")),
        ];
        let package = format!("{id}_Microsoft.Winget.Source_8wekyb3d8bbwe");
        return roots
            .into_iter()
            .flatten()
            .filter(|root| root.is_absolute())
            .any(|root| {
                let expected = normalize(&root.join(&package));
                path.ancestors()
                    .any(|dir| dir.as_os_str().eq_ignore_ascii_case(expected.as_os_str()))
            });
    }
    false
}

pub(super) fn owned(path: &Path, host: &HostEnv, target: Target<'_>) -> bool {
    if !matches!(path.metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
        return false;
    }
    let mut current = path.to_owned();
    for _ in 0..40 {
        let Some(next) = next_link(&current) else {
            return false;
        };
        if known_location(&normalize(&current), host, target)
            || known_location(&normalize(&next), host, target)
        {
            return true;
        }
        current = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn recognizes_relocated_packages_and_previous_standalone_homes() {
        use std::{fs, os::unix::fs::symlink};
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let host = HostEnv {
            home: home.into(),
            vars: Default::default(),
        };
        let target = crate::providers::CODEX;
        let bin = home.join("bin");
        let modules = home.join("store");
        fs::create_dir(&bin).unwrap();
        fs::create_dir(&modules).unwrap();
        symlink(&modules, home.join("node_modules")).unwrap();
        let link = bin.join("codex");
        symlink("../node_modules/@openai/codex/bin/codex.js", &link).unwrap();
        assert!(owned(&link, &host, target));
        fs::remove_file(&link).unwrap();
        let old_bin = home.join("earlier/packages/standalone/releases/old/bin");
        fs::create_dir_all(&old_bin).unwrap();
        let junction = home.join("tool-bin");
        symlink(&old_bin, &junction).unwrap();
        assert!(owned(&junction.join("codex"), &host, target));
        assert!(!owned(&junction.join("other"), &host, target));
    }
    #[cfg(windows)]
    #[test]
    fn winget_repair_uses_the_registered_package_and_root() {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            vars: Default::default(),
        };
        let target = crate::providers::CLAUDE_CODE;
        let package = Path::new(
            "Microsoft/WinGet/Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe/claude.exe",
        );
        assert!(known_location(
            &normalize(&host.home.join("AppData/Local").join(package)),
            &host,
            target
        ));
        assert!(!known_location(
            &normalize(&host.home.join("other").join(package)),
            &host,
            target
        ));
    }
}

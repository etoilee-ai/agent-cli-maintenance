//! Discover an agent's CLI from the supplied environment and provider metadata.

use std::path::{Path, PathBuf};

use crate::HostEnv;

/// An agent's own command-line program, as its adapter describes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentCli {
    /// The program's name without an extension.
    pub program: &'static str,
    /// A variable holding the program's absolute path, used instead of searching for it.
    pub override_variable: &'static str,
    /// On Windows the program may also be an npm `.cmd` shim, which only callers that can start
    /// one should be given.
    pub cmd_shim: bool,
    /// A Windows npm package whose declared bin entry is a native executable, rather than a
    /// command-shell shim. Passing that executable avoids requiring cmd.exe.
    pub native_npm_package: Option<&'static str>,
}

/// Locates a known installation without executing the user's shell profile.
pub fn local_cli(host: &HostEnv, cli: &AgentCli) -> Option<PathBuf> {
    find(host, &search_dirs(host), cli)
}

/// Preserve normal selection, then try the adapter's installer-owned entry if PATH is stale.
pub fn find_installed(
    host: &HostEnv,
    paths: &[PathBuf],
    cli: &AgentCli,
    recipe: Option<crate::recipe::CliUpdate>,
) -> Option<PathBuf> {
    find(host, paths, cli).or_else(|| {
        if host.var_os(cli.override_variable).is_some() {
            return None;
        }
        let path = recipe?.standalone?.launcher_path(host)?;
        runnable(&path).then_some(path)
    })
}

/// The file name of a program called `name` on this platform.
pub fn executable_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.into()
    }
}

/// The CLI's override variable, when set, replaces the search with an absolute path to it.
pub fn find(host: &HostEnv, paths: &[PathBuf], cli: &AgentCli) -> Option<PathBuf> {
    if let Some(path) = host.var_os(cli.override_variable) {
        let path = Path::new(path);
        return (path.is_absolute() && path.is_file()).then(|| path.to_path_buf());
    }
    let filenames = launcher_names(cli);
    paths
        .iter()
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            filenames
                .iter()
                .map(|name| dir.join(name))
                .find(|path| runnable(path))
                .or_else(|| {
                    if cfg!(windows) {
                        native_npm(dir, cli)
                    } else {
                        None
                    }
                })
        })
}

fn launcher_names(cli: &AgentCli) -> Vec<String> {
    let mut filenames = vec![executable_name(cli.program)];
    if cfg!(windows) && cli.cmd_shim {
        filenames.push(format!("{}.cmd", cli.program));
    }
    filenames
}

pub(crate) fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        path.is_file() && nix::unistd::access(path, nix::unistd::AccessFlags::X_OK).is_ok()
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn native_npm(directory: &Path, cli: &AgentCli) -> Option<PathBuf> {
    native_npm_entry(directory, cli).filter(|binary| binary.is_file())
}

// Validate the declared package entry independently from its current presence on disk.
fn native_npm_entry(directory: &Path, cli: &AgentCli) -> Option<PathBuf> {
    let name = cli.native_npm_package?;
    let package = directory.join("node_modules").join(name);
    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(package.join("package.json")).ok()?).ok()?;
    if metadata["name"] != name {
        return None;
    }
    let entry = metadata["bin"]
        .as_str()
        .or_else(|| metadata["bin"][cli.program].as_str())?;
    let entry = Path::new(entry);
    if entry.is_absolute()
        || entry.extension()? != "exe"
        || entry
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return None;
    }
    Some(package.join(entry))
}

// A shim alone can survive an npm uninstall or an interrupted update. Only use it as
// repair evidence when it refers to this provider's package relative to the launcher.
fn orphaned_npm_shim(directory: &Path, cli: &AgentCli) -> Option<PathBuf> {
    let package = cli.native_npm_package?;
    let path = directory.join(format!("{}.cmd", cli.program));
    npm_shim_reference(&path, package).map(|_| path)
}

pub(crate) fn npm_shim_reference(path: &Path, package: &str) -> Option<PathBuf> {
    use std::io::Read;
    if !path.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(16 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    let normalized = text.replace('\\', "/");
    let folded = normalized.to_ascii_lowercase();
    let root = format!("node_modules/{}/", package.to_ascii_lowercase());
    for prefix in ["%dp0%/", "%~dp0/", "%~dp0", "%dp0%"] {
        if let Some(start) = folded.find(&format!("{prefix}{root}")) {
            let reference = &normalized[start + prefix.len()..];
            let relative = if normalized[..start].ends_with('"') {
                Path::new(reference.split_once('"')?.0)
            } else {
                Path::new(reference.split_ascii_whitespace().next()?)
            };
            if relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
            {
                return Some(path.parent()?.join(relative));
            }
        }
    }
    None
}

mod broken_link;

pub(crate) fn broken_launcher(host: &HostEnv, target: crate::Target<'_>) -> Option<PathBuf> {
    let cli = &target.cli;
    for dir in search_dirs(host)
        .into_iter()
        .filter(|dir| dir.is_absolute())
    {
        for name in launcher_names(cli) {
            let path = dir.join(name);
            if path.is_file() || broken_link::owned(&path, host, target) {
                return Some(path);
            }
        }
        if cfg!(windows)
            && let Some(entry) =
                native_npm_entry(&dir, cli).or_else(|| orphaned_npm_shim(&dir, cli))
        {
            return Some(entry);
        }
    }
    None
}

/// The directories searched for an agent's CLI: `PATH`, then where the usual installers put it.
pub fn search_dirs(host: &HostEnv) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = std::env::split_paths(host.var_os("PATH").unwrap_or_default()).collect();
    dirs.extend([
        host.home.join(".local/bin"),
        host.home.join(".claude/local"),
        host.home.join(".volta/bin"),
        host.home.join(".bun/bin"),
        host.home.join("AppData/Roaming/npm"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
    ]);
    if let Ok(versions) = std::fs::read_dir(host.home.join(".nvm/versions/node")) {
        let mut versions: Vec<_> = versions.flatten().map(|v| v.path().join("bin")).collect();
        versions.sort();
        versions.reverse();
        dirs.extend(versions);
    }
    dirs
}

/// Prepend absolute host-supplied directories for discovery and child processes.
/// Reuse the resulting host for planning, execution and subsequent verification.
pub fn with_search_dirs(mut host: HostEnv, dirs: &[PathBuf]) -> Result<HostEnv, crate::Error> {
    if dirs.is_empty() {
        return Ok(host);
    }
    if dirs.iter().any(|dir| !dir.is_absolute()) {
        return Err(crate::Error::Message(
            "search directories must be absolute".into(),
        ));
    }
    let original = host
        .var_os("PATH")
        .into_iter()
        .flat_map(std::env::split_paths);
    let path = std::env::join_paths(dirs.iter().cloned().chain(original))?;
    host.vars.insert("PATH".into(), path);
    Ok(host)
}

#[cfg(test)]
mod native_npm_tests {
    use super::*;

    #[test]
    fn an_orphaned_shim_identifies_its_own_package_without_becoming_runnable() {
        let temp = tempfile::tempdir().unwrap();
        let cli = crate::providers::CLAUDE_CODE.cli;
        let path = temp.path().join("claude.cmd");
        for (text, expected) in [
            (
                r#""%dp0%\node_modules\@anthropic-ai\claude-code\bin\claude.exe" %*"#,
                true,
            ),
            (
                r#""%~dp0node_modules\@anthropic-ai\claude-code\cli.js" %*"#,
                true,
            ),
            (
                r#""%dp0%\node_modules\@other\claude-code\bin\claude.exe" %*"#,
                false,
            ),
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(orphaned_npm_shim(temp.path(), &cli).is_some(), expected);
            assert!(native_npm(temp.path(), &cli).is_none());
        }
    }

    #[test]
    fn windows_native_npm_entries_require_matching_metadata_and_an_executable() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("node_modules/example");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        let cli = AgentCli {
            program: "tool",
            override_variable: "",
            cmd_shim: false,
            native_npm_package: Some("example"),
        };
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"example","bin":{"tool":"bin/tool.exe"}}"#,
        )
        .unwrap();
        std::fs::write(package.join("bin/tool.exe"), "test executable").unwrap();
        assert_eq!(
            native_npm(temp.path(), &cli),
            Some(package.join("bin/tool.exe"))
        );
        std::fs::remove_file(package.join("bin/tool.exe")).unwrap();
        assert!(native_npm(temp.path(), &cli).is_none());
        assert_eq!(
            native_npm_entry(temp.path(), &cli),
            Some(package.join("bin/tool.exe"))
        );
        #[cfg(windows)]
        {
            let host = HostEnv {
                home: temp.path().into(),
                vars: [("PATH".into(), temp.path().as_os_str().to_owned())].into(),
            };
            assert_eq!(
                broken_launcher(
                    &host,
                    crate::Target {
                        cli,
                        ..crate::providers::CLAUDE_CODE
                    }
                ),
                Some(package.join("bin/tool.exe"))
            );
        }
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"other","bin":{"tool":"bin/tool.exe"}}"#,
        )
        .unwrap();
        assert!(native_npm(temp.path(), &cli).is_none());
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"example","bin":{"tool":"../outside.exe"}}"#,
        )
        .unwrap();
        assert!(native_npm(temp.path(), &cli).is_none());
    }
}

#[cfg(all(test, unix))]
mod path_tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};
    #[test]
    fn implicit_search_skips_an_unusable_file_and_an_override_still_owns_selection() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let cli = crate::providers::CODEX.cli;
        let paths = [first.path().to_owned(), second.path().to_owned()];
        let hidden = paths[0].join(cli.program);
        let valid = paths[1].join(cli.program);
        for (path, mode) in [(&hidden, 0o644), (&valid, 0o755)] {
            fs::write(path, b"").unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }
        let mut host = HostEnv {
            home: first.path().into(),
            vars: Default::default(),
        };
        assert_eq!(find(&host, &paths, &cli), Some(valid));
        host.vars.insert(
            cli.override_variable.into(),
            hidden.to_str().unwrap().into(),
        );
        assert_eq!(find(&host, &paths, &cli), Some(hidden));
    }
}

//! Shared child search order and read-only launch evidence.
use crate::{
    Error, HostEnv, LaunchInfo, LaunchProblem, Target, cli,
    identity::{FileIdentity, file_identity},
};
use std::path::{Path, PathBuf};

pub(crate) fn child_dirs(host: &HostEnv, program: &Path, launcher: Option<&Path>) -> Vec<PathBuf> {
    launcher
        .and_then(Path::parent)
        .into_iter()
        .chain(program.parent())
        .map(Path::to_owned)
        .chain(cli::search_dirs(host))
        .filter(|dir| dir.is_absolute())
        .collect()
}

fn needs_node(launcher: &Path, entry: Option<&Path>) -> bool {
    #[cfg(windows)]
    {
        launcher
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
            && entry.and_then(Path::extension).is_some_and(|e| {
                ["js", "mjs", "cjs"]
                    .iter()
                    .any(|ext| e.eq_ignore_ascii_case(ext))
            })
    }
    #[cfg(unix)]
    {
        use std::{io::Read, os::unix::fs::OpenOptionsExt};
        let _ = entry;
        // Read only a bounded shebang, even if the entry changes during discovery.
        let Ok(file) = std::fs::File::options()
            .read(true)
            .custom_flags(nix::libc::O_NONBLOCK)
            .open(launcher)
        else {
            return false;
        };
        let mut prefix = Vec::new();
        if file.take(256).read_to_end(&mut prefix).is_err() {
            return false;
        }
        let line = prefix.split(|b| *b == b'\n').next().unwrap_or_default();
        matches!(line, b"#!/usr/bin/env node" | b"#!/usr/bin/env node\r")
    }
}

fn find_node(dirs: &[PathBuf]) -> Option<PathBuf> {
    let name = cli::executable_name("node");
    dirs.iter()
        .map(|dir| dir.join(&name))
        .find(|path| cli::runnable(path))
}

pub(crate) fn node_identity(
    host: &HostEnv,
    launcher: &Path,
    entry: Option<&Path>,
) -> Result<Option<(PathBuf, FileIdentity)>, Error> {
    if !needs_node(launcher, entry) {
        return Ok(None);
    }
    find_node(&child_dirs(host, launcher, None))
        .map(|path| Ok((path.clone(), file_identity(&path)?)))
        .transpose()
}

/// npm can come from another prefix. Its own Node can differ from the provider's.
/// On Windows npm.cmd explicitly prefers a neighboring node.exe over PATH.
pub(crate) fn npm_node_identity(
    host: &HostEnv,
    manager: &Path,
    launcher: &Path,
) -> Result<Option<(PathBuf, FileIdentity)>, Error> {
    let mut dirs = child_dirs(host, manager, Some(launcher));
    if cfg!(windows)
        && let Some(parent) = manager.parent()
    {
        dirs.insert(0, parent.to_owned());
    }
    find_node(&dirs)
        .map(|path| Ok((path.clone(), file_identity(&path)?)))
        .transpose()
}

/// A reference can explain a launch even when it is insufficient evidence to
/// authorize an npm update. Keep the package ownership test in cli_update_plan.
pub(crate) fn entry(launcher: &Path, target: Target<'_>) -> Option<PathBuf> {
    let recipe = target.recipe?;
    if let Some(entry) = crate::cli_update_plan::npm_entry(launcher, target.cli.program, recipe) {
        return Some(entry);
    }
    if cfg!(windows)
        && launcher
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd"))
    {
        return cli::npm_shim_reference(launcher, recipe.npm_package);
    }
    None
}

pub(crate) fn resolve(
    host: &HostEnv,
    target: Target<'_>,
    remembered: Option<&Path>,
) -> Result<LaunchInfo, Error> {
    let install = crate::plan(host, target);
    crate::selection::require_launcher(remembered, install.executable.as_deref())?;
    let mut facts = LaunchInfo {
        executable: install.executable.clone(),
        resolved: None,
        method: install.method,
        node: None,
        path_prepend: vec![],
        problem: None,
    };
    let Some(launcher) = install.executable else {
        facts.problem = Some(
            if let Some(pin) = host.var_os(target.cli.override_variable) {
                facts.executable = Some(pin.into());
                LaunchProblem::InvalidOverride
            } else if let Some(broken) = cli::broken_launcher(host, target) {
                let problem = if broken.is_file() {
                    LaunchProblem::NotExecutable
                } else {
                    LaunchProblem::BrokenLauncher
                };
                facts.executable = Some(broken);
                problem
            } else {
                LaunchProblem::MissingCli
            },
        );
        return Ok(facts);
    };
    facts.resolved = launcher.canonicalize().ok();
    if facts.resolved.is_none() || !cli::runnable(&launcher) {
        facts.problem = Some(LaunchProblem::NotExecutable);
        return Ok(facts);
    }
    let entry = entry(&launcher, target);
    if entry.as_ref().is_some_and(|path| !path.is_file()) {
        facts.problem = Some(LaunchProblem::BrokenLauncher);
        return Ok(facts);
    }
    facts
        .path_prepend
        .extend(launcher.parent().map(Path::to_owned));
    if needs_node(&launcher, entry.as_deref()) {
        facts.node = find_node(&child_dirs(host, &launcher, None));
        if let Some(dir) = facts.node.as_deref().and_then(Path::parent) {
            if Some(dir) != launcher.parent() {
                facts.path_prepend.push(dir.to_owned());
            }
        } else {
            facts.problem = Some(LaunchProblem::MissingRuntime);
        }
    }
    Ok(facts)
}

#[test]
fn missing_node_is_reported_without_searching_the_maintenance_process_path() {
    let root = tempfile::tempdir().unwrap();
    let dirs = [root.path().to_owned()];
    assert_eq!(find_node(&dirs), None);
}

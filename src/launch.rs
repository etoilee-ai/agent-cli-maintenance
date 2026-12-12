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

enum Interpreter {
    Search,
    #[cfg(unix)]
    Absolute(PathBuf),
}

#[cfg(windows)]
fn interpreter(launcher: &Path, entry: Option<&Path>) -> Option<Interpreter> {
    (launcher
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
        && entry.and_then(Path::extension).is_some_and(|e| {
            ["js", "mjs", "cjs"]
                .iter()
                .any(|ext| e.eq_ignore_ascii_case(ext))
        }))
    .then_some(Interpreter::Search)
}

#[cfg(unix)]
fn interpreter(launcher: &Path, _entry: Option<&Path>) -> Option<Interpreter> {
    use std::{
        io::Read,
        os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    };
    let file = std::fs::File::options()
        .read(true)
        .custom_flags(nix::libc::O_NONBLOCK)
        .open(launcher)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut prefix = Vec::new();
    file.take(256).read_to_end(&mut prefix).ok()?;
    let line = prefix.strip_prefix(b"#!")?.split(|b| *b == b'\n').next()?;
    let mut words = line
        .split(u8::is_ascii_whitespace)
        .filter(|w| !w.is_empty());
    let program = Path::new(std::ffi::OsStr::from_bytes(words.next()?));
    if program == Path::new("/usr/bin/env") || program == Path::new("/bin/env") {
        let name = match words.next()? {
            b"-S" => words.next()?,
            other => other,
        };
        return (name == b"node").then_some(Interpreter::Search);
    }
    (program.is_absolute() && program.file_name()? == "node")
        .then(|| Interpreter::Absolute(program.to_owned()))
}

/// For env-based scripts prefer the launcher neighbor, then a Node beside its real entry.
/// Restrict the extra PATH directory to provider commands, never an unrelated installer.
pub(crate) fn provider_dirs(host: &HostEnv, launcher: &Path) -> Vec<PathBuf> {
    provider_prefix(launcher)
        .into_iter()
        .chain(
            cli::search_dirs(host)
                .into_iter()
                .filter(|path| path.is_absolute()),
        )
        .collect()
}

pub(crate) fn provider_prefix(launcher: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = launcher
        .parent()
        .filter(|dir| dir.is_absolute())
        .map(Path::to_owned)
        .into_iter()
        .collect();
    if cfg!(unix)
        && matches!(interpreter(launcher, None), Some(Interpreter::Search))
        && let Ok(real) = launcher.canonicalize()
        && let Some(dir) = real.parent()
        && Some(dir) != launcher.parent()
        && cli::runnable(&dir.join("node"))
        && !dirs.is_empty()
    {
        dirs.push(dir.to_owned());
    }
    dirs
}

fn runtime(host: &HostEnv, launcher: &Path, interpreter: Interpreter) -> Option<PathBuf> {
    match interpreter {
        Interpreter::Search => find_node(&provider_dirs(host, launcher)),
        #[cfg(unix)]
        Interpreter::Absolute(path) => cli::runnable(&path).then_some(path),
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
    interpreter(launcher, entry)
        .and_then(|kind| runtime(host, launcher, kind))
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
    #[cfg(target_os = "macos")]
    if target.cli == crate::providers::CODEX.cli
        && let Some(inner) = facts
            .resolved
            .as_deref()
            .and_then(crate::app_bundle::payload)
        && !cli::runnable(&inner)
    {
        facts.problem = Some(LaunchProblem::BrokenLauncher);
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
    if let Some(kind) = interpreter(&launcher, entry.as_deref()) {
        facts.node = runtime(host, &launcher, kind);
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

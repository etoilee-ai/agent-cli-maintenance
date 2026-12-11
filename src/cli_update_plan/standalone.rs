use std::path::{Path, PathBuf};

use crate::Target;
use crate::recipe::StandaloneCliUpdate;
use crate::{CliUpdateMethod, HostEnv};

pub(super) fn discover(
    host: &HostEnv,
    selected: &Path,
    target: Target<'_>,
) -> Option<(PathBuf, Vec<String>, CliUpdateMethod)> {
    let recipe = target.recipe?.standalone?;
    let home = crate::config_path(
        host,
        target.config_variable,
        target.default_config_directory,
    );
    if !home.is_absolute() {
        return None;
    }
    let root = home.join(recipe.package_directory);
    let releases = root.join("releases").canonicalize().ok()?;
    let current = root.join("current");
    let release = current.canonicalize().ok()?;
    if !release.is_dir() || release.parent()? != releases {
        return None;
    }
    let launcher = recipe.launcher_path(host)?;
    moving_launcher(selected, &launcher, &releases)?;
    let executable = selected.canonicalize().ok()?;
    let name = launcher.file_name()?;
    let entries = [current.join("bin").join(name), current.join(name)];
    if !executable.starts_with(&release)
        || !entries
            .iter()
            .any(|entry| entry.canonicalize().ok().as_ref() == Some(&executable))
    {
        return None;
    }
    Some((
        launcher,
        recipe.args.iter().map(|arg| (*arg).into()).collect(),
        CliUpdateMethod::Native,
    ))
}

fn moving_launcher(selected: &Path, launcher: &Path, releases: &Path) -> Option<()> {
    if selected.file_name()? != launcher.file_name()? {
        return None;
    }
    // Preserve the declared bin directory's identity: on Windows it is itself a junction.
    // Fully resolving it would make a pinned release indistinguishable from that moving entry.
    let declared = directory_entry(launcher.parent()?)?;
    if declared.starts_with(releases) {
        return None;
    }
    let resolved = launcher.parent()?.canonicalize().ok()?;
    // A stable directory alias outside releases cannot pin the mutable release selection.
    if !resolved.starts_with(releases) && selected.parent()?.canonicalize().ok()? == resolved {
        return Some(());
    }
    let mut directory = selected.parent()?.to_path_buf();
    for _ in 0..16 {
        if directory_entry(&directory)? == declared {
            return Some(());
        }
        // Aliases may lead to the owned launcher, but an alias to a release must remain pinned.
        let target = std::fs::read_link(&directory).ok()?;
        directory = if target.is_absolute() {
            target
        } else {
            directory.parent()?.join(target)
        };
    }
    None
}

fn directory_entry(directory: &Path) -> Option<PathBuf> {
    Some(
        directory
            .parent()?
            .canonicalize()
            .ok()?
            .join(directory.file_name()?),
    )
}

pub(super) fn manual_command(
    host: &HostEnv,
    target: Target<'_>,
    recipe: StandaloneCliUpdate,
    command: String,
) -> Option<String> {
    let variables = [
        Some(target.config_variable),
        Some(recipe.install_dir_variable),
        recipe.launcher_root_variable,
    ];
    let assignments = variables
        .into_iter()
        .flatten()
        .filter_map(|key| host.var_os(key).map(|value| (key, value)))
        .map(|(key, value)| Some((key, value.to_str()?)))
        .collect::<Option<Vec<_>>>()?;
    let removed = recipe
        .remove_env
        .iter()
        .filter(|key| host.vars.contains_key(std::ffi::OsStr::new(key)));
    if cfg!(windows) {
        let mut prefix = removed
            .map(|key| format!("Remove-Item Env:{key} -ErrorAction SilentlyContinue; "))
            .collect::<String>();
        for (key, value) in assignments {
            prefix.push_str(&format!("$env:{key}={}; ", super::quote(value)));
        }
        Some(format!("{prefix}{command}"))
    } else {
        let mut words = removed.map(|key| format!("-u {key}")).collect::<Vec<_>>();
        words.extend(
            assignments
                .into_iter()
                .map(|(key, value)| format!("{key}={}", super::quote(value))),
        );
        if words.is_empty() {
            Some(command)
        } else {
            Some(format!("env {} {command}", words.join(" ")))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    #[test]
    fn manual_commands_never_omit_native_overrides_or_removals() {
        let target = crate::providers::CODEX;
        let recipe = target.recipe.unwrap().standalone.unwrap();
        let mut host = HostEnv::default();
        let native = OsString::from_vec(vec![255]);
        for key in [
            Some(target.config_variable),
            Some(recipe.install_dir_variable),
            recipe.launcher_root_variable,
        ]
        .into_iter()
        .flatten()
        {
            host.vars.insert(key.into(), native.clone());
            assert!(manual_command(&host, target, recipe, "codex update".into()).is_none());
            host.vars.clear();
        }
        for key in recipe.remove_env {
            host.vars.insert((*key).into(), native.clone());
            let command = manual_command(&host, target, recipe, "codex update".into()).unwrap();
            assert!(command.contains(&format!("-u {key}")), "{command}");
            host.vars.clear();
        }
    }
}

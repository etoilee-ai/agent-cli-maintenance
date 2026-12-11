use std::path::{Path, PathBuf};

use crate::{CliUpdateMethod, HostEnv};
use crate::{cli, recipe::CliUpdate};

pub(super) fn native(
    host: &HostEnv,
    selected: &Path,
    recipe: CliUpdate,
) -> Option<(PathBuf, Vec<String>, CliUpdateMethod)> {
    let native = recipe.native?;
    let launcher = host.home.join(native.launcher);
    // A custom symlink to a pinned version is not the installer's moving launcher.
    if selected.file_name()? != launcher.file_name()?
        || selected.parent()?.canonicalize().ok()? != launcher.parent()?.canonicalize().ok()?
    {
        return None;
    }
    let versions = host.home.join(native.versions).canonicalize().ok()?;
    let executable = selected.canonicalize().ok()?;
    if cfg!(unix) && executable.parent()? != versions {
        return None;
    }
    if !versions.is_dir() || !executable.is_file() {
        return None;
    }
    Some((
        launcher,
        native.args.iter().map(|arg| (*arg).into()).collect(),
        CliUpdateMethod::Native,
    ))
}

pub(super) fn winget(
    host: &HostEnv,
    path: &Path,
    recipe: CliUpdate,
) -> Option<(PathBuf, Vec<String>, CliUpdateMethod)> {
    let id = recipe.winget_id?;
    let directory = format!("{id}_Microsoft.Winget.Source_8wekyb3d8bbwe");
    let package = path.ancestors().find(|root| {
        root.file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&directory))
    })?;
    let packages = package.parent()?.canonicalize().ok()?;
    let local = host
        .var_os("LOCALAPPDATA")
        .map_or_else(|| host.home.join("AppData/Local"), PathBuf::from);
    let user_packages = local.join("Microsoft/WinGet/Packages").canonicalize().ok();
    let machine_packages = host
        .var_os("PROGRAMFILES")
        .map(PathBuf::from)
        .and_then(|root| root.join("WinGet/Packages").canonicalize().ok());
    let scope = if user_packages.as_ref() == Some(&packages) {
        "user"
    } else if machine_packages.as_ref() == Some(&packages) {
        "machine"
    } else {
        return None;
    };
    let manager = cli::local_cli(
        host,
        &cli::AgentCli {
            program: "winget",
            override_variable: "",
            cmd_shim: false,
            native_npm_package: None,
        },
    )
    .unwrap_or_else(|| local.join("Microsoft/WindowsApps/winget.exe"));
    let args = [
        "upgrade",
        "--id",
        id,
        "--exact",
        "--source",
        "winget",
        "--scope",
        scope,
        "--silent",
        "--accept-source-agreements",
        "--accept-package-agreements",
        "--disable-interactivity",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    Some((manager, args, CliUpdateMethod::Winget))
}

/// A Vite+ shim can resolve into a conventional npm prefix. Neither path alone proves npm ownership.
pub(super) fn vite_plus(host: &HostEnv, selected: &Path, resolved: &Path) -> bool {
    let roots = [
        Some(host.home.join(".vite-plus")),
        Some(host.home.join(".local/share/vite-plus")),
        host.var_os("VP_HOME").map(PathBuf::from),
        host.var_os("XDG_DATA_HOME")
            .map(|dir| Path::new(dir).join("vite-plus")),
        host.var_os("LOCALAPPDATA")
            .map(|dir| Path::new(dir).join("vite-plus")),
    ];
    roots
        .into_iter()
        .flatten()
        .filter(|root| root.is_absolute())
        .any(|root| {
            selected.starts_with(&root)
                || root
                    .canonicalize()
                    .is_ok_and(|real| resolved.starts_with(real))
        })
}

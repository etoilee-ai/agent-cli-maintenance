#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliUpdate {
    pub npm_package: &'static str,
    /// Optional npm package names and binary paths used by a JavaScript launcher.
    pub npm_platform_binaries: &'static [(&'static str, &'static str)],
    pub brew_casks: &'static [&'static str],
    pub native: Option<NativeCliUpdate>,
    pub standalone: Option<StandaloneCliUpdate>,
    pub winget_id: Option<&'static str>,
    pub version: CliVersionFormat,
    pub first_install: Option<CliFirstInstall>,
    pub authentication: CliAuth,
}

/// Reviewed installer bytes and fixed authentication commands owned by the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliFirstInstall {
    pub publisher: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub kind: InstallerKind,
    /// Characters the reviewed installer cannot handle literally in the user profile path.
    pub unsupported_home_chars: &'static [char],
    /// Fixed arguments for the reviewed bootstrap script.
    pub args: &'static [&'static str],
    pub env: &'static [(&'static str, &'static str)],
    pub remove_env: &'static [&'static str],
}

/// Official non-interactive status and user-initiated sign-in commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliAuth {
    pub status_args: &'static [&'static str],
    pub login_args: &'static [&'static str],
    pub status_format: AuthStatusFormat,
    pub manual: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthStatusFormat {
    SignedOutLine(&'static str),
    JsonBoolean(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerKind {
    Shell,
    Bash,
    PowerShell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeCliUpdate {
    /// Paths relative to the user's home, owned by the official native installer.
    pub launcher: &'static str,
    pub versions: &'static str,
    pub args: &'static [&'static str],
}

/// A self-updating release tree with an installer-owned moving launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandaloneCliUpdate {
    pub package_directory: &'static str,
    /// Relative to the user's home, or to the declared launcher root variable.
    pub launcher: &'static str,
    pub launcher_root_variable: Option<&'static str>,
    pub install_dir_variable: &'static str,
    pub args: &'static [&'static str],
    /// Package-manager launcher hints must not override the discovered installation.
    pub remove_env: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CliVersionFormat {
    pub prefix: &'static str,
    pub suffix: &'static str,
}

impl StandaloneCliUpdate {
    pub fn launcher_path(self, host: &crate::HostEnv) -> Option<std::path::PathBuf> {
        use std::path::{Path, PathBuf};
        let launcher = Path::new(self.launcher);
        if let Some(directory) = host.var_os(self.install_dir_variable) {
            let directory = Path::new(directory);
            return directory
                .is_absolute()
                .then(|| directory.join(launcher.file_name().expect("launcher name")));
        }
        let base = match self.launcher_root_variable {
            Some(variable) => PathBuf::from(host.var_os(variable)?),
            None => host.home.clone(),
        };
        base.is_absolute().then(|| base.join(launcher))
    }
}

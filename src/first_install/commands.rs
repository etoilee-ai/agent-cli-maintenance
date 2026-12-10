use std::path::{Path, PathBuf};

use crate::recipe::{CliFirstInstall, InstallerKind};
use crate::{CliUpdatePlan, HostEnv};

use crate::{Error, Installation, Target};

pub(crate) fn local(program: &Path, args: &[&str]) -> Installation {
    Installation {
        plan: CliUpdatePlan {
            automatic: true,
            reason: None,
            commands: vec![],
        },
        program: Some(program.into()),
        args: args.iter().map(|arg| (*arg).into()).collect(),
        executable: None,
        remove_env: vec![],
    }
}

pub(super) fn installer_host(
    host: &HostEnv,
    target: Target<'_>,
    recipe: CliFirstInstall,
    location: &Path,
) -> Result<HostEnv, Error> {
    let mut host = host.clone();
    let config = host.var(target.config_variable).map_or_else(
        || host.home.join(target.default_config_directory),
        PathBuf::from,
    );
    if !config.is_absolute() {
        return Err(Error::Message("configuration path must be absolute".into()));
    }
    for key in ["HOME", "USERPROFILE"] {
        host.vars
            .insert(key.into(), host.home.to_string_lossy().into_owned());
    }
    host.vars.insert(
        target.config_variable.into(),
        config.to_string_lossy().into_owned(),
    );
    if let Some(standalone) = target.recipe.and_then(|recipe| recipe.standalone) {
        let parent = location
            .parent()
            .ok_or_else(|| Error::Message("invalid launcher location".into()))?;
        host.vars.insert(
            standalone.install_dir_variable.into(),
            parent.to_string_lossy().into_owned(),
        );
    }
    for (key, value) in recipe.env {
        host.vars.insert((*key).into(), (*value).into());
    }
    Ok(host)
}

pub(super) fn download(
    host: &HostEnv,
    recipe: CliFirstInstall,
    file: &Path,
) -> Result<Installation, Error> {
    // No user-provided URL, redirect, profile or curl configuration may change the trust anchor.
    if !recipe.url.starts_with("https://") {
        return Err(Error::Integrity);
    }
    let mut command = match recipe.kind {
        InstallerKind::Shell | InstallerKind::Bash => local(
            Path::new("/usr/bin/curl"),
            &[
                "--disable",
                "--fail",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--tlsv1.2",
                "--max-time",
                "120",
                "--max-filesize",
                "262144",
                "--output",
                &file.to_string_lossy(),
                "--url",
                recipe.url,
            ],
        ),
        InstallerKind::PowerShell => {
            let script = format!(
                "Invoke-WebRequest -UseBasicParsing -MaximumRedirection 0 -Uri '{}' -OutFile '{}'",
                recipe.url.replace('\'', "''"),
                file.to_string_lossy().replace('\'', "''"),
            );
            powershell_command(host, &script)?
        }
    };
    command.remove_env = recipe.remove_env.iter().map(|key| (*key).into()).collect();
    Ok(command)
}

pub(super) fn installer(
    host: &HostEnv,
    recipe: CliFirstInstall,
    file: &Path,
) -> Result<Installation, Error> {
    let mut command = match recipe.kind {
        InstallerKind::Shell | InstallerKind::Bash => {
            let shell = if recipe.kind == InstallerKind::Bash {
                "/bin/bash"
            } else {
                "/bin/sh"
            };
            let mut command = local(Path::new(shell), &[&file.to_string_lossy()]);
            command
                .args
                .extend(recipe.args.iter().map(|arg| (*arg).to_owned()));
            command
        }
        InstallerKind::PowerShell => {
            let invocation = std::iter::once(file.to_string_lossy().into_owned())
                .chain(recipe.args.iter().map(|arg| (*arg).to_owned()))
                .map(|word| format!("'{}'", word.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(" ");
            powershell_command(host, &format!("& {invocation}"))?
        }
    };
    command.remove_env = recipe.remove_env.iter().map(|key| (*key).into()).collect();
    Ok(command)
}

fn powershell(host: &HostEnv) -> Result<PathBuf, Error> {
    let root = host
        .var("SYSTEMROOT")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| {
            Error::Message("SystemRoot does not identify the Windows installation".into())
        })?;
    Ok(root.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
}

fn powershell_command(host: &HostEnv, body: &str) -> Result<Installation, Error> {
    // Windows PowerShell 5.1 may start with legacy TLS defaults. Both the bootstrap download
    // and the reviewed installer's release download need TLS 1.2 in their own session.
    let script = format!(
        "$ErrorActionPreference='Stop'; [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12; {body}"
    );
    Ok(local(
        &powershell(host)?,
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_windows_https_sessions_enable_tls12_without_disabling_certificate_checks() {
        let host = HostEnv {
            home: std::env::temp_dir(),
            vars: [(
                "SYSTEMROOT".into(),
                std::env::temp_dir().to_string_lossy().into_owned(),
            )]
            .into(),
        };
        let recipe = CliFirstInstall {
            publisher: "Fixture",
            url: "https://example.invalid/install.ps1",
            sha256: "unused",
            kind: InstallerKind::PowerShell,
            unsupported_home_chars: &[],
            args: &[],
            env: &[],
            remove_env: &[],
        };
        for command in [
            download(&host, recipe, Path::new("install.ps1")).unwrap(),
            installer(&host, recipe, Path::new("install.ps1")).unwrap(),
        ] {
            let script = command.args.last().unwrap();
            assert!(script.contains("-bor [Net.SecurityProtocolType]::Tls12"));
            assert!(!script.contains("CertificateValidationCallback"));
            assert!(!script.contains("SkipCertificateCheck"));
        }
    }
}

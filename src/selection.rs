//! Snapshot the launcher and all provider payloads across a probe.
use crate::{
    Error, HostEnv, Target,
    identity::{FileIdentity, file_identity},
};
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub(crate) struct Selection {
    pub(crate) launcher: PathBuf,
    identity: FileIdentity,
    #[cfg(target_os = "macos")]
    plist: Option<crate::app_bundle::PlistIdentity>,
    entry: Option<FileIdentity>,
    node: Option<(PathBuf, FileIdentity)>,
    payloads: Vec<(PathBuf, Option<FileIdentity>)>,
    native: bool,
}

impl Selection {
    pub(crate) fn discover(host: &HostEnv, target: Target<'_>) -> Result<Self, Error> {
        Self::discover_for(host, target, None)
    }

    pub(crate) fn discover_for(
        host: &HostEnv,
        target: Target<'_>,
        remembered: Option<&Path>,
    ) -> Result<Self, Error> {
        Self::verified(host, target, remembered, &mut Default::default())
    }

    pub(crate) fn verified(
        host: &HostEnv,
        target: Target<'_>,
        remembered: Option<&Path>,
        verifier: &mut crate::app_bundle::Verifier,
    ) -> Result<Self, Error> {
        let selected = Self::snapshot(host, target, remembered)?;
        #[cfg(target_os = "macos")]
        {
            let evidence = verifier.verify_selected(
                host,
                &selected.launcher,
                &selected.identity,
                selected.plist.as_ref(),
                &selected.payloads,
            )?;
            if evidence.desktop.is_some() {
                selected.recheck(host, target)?;
            }
            if evidence.rejected() {
                let diagnostic = evidence
                    .desktop
                    .and_then(|entry| entry.diagnostic)
                    .unwrap_or_else(|| {
                        crate::app_bundle::failure(crate::DesktopVerificationStage::PathValidation)
                    });
                return Err(Error::DesktopVerification(diagnostic).at_stage(crate::Stage::Verify));
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = verifier;
        Ok(selected)
    }

    fn snapshot(
        host: &HostEnv,
        target: Target<'_>,
        remembered: Option<&Path>,
    ) -> Result<Self, Error> {
        let recipe = target
            .recipe
            .ok_or_else(|| Error::Message("adapter has no maintenance recipe".into()))?;
        let launcher = crate::cli::find_installed(
            host,
            &crate::cli::search_dirs(host),
            &target.cli,
            target.recipe,
        );
        require_launcher(remembered, launcher.as_deref())?;
        let launcher = launcher.ok_or_else(|| Error::Message("CLI executable not found".into()))?;
        let identity = file_identity(&launcher)?;
        let entry = crate::launch::entry(&launcher, target)
            .as_deref()
            .map(|script| {
                file_identity(script).map_err(|source| Error::BrokenLauncher {
                    launcher: launcher.clone(),
                    entry: script.to_owned(),
                    source,
                })
            })
            .transpose()?;
        let path = entry.as_ref().map_or(&identity.0, |file| &file.0);
        let payloads = if path.ancestors().any(|p| p.ends_with(recipe.npm_package)) {
            crate::identity::npm_payloads(host, path, recipe)
                .ok_or_else(|| Error::Message("cannot verify CLI package".into()))?
        } else {
            vec![]
        };
        #[cfg(target_os = "macos")]
        let payloads = if let Some(inner) = crate::app_bundle::bound_payload(&identity.0) {
            let id = file_identity(&inner).map_err(|source| Error::BrokenLauncher {
                launcher: launcher.clone(),
                entry: inner.clone(),
                source,
            })?;
            vec![(inner, Some(id))]
        } else {
            payloads
        };
        let node =
            crate::launch::node_identity(host, &launcher, entry.as_ref().map(|id| id.0.as_path()))?;
        let native = crate::cli_update_plan::native_launcher(host, &launcher, target);
        Ok(Self {
            launcher,
            #[cfg(target_os = "macos")]
            plist: crate::app_bundle::PlistIdentity::read(&identity.0),
            identity,
            entry,
            payloads,
            node,
            native,
        })
    }

    /// Bind only execution identity. Login may write credentials under the configuration
    /// directory, and a pinned or manually updated installation can still authenticate.
    pub(crate) fn login_binding(
        &self,
        host: &HostEnv,
        target: Target<'_>,
    ) -> Result<(String, crate::LoginCommand), Error> {
        use crate::identity::{NativePath, identity_key};
        use sha2::{Digest, Sha256};
        let recipe = target
            .recipe
            .ok_or_else(|| Error::Message("official login is unavailable".into()))?;
        let config = crate::config_path(
            host,
            target.config_variable,
            target.default_config_directory,
        );
        let payloads: Vec<_> = self
            .payloads
            .iter()
            .map(|(path, file)| (NativePath(path), file.as_ref().map(identity_key)))
            .collect();
        let command = crate::LoginCommand {
            program: self.program().to_owned(),
            args: recipe
                .authentication
                .login_args
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            cwd: host.home.clone(),
            path_prepend: crate::launch::provider_prefix(self.program()),
            path_append: crate::cli::fallback_dirs(host),
        };
        let dirs: Vec<_> = command
            .path_prepend
            .iter()
            .cloned()
            .chain(
                std::env::split_paths(host.var_os("PATH").unwrap_or_default())
                    .filter(|dir| dir.is_absolute()),
            )
            .chain(command.path_append.iter().cloned())
            .collect();
        let paths: Vec<_> = dirs.iter().map(|dir| NativePath(dir)).collect();
        let runtime = crate::launch::node_identity(
            host,
            self.program(),
            self.entry.as_ref().map(|entry| entry.0.as_path()),
        )?;
        let binding = (
            "login-v1",
            target.cli.program,
            recipe.authentication.login_args,
            recipe.authentication.status_args,
            NativePath(&self.launcher),
            identity_key(&self.identity),
            self.entry.as_ref().map(identity_key),
            NativePath(self.program()),
            self.node
                .as_ref()
                .map(|(p, id)| (NativePath(p), identity_key(id))),
            runtime
                .as_ref()
                .map(|(p, id)| (NativePath(p), identity_key(id))),
            payloads,
            NativePath(&host.home),
            NativePath(&config),
            paths,
        );
        let bytes = serde_json::to_vec(&binding).map_err(|_| Error::TargetChanged)?;
        #[cfg(target_os = "macos")]
        let bytes = match &self.plist {
            Some(plist) => serde_json::to_vec(&(binding, identity_key(&plist.file), plist.changed))
                .map_err(|_| Error::TargetChanged)?,
            None => bytes,
        };
        Ok((format!("login-v1-{:x}", Sha256::digest(bytes)), command))
    }

    /// Domain separate probe keys from login and update keys. Reuse the execution
    /// snapshot, including the npm entry, platform payloads, interpreter and plist.
    /// Computing this digest performs no authentication or child execution.
    pub(crate) fn probe_binding(
        &self,
        host: &HostEnv,
        target: Target<'_>,
    ) -> Result<String, Error> {
        use sha2::{Digest, Sha256};
        let (identity, _) = self.login_binding(host, target)?;
        let digest = Sha256::new()
            .chain_update(b"probe-v1")
            .chain_update(identity)
            .finalize();
        Ok(format!("probe-v1-{digest:x}"))
    }

    pub(crate) fn resolved(&self) -> &Path {
        &self.identity.0
    }

    pub(crate) fn program(&self) -> &Path {
        if self.native {
            &self.identity.0
        } else {
            &self.launcher
        }
    }

    // Between two provider invocations a bundle resource can change even
    // when the selected executable and Info.plist still match.
    #[cfg(target_os = "macos")]
    pub(crate) fn revalidate_bundle(
        &self,
        host: &HostEnv,
        target: Target<'_>,
    ) -> Result<(), Error> {
        if self.plist.is_some() && Self::discover_for(host, target, Some(&self.launcher))? != *self
        {
            return Err(Error::TargetChanged);
        }
        Ok(())
    }

    pub(crate) fn recheck(&self, host: &HostEnv, target: Target<'_>) -> Result<(), Error> {
        if Self::snapshot(host, target, None).map_err(|_| Error::TargetChanged)? != *self {
            return Err(Error::TargetChanged);
        }
        Ok(())
    }
}

/// Compare the actual discovery result, never resolve or execute the saved path.
/// Different launchers can point to the same file and have different owners.
pub(crate) fn require_launcher(
    remembered: Option<&Path>,
    selected: Option<&Path>,
) -> Result<(), Error> {
    let Some(path) = remembered else {
        return Ok(());
    };
    if !path.is_absolute() {
        return Err(
            Error::Message("remembered launcher must be absolute".into())
                .at_stage(crate::Stage::Request),
        );
    }
    if selected == Some(path) {
        return Ok(());
    }
    let reason = if matches!(path.try_exists(), Ok(false)) {
        crate::LauncherChangeReason::Missing
    } else {
        crate::LauncherChangeReason::Mismatch
    };
    Err(Error::LauncherChanged(crate::LauncherChange {
        remembered: path.to_owned(),
        selected: selected.map(Path::to_owned),
        reason,
    }))
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn login_binding_tracks_plist_change_time_alone() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let mut host = HostEnv {
        home: temp.path().canonicalize().unwrap(),
        ..Default::default()
    };
    let contents = host.home.join("claude.app/Contents");
    let cli = contents.join("MacOS/claude");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    fs::write(&cli, b"fixture").unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(contents.join("Info.plist"), b"fixture").unwrap();
    let target = crate::providers::CLAUDE_CODE;
    host.vars
        .insert(target.cli.override_variable.into(), cli.into());
    let mut selected = Selection::snapshot(&host, target, None).unwrap();
    let before = selected.login_binding(&host, target).unwrap().0;
    // Vary exactly one captured field without depending on clock granularity.
    selected.plist.as_mut().unwrap().changed.0 += 1;
    assert_ne!(before, selected.login_binding(&host, target).unwrap().0);
}

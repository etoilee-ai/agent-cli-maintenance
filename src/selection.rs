//! Snapshot the launcher and all provider payloads across a probe.
use crate::{
    Error, HostEnv, Target,
    planned_update::{FileIdentity, file_identity},
};
use std::path::{Path, PathBuf};

#[derive(PartialEq)]
pub(crate) struct Selection {
    pub(crate) launcher: PathBuf,
    identity: FileIdentity,
    entry: Option<FileIdentity>,
    payloads: Vec<(PathBuf, Option<FileIdentity>)>,
    native: bool,
}

impl Selection {
    pub(crate) fn discover(host: &HostEnv, target: Target<'_>) -> Result<Self, Error> {
        let recipe = target
            .recipe
            .ok_or_else(|| Error::Message("adapter has no maintenance recipe".into()))?;
        let launcher = selected(host, target)?;
        let identity = file_identity(&launcher)?;
        let entry = crate::cli_update_plan::npm_entry(&launcher, target.cli.program, recipe)
            .as_deref()
            .map(file_identity)
            .transpose()?;
        let path = entry.as_ref().map_or(&identity.0, |file| &file.0);
        let payloads = if path.ancestors().any(|p| p.ends_with(recipe.npm_package)) {
            crate::planned_update::npm_payloads(host, path, recipe)
                .ok_or_else(|| Error::Message("cannot verify CLI package".into()))?
        } else {
            vec![]
        };
        let native = crate::cli_update_plan::native_launcher(host, &launcher, target);
        Ok(Self {
            launcher,
            identity,
            entry,
            payloads,
            native,
        })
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

    pub(crate) fn recheck(&self, host: &HostEnv, target: Target<'_>) -> Result<(), Error> {
        if Self::discover(host, target).map_err(|_| Error::TargetChanged)? != *self {
            return Err(Error::TargetChanged);
        }
        Ok(())
    }
}

fn selected(host: &HostEnv, target: Target<'_>) -> Result<PathBuf, Error> {
    crate::cli::find_installed(
        host,
        &crate::cli::search_dirs(host),
        &target.cli,
        target.recipe,
    )
    .ok_or_else(|| Error::Message("CLI executable not found".into()))
}

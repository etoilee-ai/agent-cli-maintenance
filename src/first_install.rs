//! Explicit installation delegates release selection and archive validation to reviewed upstream
//! installer bytes, then verifies the same executable resolution used by the host.
use std::{path::Path, sync::Arc, time::Duration};

use crate::recipe::{CliFirstInstall, InstallerKind};
use crate::{CliAuthentication, CliInstallAction, CliInstallPhase, HostEnv, shutdown::Shutdown};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{Error, Installation, Maintenance, Requirements, Target, Verification};

pub(crate) mod commands;

const TIMEOUT: Duration = Duration::from_secs(300);
const MAX_SCRIPT: usize = 256 * 1024;

#[derive(Debug, serde::Serialize)]
pub struct Install {
    pub after: Verification,
    pub authentication: CliAuthentication,
}

/// Install on explicit request. With `interruptible: true`, Tokio signal dispositions
/// remain changed after return, including errors; see the crate-level Signal ownership guide.
pub fn install(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    interruptible: bool,
    progress: impl FnMut(CliInstallPhase),
) -> Result<Install, Error> {
    crate::interrupt::scope(interruptible, || {
        let mut maintenance = Maintenance::acquire(host)?;
        let shutdown = Arc::new(Shutdown::default());
        let (_stop, stopping) = watch::channel(false);
        maintenance.install_inner(
            target,
            requirements,
            &shutdown,
            stopping,
            interruptible,
            progress,
        )
    })
}

impl Maintenance<'_> {
    /// Callers must prevent conflicting CLI work until this returns, including verification.
    pub fn install(
        &mut self,
        target: Target<'_>,
        requirements: &Requirements,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        progress: impl FnMut(CliInstallPhase),
    ) -> Result<Install, Error> {
        self.install_inner(target, requirements, shutdown, stopping, false, progress)
    }

    fn install_inner(
        &mut self,
        target: Target<'_>,
        requirements: &Requirements,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        interruptible: bool,
        mut progress: impl FnMut(CliInstallPhase),
    ) -> Result<Install, Error> {
        let interrupted = std::cell::Cell::new(None);
        let control = crate::operation::Control {
            shutdown: shutdown.clone(),
            stopping: stopping.clone(),
        };
        let verify = || {
            let work = shutdown.admit()?;
            let result = crate::verification::verify_controlled(
                self.host,
                target,
                requirements,
                interruptible,
                Some(&control),
            );
            if let Err(Error::Shutdown(error)) = &result {
                interrupted.set(Some(*error));
            }
            if !matches!(
                result,
                Err(Error::Shutdown(crate::shutdown::ShutdownError::Unconfirmed))
            ) {
                work.confirm();
            }
            result
        };
        let plan = crate::install_plan::discover(self.host, target, verify);
        if let Some(error) = interrupted.get() {
            return Err(error.into());
        }
        if shutdown.is_closing() {
            return Err(crate::shutdown::ShutdownError::Stopping.into());
        }
        if !matches!(
            plan.action,
            CliInstallAction::Install | CliInstallAction::Ready
        ) {
            return Err(Error::InstallPlan(Box::new(plan)));
        }
        let recipe = target.recipe.and_then(|recipe| recipe.first_install);
        if plan.action == CliInstallAction::Install {
            let recipe = recipe.expect("installable plan has a recipe");
            let location =
                std::path::PathBuf::from(plan.location.expect("installable plan has a location"));
            let host = commands::installer_host(self.host, target, recipe, &location)?;
            let runtime = crate::runtime::blocking()?;
            runtime.block_on(async {
                if interruptible {
                    let mut interrupt = crate::interrupt::Interrupt::new(true)?;
                    let (cancel, receiver) = watch::channel(false);
                    let work = run(&host, recipe, shutdown, receiver, &mut progress);
                    tokio::pin!(work);
                    tokio::select! {
                        result = &mut work => result,
                        _ = interrupt.cancelled() => {
                            cancel.send_replace(true);
                            work.await
                        }
                    }
                } else {
                    run(&host, recipe, shutdown, stopping.clone(), &mut progress).await
                }
            })?;
        }
        progress(CliInstallPhase::Verifying);
        if *stopping.borrow() {
            return Err(crate::shutdown::ShutdownError::Stopping.into());
        }
        let selection = crate::selection::Selection::discover(self.host, target)
            .map_err(|error| Error::Verification(error.to_string()))?;
        let after = verify().map_err(|error| match error {
            Error::Shutdown(_) => error,
            other => Error::Verification(other.to_string()),
        })?;
        if !after.satisfies_requirements() {
            return Err(Error::Verification(
                "the CLI does not meet the required version".into(),
            ));
        }
        selection.confirm_version_target(self.host, target, &after.installation.executable)?;
        let authentication =
            match selection.status_blocking(self.host, target, shutdown, stopping, interruptible) {
                Err(Error::TimedOut) => CliAuthentication::Unknown,
                result => result?,
            };
        Ok(Install {
            after,
            authentication,
        })
    }
}

async fn run(
    host: &HostEnv,
    recipe: CliFirstInstall,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    progress: &mut impl FnMut(CliInstallPhase),
) -> Result<(), Error> {
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    let directory = tempfile::tempdir()?;
    let script = directory.path().join(match recipe.kind {
        InstallerKind::Shell | InstallerKind::Bash => "install.sh",
        InstallerKind::PowerShell => "install.ps1",
    });
    progress(CliInstallPhase::Downloading);
    command(
        host,
        commands::download(host, recipe, &script)?,
        shutdown,
        stopping.clone(),
        deadline.saturating_duration_since(tokio::time::Instant::now()),
    )
    .await?;
    install_verified(
        host, recipe, &script, shutdown, stopping, deadline, progress,
    )
    .await?;
    Ok(())
}

async fn install_verified(
    host: &HostEnv,
    recipe: CliFirstInstall,
    script: &Path,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    deadline: tokio::time::Instant,
    progress: &mut impl FnMut(CliInstallPhase),
) -> Result<(), Error> {
    verify_script(script, recipe.sha256)?;
    progress(CliInstallPhase::Installing);
    command(
        host,
        commands::installer(host, recipe, script)?,
        shutdown,
        stopping,
        deadline.saturating_duration_since(tokio::time::Instant::now()),
    )
    .await?;
    Ok(())
}

fn verify_script(script: &Path, expected: &str) -> Result<(), Error> {
    if std::fs::metadata(script)?.len() > MAX_SCRIPT as u64 {
        return Err(Error::Integrity);
    }
    let bytes = std::fs::read(script)?;
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != expected {
        return Err(Error::Integrity);
    }
    Ok(())
}

async fn command(
    host: &HostEnv,
    command: Installation,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    timeout: Duration,
) -> Result<crate::Outcome, Error> {
    let result =
        crate::cli_update_process::execute(&command, host, shutdown, stopping, timeout).await?;
    if result.timed_out {
        return Err(Error::TimedOut);
    }
    if !result.success {
        return Err(Error::Installer(result.detail));
    }
    Ok(result)
}

#[cfg(all(test, unix))]
mod tests;

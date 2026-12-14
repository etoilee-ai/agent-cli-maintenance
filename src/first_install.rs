//! Explicit installation delegates release selection and archive validation to reviewed upstream
//! installer bytes, then verifies the same executable resolution used by the host.
use std::{path::Path, sync::Arc, time::Duration};

use crate::recipe::{CliFirstInstall, InstallerKind};
use crate::{CliAuthentication, CliInstallAction, CliInstallPhase, HostEnv, shutdown::Shutdown};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::{Error, Install, Installation, Maintenance, ProgressEvent, Requirements, Target};

use crate::{InstallDiagnostic, InstallStep, InstallTool};
pub(crate) mod commands;
mod diagnostic;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod transfer;

pub(crate) fn observable(recipe: CliFirstInstall) -> bool {
    cfg!(target_os = "macos")
        && [crate::providers::CODEX, crate::providers::CLAUDE_CODE]
            .iter()
            .any(|t| t.recipe.and_then(|r| r.first_install) == Some(recipe))
}

const TIMEOUT: Duration = Duration::from_secs(300);
const MAX_SCRIPT: usize = 256 * 1024;

fn event(step: InstallStep) -> ProgressEvent<CliInstallPhase> {
    let phase = match step {
        InstallStep::DownloadBootstrap | InstallStep::VerifyBootstrap => {
            CliInstallPhase::Downloading
        }
        InstallStep::RunInstaller | InstallStep::DownloadPayload => CliInstallPhase::Installing,
        InstallStep::VerifyInstallation | InstallStep::CheckAuthentication => {
            CliInstallPhase::Verifying
        }
    };
    ProgressEvent {
        phase,
        step: Some(step),
        bootstrap_bytes: None,
        transfer: None,
    }
}

// All three phase-only APIs keep the same number and order of callbacks.
pub(crate) fn phases(
    mut progress: impl FnMut(CliInstallPhase),
) -> impl FnMut(ProgressEvent<CliInstallPhase>) {
    let mut last = None;
    move |event| {
        if last != Some(event.phase) {
            last = Some(event.phase);
            progress(event.phase);
        }
    }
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
    install_with_progress(host, target, requirements, interruptible, phases(progress))
}

/// Like [`install`], including signal ownership, with observed substeps and optional transfer data.
pub fn install_with_progress(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    interruptible: bool,
    progress: impl FnMut(ProgressEvent<CliInstallPhase>),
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
        self.install_inner(
            target,
            requirements,
            shutdown,
            stopping,
            false,
            phases(progress),
        )
    }

    pub(crate) fn install_inner(
        &mut self,
        target: Target<'_>,
        requirements: &Requirements,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        interruptible: bool,
        mut progress: impl FnMut(ProgressEvent<CliInstallPhase>),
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
            if let Err(error) = &result
                && let Error::Shutdown(error) = error.root()
            {
                interrupted.set(Some(*error));
            }
            if !matches!(
                &result,
                Err(error) if matches!(error.root(), Error::Shutdown(crate::shutdown::ShutdownError::Unconfirmed))
            ) {
                work.confirm();
            }
            result
        };
        let plan = crate::install_plan::discover(self.host, target, verify);
        if let Some(error) = interrupted.get() {
            return Err(error.into());
        }
        shutdown.check_admission()?;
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
                    let work = run(
                        &host,
                        recipe,
                        shutdown,
                        receiver,
                        &mut progress,
                        commands::download,
                    );
                    tokio::pin!(work);
                    tokio::select! {
                        result = &mut work => result,
                        _ = interrupt.cancelled() => {
                            cancel.send_replace(true);
                            work.await
                        }
                    }
                } else {
                    run(
                        &host,
                        recipe,
                        shutdown,
                        stopping.clone(),
                        &mut progress,
                        commands::download,
                    )
                    .await
                }
            })?;
        }
        progress(event(InstallStep::VerifyInstallation));
        let verification_error = |error: Error| {
            error
                .at_stage(crate::Stage::Verify)
                .install_step(InstallStep::VerifyInstallation)
        };
        control.check().map_err(verification_error)?;
        let selection =
            crate::selection::Selection::discover(self.host, target).map_err(verification_error)?;
        let after = verify().map_err(verification_error)?;
        if !after.satisfies_requirements() {
            return Err(verification_error(Error::Verification(
                "the CLI does not meet the required version".into(),
            )));
        }
        selection
            .confirm_version_target(self.host, target, &after.installation.executable)
            .map_err(verification_error)?;
        progress(event(InstallStep::CheckAuthentication));
        let auth_error = |error: Error| {
            error
                .at_stage(crate::Stage::Authentication)
                .install_step(InstallStep::CheckAuthentication)
        };
        // The host may cancel or replace its selection inside the callback.
        control.check().map_err(auth_error)?;
        selection.recheck(self.host, target).map_err(auth_error)?;
        #[cfg(target_os = "macos")]
        {
            selection
                .revalidate_bundle(self.host, target)
                .map_err(auth_error)?;
            control.check().map_err(auth_error)?;
        }
        let authentication =
            match selection.status_blocking(self.host, target, shutdown, stopping, interruptible) {
                Err(Error::TimedOut) => CliAuthentication::Unknown,
                result => result.map_err(auth_error)?,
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
    progress: &mut impl FnMut(ProgressEvent<CliInstallPhase>),
    download: impl FnOnce(&HostEnv, CliFirstInstall, &Path) -> Result<Installation, Error>,
) -> Result<(), Error> {
    let deadline = tokio::time::Instant::now() + crate::options::budget(TIMEOUT, |t| t.install);
    let directory = tempfile::tempdir()?;
    let script = directory.path().join(match recipe.kind {
        InstallerKind::Shell | InstallerKind::Bash => "install.sh",
        InstallerKind::PowerShell => "install.ps1",
    });
    progress(event(InstallStep::DownloadBootstrap));
    command(
        InstallStep::DownloadBootstrap,
        host,
        download(host, recipe, &script)
            .map_err(|e| e.install_step(InstallStep::DownloadBootstrap))?,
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
    progress: &mut impl FnMut(ProgressEvent<CliInstallPhase>),
) -> Result<(), Error> {
    progress(event(InstallStep::VerifyBootstrap));
    crate::operation::Control {
        shutdown: shutdown.clone(),
        stopping: stopping.clone(),
    }
    .check()
    .map_err(|e| e.install_step(InstallStep::VerifyBootstrap))?;
    let length = verify_script(script, recipe.sha256)
        .map_err(|e| e.install_step(InstallStep::VerifyBootstrap))?;
    progress(ProgressEvent {
        bootstrap_bytes: Some(length),
        ..event(InstallStep::RunInstaller)
    });
    let installer = commands::installer(host, recipe, script)
        .map_err(|e| e.install_step(InstallStep::RunInstaller))?;
    #[cfg(any(target_os = "macos", all(test, unix)))]
    if observable(recipe)
        && let Some(observer) = transfer::Observer::prepare(host)
    {
        return observer
            .run(installer, shutdown, stopping, deadline, progress)
            .await;
    }
    command(
        InstallStep::RunInstaller,
        host,
        installer,
        shutdown,
        stopping,
        deadline.saturating_duration_since(tokio::time::Instant::now()),
    )
    .await?;
    Ok(())
}

fn verify_script(script: &Path, expected: &str) -> Result<u64, Error> {
    if std::fs::metadata(script)?.len() > MAX_SCRIPT as u64 {
        return Err(Error::Integrity);
    }
    let bytes = std::fs::read(script)?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected {
        return Err(Error::Integrity);
    }
    Ok(bytes.len() as u64)
}

async fn command(
    step: InstallStep,
    host: &HostEnv,
    command: Installation,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    timeout: impl Into<Option<Duration>>,
) -> Result<crate::Outcome, Error> {
    let mut diagnostic = diagnostic::command(step, &command);
    let result = crate::cli_update_process::execute(&command, host, shutdown, stopping, timeout)
        .await
        .map_err(|e| e.with_install_diagnostic(diagnostic))?;
    if result.timed_out {
        return Err(Error::TimedOut.with_install_diagnostic(diagnostic));
    }
    if !result.success {
        // Installer output may contain signed URLs, credentials or proxy configuration.
        diagnostic.exit_code = result.exit_code;
        let detail = result.exit_code.map_or_else(
            || "command terminated".into(),
            |code| format!("command exited with code {code}"),
        );
        return Err(Error::Installer(detail).with_install_diagnostic(diagnostic));
    }
    Ok(result)
}

#[cfg(all(test, unix))]
mod tests;

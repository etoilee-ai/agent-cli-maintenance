//! Official CLI authentication. Only the status enum crosses the host boundary.
use std::{io::IsTerminal, path::Path, sync::Arc, time::Duration};

use crate::recipe::AuthStatusFormat;
use crate::{CliAuthentication, HostEnv, shutdown::Shutdown};
use tokio::sync::watch;

use crate::{
    Error, Maintenance, Target, cli_update_process, first_install::commands::local,
    selection::Selection,
};

impl Selection {
    async fn probe(
        &self,
        host: &HostEnv,
        target: Target<'_>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
    ) -> Result<CliAuthentication, Error> {
        let authentication = status(host, target, self.program(), shutdown, stopping).await;
        if authentication.is_ok() || matches!(authentication, Err(Error::TimedOut)) {
            self.recheck(host, target)?;
        }
        authentication
    }
}

/// Probe without installing process-wide signal handlers in the embedding host.
pub fn auth_status(host: &HostEnv, target: Target<'_>) -> Result<CliAuthentication, Error> {
    auth_status_with_shutdown(host, target, &Arc::default())
}

/// Standalone terminal entry point. Ctrl-C cancels and reaps the CLI process.
/// Tokio signal dispositions are not restored on return, including errors; see crate-level
/// Signal ownership documentation before using this API in a long-lived process.
pub fn auth_status_interruptible(
    host: &HostEnv,
    target: Target<'_>,
) -> Result<CliAuthentication, Error> {
    crate::interrupt::scope(true, || {
        let shutdown = Arc::default();
        let selection = Selection::discover(host, target)?;
        interruptible(|stopping| selection.probe(host, target, &shutdown, stopping))
    })
}

pub fn auth_status_with_shutdown(
    host: &HostEnv,
    target: Target<'_>,
    shutdown: &Arc<Shutdown>,
) -> Result<CliAuthentication, Error> {
    let (_cancel, stopping) = watch::channel(false);
    Selection::discover(host, target)?.status_blocking(host, target, shutdown, stopping, false)
}

impl Selection {
    pub(crate) fn confirm_version_target(
        &self,
        host: &HostEnv,
        target: Target<'_>,
        executable: &Path,
    ) -> Result<(), Error> {
        if self.launcher != executable {
            return Err(Error::TargetChanged);
        }
        self.recheck(host, target)
    }

    pub(crate) fn status_blocking(
        &self,
        host: &HostEnv,
        target: Target<'_>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        can_interrupt: bool,
    ) -> Result<CliAuthentication, Error> {
        if can_interrupt {
            return interruptible(|stopping| self.probe(host, target, shutdown, stopping));
        }
        crate::runtime::blocking()?.block_on(self.probe(host, target, shutdown, stopping))
    }
}

async fn status(
    host: &HostEnv,
    target: Target<'_>,
    executable: &Path,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
) -> Result<CliAuthentication, Error> {
    let recipe = target
        .recipe
        .ok_or_else(|| Error::Message("official login is unavailable".into()))?
        .authentication;
    let mut stdout = Vec::new();
    let result = cli_update_process::execute_auth(
        &local(executable, recipe.status_args),
        host,
        shutdown,
        stopping,
        crate::options::budget(Duration::from_secs(10), |t| t.authentication),
        Some(&mut stdout),
    )
    .await?;
    if result.timed_out {
        return Err(Error::TimedOut);
    }
    Ok(match recipe.status_format {
        AuthStatusFormat::SignedOutLine(_) if result.success => CliAuthentication::Authenticated,
        AuthStatusFormat::SignedOutLine(line)
            if result.detail.lines().any(|s| s.trim() == line) =>
        {
            CliAuthentication::Required
        }
        AuthStatusFormat::JsonBoolean(field) => {
            let value = serde_json::from_slice::<serde_json::Value>(&stdout).ok();
            match (result.success, value.and_then(|v| v[field].as_bool())) {
                (true, Some(true)) => CliAuthentication::Authenticated,
                (false, Some(false)) => CliAuthentication::Required,
                _ => CliAuthentication::Unknown,
            }
        }
        _ => CliAuthentication::Unknown,
    })
}

/// Sign in without installing process-wide signal handlers in the embedding host.
pub fn login(host: &HostEnv, target: Target<'_>) -> Result<CliAuthentication, Error> {
    let (_cancel, stopping) = watch::channel(false);
    Maintenance::acquire(host)?.sign_in(target, &Arc::default(), stopping)
}

/// Standalone terminal entry point with Ctrl-C cancellation.
/// Tokio signal dispositions are not restored on return, including errors; see crate-level
/// Signal ownership documentation before using this API in a long-lived process.
pub fn login_interruptible(host: &HostEnv, target: Target<'_>) -> Result<CliAuthentication, Error> {
    login_interruptible_for(host, target, None)
}

/// Check the remembered launcher under the maintenance lock before any login probe.
pub fn login_interruptible_for(
    host: &HostEnv,
    target: Target<'_>,
    remembered: Option<&Path>,
) -> Result<CliAuthentication, Error> {
    crate::interrupt::scope(true, || {
        let guard = Maintenance::acquire(host)?;
        let shutdown = Arc::default();
        interruptible(|stopping| {
            guard.login_selected(
                target,
                &shutdown,
                stopping,
                std::io::stderr().is_terminal(),
                remembered,
            )
        })
    })
}

fn interruptible<F>(
    start: impl FnOnce(watch::Receiver<bool>) -> F,
) -> Result<CliAuthentication, Error>
where
    F: std::future::Future<Output = Result<CliAuthentication, Error>>,
{
    crate::interrupt::scope(true, || {
        let (cancel, stopping) = watch::channel(false);
        crate::runtime::blocking()?.block_on(async {
            let mut interrupt = crate::interrupt::Interrupt::new(true)?;
            let work = start(stopping);
            tokio::pin!(work);
            tokio::select! {
                result = &mut work => result,
                _ = interrupt.cancelled() => { cancel.send_replace(true); work.await }
            }
        })
    })
}

impl Maintenance<'_> {
    pub fn sign_in(
        &mut self,
        target: Target<'_>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
    ) -> Result<CliAuthentication, Error> {
        self.sign_in_for(target, shutdown, stopping, None)
    }

    pub(crate) fn sign_in_for(
        &mut self,
        target: Target<'_>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        remembered: Option<&Path>,
    ) -> Result<CliAuthentication, Error> {
        crate::runtime::blocking()?
            .block_on(self.login_selected(target, shutdown, stopping, false, remembered))
    }

    async fn login_selected(
        &self,
        target: Target<'_>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        terminal: bool,
        remembered: Option<&Path>,
    ) -> Result<CliAuthentication, Error> {
        let selected = Selection::discover_for(self.host, target, remembered)?;
        let recipe = target
            .recipe
            .ok_or_else(|| Error::Message("official login is unavailable".into()))?
            .authentication;
        let before = selected
            .probe(self.host, target, shutdown, stopping.clone())
            .await?;
        match before {
            CliAuthentication::Authenticated => return Ok(before),
            CliAuthentication::Unknown => return Err(Error::ManualLogin(recipe.manual)),
            CliAuthentication::Required => {}
        }
        if terminal {
            eprintln!(
                "If the browser gives you a sign-in code to paste, cancel with Ctrl-C and follow the provider’s terminal instructions: {}",
                recipe.manual
            );
        }
        #[cfg(target_os = "macos")]
        selected.revalidate_bundle(self.host, target)?;
        let result = cli_update_process::execute_login(
            &local(selected.program(), recipe.login_args),
            self.host,
            shutdown,
            stopping.clone(),
            terminal,
        )
        .await?;
        if result.timed_out {
            return Err(Error::TimedOut);
        }
        if !result.success {
            return Err(Error::ManualLogin(recipe.manual));
        }
        selected.recheck(self.host, target)?;
        #[cfg(target_os = "macos")]
        selected.revalidate_bundle(self.host, target)?;
        selected.probe(self.host, target, shutdown, stopping).await
    }
}

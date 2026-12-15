//! Read-only composition. Never hold a maintenance lock while the caller reviews results.
use crate::{
    Capabilities, Check, CliAuthentication, CliInstallAction, Error, HostEnv, LaunchProblem,
    Maintenance, Operation, Requirements, Stage, Target, operation::Control, selection::Selection,
};
use std::path::Path;

pub fn capabilities(target: Target<'_>) -> Capabilities {
    use Operation::*;
    let mut operations = vec![Capabilities, Discover, Resolve, InstallPlan, Plan];
    if let Some(recipe) = target.recipe {
        operations.extend([Check, Inspect, Verify, Update, AuthStatus, LoginPlan, Login]);
        if recipe.first_install.is_some() {
            operations.push(Install);
        }
    }
    let observable = target
        .recipe
        .and_then(|r| r.first_install)
        .is_some_and(crate::first_install::observable);
    crate::Capabilities {
        protocol_version: crate::PROTOCOL_VERSION,
        provider: target.name.to_owned(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        bundled: crate::providers::SUPPORTED_TARGET,
        operations,
        doctor: true,
        interactive_login: false,
        native_timeouts: true,
        payload_progress: observable,
        download_stall_timeout: observable,
    }
}

/// For standalone callers that own process signal handlers. Embedded hosts use MaintenanceClient.
pub fn check_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    remembered: Option<&Path>,
) -> Result<Check, Error> {
    crate::interrupt::scope(true, || {
        collect(
            host,
            target,
            requirements,
            remembered,
            true,
            &Control::detached(),
        )
    })
}

pub(crate) fn collect(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    remembered: Option<&Path>,
    interruptible: bool,
    control: &Control,
) -> Result<Check, Error> {
    control.check()?;
    let launch = crate::launch::resolve(host, target, remembered)?;
    if Maintenance::is_busy(host)? {
        return Err(Error::Busy);
    }
    let mut check = Check {
        application_owner: None,
        desktop: None,
        launch,
        verification: None,
        authentication: None,
        action: CliInstallAction::Repair,
        can_update: false,
        manual_reason: None,
        probe: None,
    };
    if let Some(problem) = check.launch.problem {
        if problem == LaunchProblem::MissingCli {
            // The first-install policy already handles occupied locations and unsupported hosts.
            // Never probe a newly appeared CLI in this branch.
            check.action =
                crate::install_plan::discover(host, target, || Err(Error::TargetChanged)).action;
            if crate::launch::resolve(host, target, remembered)? != check.launch {
                return Err(Error::TargetChanged);
            }
        }
        return Ok(check);
    }
    let mut verifier = crate::app_bundle::Verifier::default();
    let selection = Selection::verified(host, target, remembered, &mut verifier).map_err(
        |error| match error {
            Error::Message(_) | Error::BrokenLauncher { .. } | Error::LauncherChanged(_) => {
                Error::TargetChanged
            }
            other => other,
        },
    )?;
    if check.launch.executable.as_ref() != Some(&selection.launcher)
        || check.launch.resolved.as_deref() != Some(selection.resolved())
    {
        return Err(Error::TargetChanged);
    }
    let inspection = crate::verification::inspect_snapshot(
        host,
        target,
        &selection,
        check.launch.method,
        interruptible,
        Some(control),
    );
    match inspection {
        Ok(inspection) => {
            let verification = crate::verification::assess(inspection, requirements);
            control.check()?;
            #[cfg(target_os = "macos")]
            {
                selection.revalidate_bundle(host, target)?;
                control.check()?;
            }
            let auth = selection.status_blocking(
                host,
                target,
                &control.shutdown,
                control.stopping.clone(),
                interruptible,
            );
            check.authentication = Some(match auth {
                Ok(status) => status,
                Err(Error::TimedOut) => CliAuthentication::Unknown,
                Err(error) => return Err(error.at_stage(Stage::Authentication)),
            });
            check.action = if verification.satisfies_requirements() {
                CliInstallAction::Ready
            } else {
                CliInstallAction::Update
            };
            check.verification = Some(verification);
        }
        Err(error) => match error.root() {
            Error::Probe(probe) => check.probe = Some(probe.clone()),
            _ => return Err(error.at_stage(Stage::Verify)),
        },
    }
    control.check()?;
    let plan = crate::planned_update::with_verifier(host, target, &mut verifier);
    if plan.installation.executable != check.launch.executable
        || plan.installation.method != check.launch.method
        || crate::launch::resolve(host, target, None)? != check.launch
    {
        return Err(Error::TargetChanged);
    }
    selection.recheck(host, target)?;
    check.can_update = plan.installation.plan.automatic && plan.target_key.is_some();
    check.manual_reason = plan.installation.plan.reason;
    check.application_owner = plan.application_owner;
    check.desktop = plan.desktop;
    Ok(check)
}

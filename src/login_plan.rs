//! Read-only plans for hosts which own the official sign-in process.
use crate::{
    CliAuthentication, Error, HostEnv, LoginAction, LoginPlan, Maintenance, Target, cli, launch,
    operation::Control, selection::Selection,
};
use std::path::Path;

/// Signal-aware standalone planning. Embedded callers use MaintenanceClient::login_plan.
pub fn login_plan_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    remembered: Option<&Path>,
) -> Result<LoginPlan, Error> {
    crate::interrupt::scope(true, || {
        prepare(host, target, remembered, true, &Control::detached())
    })
}

/// Signal-aware status with a saved launcher and optional login identity precondition.
pub fn auth_status_interruptible_for(
    host: &HostEnv,
    target: Target<'_>,
    remembered: Option<&Path>,
    expected: Option<&str>,
) -> Result<CliAuthentication, Error> {
    crate::interrupt::scope(true, || {
        status(
            host,
            target,
            remembered,
            expected,
            true,
            &Control::detached(),
        )
    })
}

pub(crate) fn status(
    host: &HostEnv,
    target: Target<'_>,
    remembered: Option<&Path>,
    expected: Option<&str>,
    interruptible: bool,
    control: &Control,
) -> Result<CliAuthentication, Error> {
    control.check()?;
    if (expected.is_some() || remembered.is_some()) && Maintenance::is_busy(host)? {
        return Err(Error::Busy);
    }
    let selection = Selection::discover_for(host, target, remembered).map_err(|err| match err {
        Error::LauncherChanged(_) | Error::Context { .. } => err,
        _ if expected.is_some() => Error::TargetChanged,
        _ => err,
    })?;
    let validate = || {
        if let Some(key) = expected
            && (selection
                .login_binding(host, target)
                .map_err(|_| Error::TargetChanged)?
                .0
                != key
                || !cli::runnable(&selection.launcher))
        {
            return Err(Error::TargetChanged);
        }
        Ok(())
    };
    validate()?;
    control.check()?;
    let result = selection.status_blocking(
        host,
        target,
        &control.shutdown,
        control.stopping.clone(),
        interruptible,
    )?;
    validate()?;
    Ok(result)
}

pub(crate) fn prepare(
    host: &HostEnv,
    target: Target<'_>,
    remembered: Option<&Path>,
    interruptible: bool,
    control: &Control,
) -> Result<LoginPlan, Error> {
    control.check()?;
    if Maintenance::is_busy(host)? {
        return Err(Error::Busy);
    }
    let mut plan = LoginPlan {
        provider: match target.cli.program {
            "claude" => "claude-code",
            id => id,
        }
        .to_owned(),
        action: LoginAction::Unavailable,
        launch: launch::resolve(host, target, remembered)?,
        authentication: None,
        command: None,
        target_key: None,
    };
    if target.recipe.is_none() || plan.launch.problem.is_some() {
        return Ok(plan);
    }
    let selection = Selection::discover_for(host, target, plan.launch.executable.as_deref())?;
    if Some(selection.resolved()) != plan.launch.resolved.as_deref() {
        return Err(Error::TargetChanged);
    }
    let (key, command) = selection.login_binding(host, target)?;
    control.check()?;
    let auth = selection.status_blocking(
        host,
        target,
        &control.shutdown,
        control.stopping.clone(),
        interruptible,
    )?;
    control.check()?;
    if launch::resolve(host, target, remembered)? != plan.launch
        || selection.login_binding(host, target)?.0 != key
    {
        return Err(Error::TargetChanged);
    }
    plan.authentication = Some(auth);
    plan.action = match auth {
        CliAuthentication::Unknown => LoginAction::Manual,
        CliAuthentication::Authenticated => LoginAction::Authenticated,
        CliAuthentication::Required => {
            plan.command = Some(command);
            plan.target_key = Some(key);
            LoginAction::Login
        }
    };
    Ok(plan)
}

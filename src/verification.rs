use crate::HostEnv;
use crate::recipe::CliVersionFormat;
use crate::{ChannelStatus, Inspection, Requirements, Verification};
use semver::Version;

use crate::{Error, Installation, Target, plan, selection::Selection};

pub fn parse_version(output: &[u8], format: CliVersionFormat) -> Option<Version> {
    let token = std::str::from_utf8(output)
        .ok()?
        .trim()
        .strip_prefix(format.prefix)?
        .strip_suffix(format.suffix)?;
    Version::parse(token).ok()
}

/// Inspect a stable selection using a blocking probe without signal handlers.
pub fn inspect(host: &HostEnv, target: Target<'_>) -> Result<Inspection, Error> {
    inspect_selected(host, target, &plan(host, target))
}

/// Standalone entry point that cleans up the probe on Ctrl-C or Unix SIGTERM.
/// Tokio signal dispositions are not restored on return, including errors; see crate-level
/// Signal ownership documentation before using this API in a long-lived process.
pub fn inspect_interruptible(host: &HostEnv, target: Target<'_>) -> Result<Inspection, Error> {
    crate::interrupt::scope(true, || {
        inspect_selected_interruptible(host, target, &plan(host, target), true)
    })
}

/// Standalone version check bound to a reviewed probe key, with signal cancellation.
pub fn inspect_bound_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    key: &str,
) -> Result<Inspection, Error> {
    crate::interrupt::scope(true, || {
        inspect_bound_controlled(host, target, key, true, None)
    })
}

pub(crate) fn inspect_bound_controlled(
    host: &HostEnv,
    target: Target<'_>,
    key: &str,
    interruptible: bool,
    control: Option<&crate::operation::Control>,
) -> Result<Inspection, Error> {
    if crate::Maintenance::is_busy(host)? {
        return Err(Error::Busy);
    }
    let install = plan(host, target);
    let selection = Selection::discover_for(host, target, install.executable.as_deref())?;
    if selection.probe_binding(host, target)? != key {
        return Err(Error::TargetChanged);
    }
    let result = inspect_snapshot(
        host,
        target,
        &selection,
        install.method,
        interruptible,
        control,
    );
    // A failed version command may itself have replaced the launcher.
    // Do not let a recoverable probe error mask a changed selection.
    if matches!(&result, Err(Error::Probe(_))) {
        selection.recheck(host, target)?;
    }
    result
}

pub(crate) fn inspect_selected(
    host: &HostEnv,
    target: Target<'_>,
    install: &Installation,
) -> Result<Inspection, Error> {
    inspect_selected_interruptible(host, target, install, false)
}

pub(crate) fn inspect_selected_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    install: &Installation,
    interruptible: bool,
) -> Result<Inspection, Error> {
    inspect_selected_controlled(host, target, install, interruptible, None)
}

pub(crate) fn inspect_selected_controlled(
    host: &HostEnv,
    target: Target<'_>,
    install: &Installation,
    interruptible: bool,
    control: Option<&crate::operation::Control>,
) -> Result<Inspection, Error> {
    let executable =
        install
            .executable
            .clone()
            .ok_or_else(|| crate::CliProbeError::MissingCli {
                program: target.cli.program.into(),
                override_variable: target.cli.override_variable.into(),
            })?;
    let selection = Selection::discover(host, target)?;
    if selection.launcher != executable {
        return Err(Error::TargetChanged);
    }
    let method = install
        .program
        .as_ref()
        .and_then(|_| install.execution_method());
    inspect_snapshot(host, target, &selection, method, interruptible, control)
}

pub(crate) fn inspect_snapshot(
    host: &HostEnv,
    target: Target<'_>,
    selection: &Selection,
    method: Option<crate::CliUpdateMethod>,
    interruptible: bool,
    control: Option<&crate::operation::Control>,
) -> Result<Inspection, Error> {
    let executable = selection.launcher.clone();
    let recipe = target
        .recipe
        .ok_or_else(|| Error::Message("adapter has no maintenance recipe".into()))?;
    let resolved = selection.resolved().to_owned();
    let dirs = crate::launch::provider_dirs(host, &executable);
    let output = crate::probe::for_host(
        target.name,
        &executable,
        &std::env::join_paths(dirs)?,
        host,
        &|| selection.recheck(host, target),
        interruptible,
        control,
    )?;
    selection.recheck(host, target)?;
    let version = parse_version(&output, recipe.version).ok_or_else(|| {
        crate::CliProbeError::VersionInvalid {
            agent: target.name.into(),
        }
    })?;
    Ok(Inspection {
        executable,
        resolved,
        method,
        version,
    })
}

pub fn verify(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
) -> Result<Verification, Error> {
    verify_with_interrupt(host, target, requirements, false)
}

/// Verify with standalone signal cancellation. Embedded hosts should use `verify`.
/// Tokio signal dispositions are not restored on return, including errors; see crate-level
/// Signal ownership documentation before using this API in a long-lived process.
pub fn verify_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
) -> Result<Verification, Error> {
    verify_with_interrupt(host, target, requirements, true)
}

pub(crate) fn verify_with_interrupt(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    interruptible: bool,
) -> Result<Verification, Error> {
    verify_controlled(host, target, requirements, interruptible, None)
}

pub(crate) fn verify_controlled(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    interruptible: bool,
    control: Option<&crate::operation::Control>,
) -> Result<Verification, Error> {
    crate::interrupt::scope(interruptible, || {
        let installation =
            inspect_selected_controlled(host, target, &plan(host, target), interruptible, control)?;
        Ok(assess(installation, requirements))
    })
    .map_err(|error| error.at_stage(crate::Stage::Verify))
}

pub(crate) fn assess(installation: Inspection, requirements: &Requirements) -> Verification {
    use std::cmp::Ordering;
    let minimum = requirements.minimum.clone();
    let meets_minimum = minimum
        .as_ref()
        .map(|min| installation.version.cmp_precedence(min).is_ge());
    let channel_status = match requirements
        .channel_version
        .as_ref()
        .map(|tip| installation.version.cmp_precedence(tip))
    {
        None => ChannelStatus::Unknown,
        Some(Ordering::Equal) => ChannelStatus::Current,
        Some(Ordering::Less) => ChannelStatus::Behind,
        Some(Ordering::Greater) => ChannelStatus::Ahead,
    };
    Verification {
        installation,
        minimum,
        meets_minimum,
        channel_version: requirements.channel_version.clone(),
        channel_status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(bytes: &[u8], format: CliVersionFormat) -> bool {
        parse_version(bytes, format).is_some()
    }

    #[test]
    fn checks_the_adapters_version_format_instead_of_inventing_a_minimum() {
        let format = CliVersionFormat {
            prefix: "",
            suffix: " (Claude Code)",
        };
        assert!(valid(b"2.1.89 (Claude Code)\n", format));
        assert!(valid(b"2.2.0-beta.1 (Claude Code)", format));
        assert!(!valid(b"unrelated CLI", format));
        assert!(!valid(b"2.1.89", format));
        assert!(!valid(b"2.1.x (Claude Code)", format));
    }
}

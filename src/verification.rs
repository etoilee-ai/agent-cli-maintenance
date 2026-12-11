use std::path::PathBuf;

use crate::{CliUpdateMethod, HostEnv};
use crate::{cli, recipe::CliVersionFormat};
use semver::Version;
use serde::Serialize;

use crate::{Error, Installation, Target, plan, selection::Selection};

#[derive(Debug, Serialize)]
pub struct Inspection {
    pub executable: PathBuf,
    pub resolved: PathBuf,
    pub version: Version,
    pub method: Option<CliUpdateMethod>,
}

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
    let recipe = target
        .recipe
        .ok_or_else(|| Error::Message("adapter has no maintenance recipe".into()))?;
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
    let resolved = selection.resolved().to_owned();
    let mut dirs = cli::search_dirs(host);
    if let Some(parent) = executable.parent() {
        dirs.insert(0, parent.into());
    }
    let output = crate::probe::for_host(
        target.name,
        &executable,
        &std::env::join_paths(dirs)?,
        host,
        interruptible,
        control,
    )?;
    selection.recheck(host, target)?;
    let version = parse_version(&output, recipe.version).ok_or_else(|| {
        Error::Message(format!(
            "{} returned an unrecognized version",
            executable.display()
        ))
    })?;
    let method = install
        .program
        .as_ref()
        .and_then(|_| install.plan.commands.first().map(|c| c.method));
    Ok(Inspection {
        executable,
        resolved,
        method,
        version,
    })
}

#[derive(Default)]
pub struct Requirements {
    /// Optional caller-supplied floor. `None` imposes no minimum version.
    pub minimum: Option<Version>,
    /// Authoritative version for the selected release channel, when known to the host.
    pub channel_version: Option<Version>,
}

#[derive(Debug, Serialize)]
pub struct Verification {
    pub installation: Inspection,
    pub minimum: Option<Version>,
    pub meets_minimum: Option<bool>,
    pub channel_version: Option<Version>,
    pub channel_status: ChannelStatus,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelStatus {
    Unknown,
    Current,
    Behind,
    Ahead,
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
        use std::cmp::Ordering;
        let installation =
            inspect_selected_controlled(host, target, &plan(host, target), interruptible, control)?;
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
        Ok(Verification {
            installation,
            minimum,
            meets_minimum,
            channel_version: requirements.channel_version.clone(),
            channel_status,
        })
    })
}

impl Verification {
    pub fn satisfies_requirements(&self) -> bool {
        self.meets_minimum != Some(false) && self.channel_status != ChannelStatus::Behind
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

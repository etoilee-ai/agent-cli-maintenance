use crate::cli;
use crate::{CliInstallAction, CliInstallPlan, HostEnv, SystemText};

use crate::{Maintenance, Requirements, Target};

/// Read installation evidence without starting an installer.
pub fn install_plan(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
) -> Result<CliInstallPlan, crate::Error> {
    plan_with_probe(host, target, || crate::verify(host, target, requirements))
}

/// Standalone plan entry point with signal cancellation during version probes.
/// Tokio signal dispositions are not restored on return, including errors; see crate-level
/// Signal ownership documentation before using this API in a long-lived process.
pub fn install_plan_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
) -> Result<CliInstallPlan, crate::Error> {
    crate::interrupt::scope(true, || {
        plan_with_probe(host, target, || {
            crate::verify_interruptible(host, target, requirements)
        })
    })
}

pub(crate) fn plan_with_probe(
    host: &HostEnv,
    target: Target<'_>,
    probe: impl FnOnce() -> Result<crate::Verification, crate::Error>,
) -> Result<CliInstallPlan, crate::Error> {
    if Maintenance::is_busy(host)? {
        let mut plan = metadata(host, target);
        plan.action = CliInstallAction::Busy;
        return Ok(plan);
    }
    let mut shutdown = None;
    let plan = discover(host, target, || {
        let result = probe();
        if let Err(error) = &result
            && let crate::Error::Shutdown(error) = error.root()
        {
            shutdown = Some(*error);
        }
        result
    });
    match shutdown {
        Some(error) => Err(error.into()),
        None => Ok(plan),
    }
}

fn metadata(host: &HostEnv, target: Target<'_>) -> CliInstallPlan {
    let recipe = target.recipe.and_then(|recipe| recipe.first_install);
    let location = target.recipe.and_then(|update| {
        if let Some(standalone) = update.standalone {
            return standalone.launcher_path(host);
        }
        update
            .native
            .filter(|_| recipe.is_some() && host.home.is_absolute())
            .map(|native| host.home.join(native.launcher))
    });
    CliInstallPlan {
        action: CliInstallAction::Unsupported,
        publisher: recipe.map(|recipe| recipe.publisher.into()),
        source: recipe.map(|recipe| recipe.url.into()),
        location: location
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        detail: None,
    }
}

pub(super) fn discover(
    host: &HostEnv,
    target: Target<'_>,
    verify: impl FnOnce() -> Result<crate::Verification, crate::Error>,
) -> CliInstallPlan {
    let mut plan = metadata(host, target);
    let recipe = target.recipe.and_then(|recipe| recipe.first_install);
    let standalone = target.recipe.and_then(|recipe| recipe.standalone);
    let selected = cli::find_installed(host, &cli::search_dirs(host), &target.cli, target.recipe);
    if let Some(selected) = selected {
        match verify() {
            Ok(verified) => {
                plan.location = Some(
                    verified
                        .installation
                        .executable
                        .to_string_lossy()
                        .into_owned(),
                );
                plan.action = if verified.satisfies_requirements() {
                    CliInstallAction::Ready
                } else {
                    CliInstallAction::Update
                };
            }
            Err(error) => {
                plan.location = Some(selected.display().to_string());
                plan.action = CliInstallAction::Repair;
                plan.detail = Some(SystemText::of(&error));
            }
        }
        return plan;
    }
    // An explicit path owns selection even when it is broken. Installing elsewhere would not
    // repair the host's normal launch path and could overwrite a different user's settings.
    let occupied = plan.location.as_deref().map(std::path::Path::new).filter(|path| {
        !matches!(path.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    });
    let invalid_config = host
        .var_os(target.config_variable)
        .filter(|path| !std::path::Path::new(path).is_absolute());
    let invalid_location = standalone
        .and_then(|recipe| host.var_os(recipe.install_dir_variable))
        .filter(|_| plan.location.is_none());
    let repair = host
        .var_os(target.cli.override_variable)
        .map(std::path::PathBuf::from)
        .or_else(|| occupied.map(std::path::Path::to_owned))
        .or_else(|| cli::broken_launcher(host, target))
        .or_else(|| {
            invalid_config
                .or(invalid_location)
                .map(std::path::PathBuf::from)
        });
    if let Some(path) = repair {
        plan.action = CliInstallAction::Repair;
        plan.location = Some(path.display().to_string());
        plan.detail = Some(SystemText::verbatim(format!(
            "Check the existing launcher or configured path: {}",
            path.display()
        )));
    } else if recipe.is_some_and(|r| {
        host.home
            .to_string_lossy()
            .contains(r.unsupported_home_chars)
    }) {
        plan.detail = Some(SystemText::verbatim(
            "The official installer treats characters in this profile path as wildcards. Use the manual installation guide.",
        ));
    } else if recipe.is_some() && plan.location.is_some() {
        plan.action = CliInstallAction::Install;
    }
    plan
}

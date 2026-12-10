//! A plan reference records what a host selected before handing work to another process.
mod manager;

use std::path::{Path, PathBuf};

use crate::{CliUpdateMethod, HostEnv};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{Error, Installation, Target, cli_update_plan, plan};

#[derive(Serialize)]
pub struct UpdatePlan {
    #[serde(flatten)]
    pub installation: Installation,
    /// Opaque equality precondition. Only an identifiable automatic target has a key.
    pub target_key: Option<String>,
}

pub fn plan_update(host: &HostEnv, target: Target<'_>) -> UpdatePlan {
    let installation = plan(host, target);
    let target_key = binding(host, target, &installation).map(|binding| binding.key);
    UpdatePlan {
        installation,
        target_key,
    }
}

struct Binding {
    key: String,
    // Keep the exact path fingerprinted by this check for native process creation.
    resolved_program: PathBuf,
}

fn binding(host: &HostEnv, target: Target<'_>, installation: &Installation) -> Option<Binding> {
    if !installation.plan.automatic {
        return None;
    }
    let launcher = installation.executable.as_deref()?;
    let manager = installation.program.as_deref()?;
    let method = installation.plan.commands.first()?.method;
    // On Windows an npm .cmd launcher can stay put while its package entry is redirected.
    let package_entry = if method == CliUpdateMethod::Npm {
        cli_update_plan::npm_entry(launcher, target.cli.program, target.recipe?)
    } else {
        None
    };
    let package = package_entry
        .as_deref()
        .map(file_identity)
        .transpose()
        .ok()?;
    let selected = file_identity(launcher).ok()?;
    let identified = manager::identify(manager, method, host)?;
    let resolved_program = identified.path();
    if method == CliUpdateMethod::Native && resolved_program != selected.0 {
        return None;
    }
    let payloads = if method == CliUpdateMethod::Npm {
        npm_payloads(
            host,
            package_entry.as_deref().unwrap_or(&selected.0),
            target.recipe?,
        )?
    } else {
        vec![]
    };
    let binding = (
        target.cli.program,
        launcher,
        selected,
        package,
        payloads,
        manager,
        &identified,
        &installation.args,
        &installation.plan.commands,
        &host.home,
        crate::config_path(
            host,
            target.config_variable,
            target.default_config_directory,
        ),
    );
    // Length-delimited JSON values keep whitespace and argument boundaries distinct.
    let bytes = serde_json::to_vec(&binding).ok()?;
    Some(Binding {
        key: format!("{:x}", Sha256::digest(bytes)),
        resolved_program: resolved_program.to_owned(),
    })
}

// Bind every installed architecture so an x64 Node on an arm64 machine is also covered.
// Node searches from the real JS entry through ancestor node_modules, then NODE_PATH.
// Official launchers fall back to vendor in the main package when the optional alias is absent.
pub(crate) fn npm_payloads(
    host: &HostEnv,
    entry: &Path,
    recipe: crate::recipe::CliUpdate,
) -> Option<Vec<(PathBuf, Option<FileIdentity>)>> {
    if recipe.npm_platform_binaries.is_empty() {
        return Some(vec![]);
    }
    let entry = entry.canonicalize().ok()?;
    let mut roots: Vec<_> = entry
        .parent()?
        .ancestors()
        .filter(|p| !p.ends_with("node_modules"))
        .map(|p| p.join("node_modules"))
        .collect();
    if let Some(paths) = host.var("NODE_PATH") {
        roots.extend(std::env::split_paths(paths));
    }
    roots.extend([
        host.home.join(".node_modules"),
        host.home.join(".node_libraries"),
    ]);
    let package = entry
        .ancestors()
        .find(|p| p.ends_with(recipe.npm_package))?;
    let mut payloads = Vec::new();
    for &(alias, relative) in recipe.npm_platform_binaries {
        let installed = roots
            .iter()
            .map(|root| root.join(alias))
            .find(|pkg| pkg.join("package.json").is_file());
        let binary = installed.as_deref().unwrap_or(package).join(relative);
        let identity = match file_identity(&binary) {
            Ok(identity) => Some(identity),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };
        payloads.push((binary, identity));
    }
    Some(payloads)
}

// Include the OS file identity so replacing an executable at the same pathname invalidates
// the old plan. A normal update may replace it after the last pre-execution check.
pub(crate) type FileIdentity = (PathBuf, u64, u64, u64, i128);

pub(crate) fn file_identity(path: &Path) -> std::io::Result<FileIdentity> {
    let resolved = path.canonicalize()?;
    #[cfg(unix)]
    let (metadata, volume, file) = {
        use std::os::unix::fs::MetadataExt;
        let metadata = resolved.metadata()?;
        let (volume, file) = (metadata.dev(), metadata.ino());
        (metadata, volume, file)
    };
    #[cfg(windows)]
    let (metadata, volume, file) = {
        let handle = std::fs::File::open(&resolved)?;
        let info = winapi_util::file::information(&handle)?;
        (
            handle.metadata()?,
            info.volume_serial_number(),
            info.file_index(),
        )
    };
    let modified_ns = match metadata.modified()?.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => since.as_nanos() as i128,
        Err(before) => -(before.duration().as_nanos() as i128),
    };
    Ok((resolved, volume, file, metadata.len(), modified_ns))
}

pub(crate) fn matching(
    host: &HostEnv,
    target: Target<'_>,
    expected: &str,
) -> Result<Installation, Error> {
    let mut current = plan(host, target);
    let binding = binding(host, target, &current)
        .filter(|binding| binding.key == expected)
        .ok_or(Error::TargetChanged)?;
    if current.plan.commands[0].method == CliUpdateMethod::Native {
        current.program = Some(binding.resolved_program);
    }
    Ok(current)
}

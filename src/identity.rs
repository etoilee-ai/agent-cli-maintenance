//! Stable executable and package identities shared by discovery and planning.
use crate::HostEnv;
use std::path::{Path, PathBuf};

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
    if let Some(paths) = host.var_os("NODE_PATH") {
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

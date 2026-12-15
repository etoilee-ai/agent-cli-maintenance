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
// Include status change time for in-place rewrites with a restored mtime.
// Read it from the same metadata or handle for launchers and their dependencies.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize)]
pub(crate) struct FileTimes {
    modified_ns: i128,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    changed: i64,
}

pub(crate) type FileIdentity = (PathBuf, u64, u64, u64, FileTimes);

#[cfg(windows)]
#[allow(unsafe_code)]
fn change_time(file: &std::fs::File) -> std::io::Result<i64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{FILE_BASIC_INFO, FileBasicInfo, GetFileInformationByHandleEx},
    };
    let mut basic = FILE_BASIC_INFO::default();
    // SAFETY: file owns the handle for the call, and the writable buffer and
    // byte count match the requested FileBasicInfo class.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&raw mut basic).cast(),
            std::mem::size_of_val(&basic) as u32,
        )
    }
    .map_err(std::io::Error::other)?;
    Ok(basic.ChangeTime)
}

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
    let (metadata, volume, file, changed) = {
        let handle = std::fs::File::open(&resolved)?;
        let info = winapi_util::file::information(&handle)?;
        (
            handle.metadata()?,
            info.volume_serial_number(),
            info.file_index(),
            change_time(&handle)?,
        )
    };
    let modified_ns = match metadata.modified()?.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => since.as_nanos() as i128,
        Err(before) => -(before.duration().as_nanos() as i128),
    };
    let times = FileTimes {
        modified_ns,
        #[cfg(windows)]
        changed,
        #[cfg(unix)]
        changed: {
            use std::os::unix::fs::MetadataExt;
            (metadata.ctime(), metadata.ctime_nsec())
        },
    };
    Ok((resolved, volume, file, metadata.len(), times))
}

/// Fingerprints use native path units, not display text or Unicode replacement characters.
#[derive(serde::Serialize)]
pub(crate) struct NativePath<'a>(#[serde(serialize_with = "serialize_native_path")] pub &'a Path);

pub(crate) fn serialize_native_path<S: serde::Serializer>(
    path: &Path,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        ("unix-bytes", path.as_os_str().as_bytes()).serialize(serializer)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        (
            "windows-utf16",
            path.as_os_str().encode_wide().collect::<Vec<_>>(),
        )
            .serialize(serializer)
    }
}

pub(crate) fn identity_key(value: &FileIdentity) -> (NativePath<'_>, u64, u64, u64, FileTimes) {
    (NativePath(&value.0), value.1, value.2, value.3, value.4)
}

#[cfg(all(test, unix))]
mod native_path_tests {
    use super::*;
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    #[test]
    fn fingerprints_preserve_non_unicode_path_units_and_boundaries() {
        let native = PathBuf::from(OsString::from_vec(vec![255]));
        let display = PathBuf::from("\u{fffd}");
        assert_ne!(
            serde_json::to_vec(&NativePath(&native)).unwrap(),
            serde_json::to_vec(&NativePath(&display)).unwrap()
        );
        assert_ne!(
            serde_json::to_vec(&(NativePath(Path::new("a")), NativePath(Path::new("bc")))).unwrap(),
            serde_json::to_vec(&(NativePath(Path::new("ab")), NativePath(Path::new("c")))).unwrap()
        );
    }
}

#[cfg(all(test, windows))]
mod native_windows_path_tests {
    use super::*;
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    #[test]
    fn fingerprints_preserve_unpaired_utf16_units() {
        let native = PathBuf::from(OsString::from_wide(&[0xd800]));
        let display = PathBuf::from("\u{fffd}");
        assert_ne!(
            serde_json::to_vec(&NativePath(&native)).unwrap(),
            serde_json::to_vec(&NativePath(&display)).unwrap()
        );
    }
}

//! Bind the actual manager selected by the plan. App Execution Aliases have no
//! ordinary file target for canonicalize, but the alias itself has a Windows file ID.
use std::path::{Path, PathBuf};

use crate::{CliUpdateMethod, HostEnv};
use serde::Serialize;

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Manager {
    File(#[serde(serialize_with = "crate::identity::serialize_native_path")] PathBuf),
    #[cfg(windows)]
    AppAlias {
        #[serde(serialize_with = "crate::identity::serialize_native_path")]
        path: PathBuf,
        volume: u64,
        file: u64,
        written: u64,
    },
}

impl Manager {
    pub(super) fn path(&self) -> &Path {
        match self {
            Self::File(path) => path,
            #[cfg(windows)]
            Self::AppAlias { path, .. } => path,
        }
    }
}

pub(super) fn identify(path: &Path, method: CliUpdateMethod, host: &HostEnv) -> Option<Manager> {
    if let Ok(resolved) = path.canonicalize() {
        return Some(Manager::File(resolved));
    }
    #[cfg(windows)]
    if method == CliUpdateMethod::Winget {
        let local = host.var_os("LOCALAPPDATA")?;
        let expected = Path::new(local).join("Microsoft/WindowsApps/winget.exe");
        if path.file_name()? == expected.file_name()?
            && path.parent()?.canonicalize().ok()? == expected.parent()?.canonicalize().ok()?
        {
            return alias(path);
        }
    }
    #[cfg(not(windows))]
    let _ = (method, host);
    None
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn alias(path: &Path) -> Option<Manager> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FileAttributeTagInfo,
            GetFileInformationByHandleEx,
        },
        System::SystemServices::IO_REPARSE_TAG_APPEXECLINK,
    };
    let handle = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let mut tag = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: the borrowed handle outlives the call and the buffer matches the requested info class.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(handle.as_raw_handle()),
            FileAttributeTagInfo,
            (&raw mut tag).cast(),
            std::mem::size_of_val(&tag) as u32,
        )
        .ok()?;
    }
    if tag.ReparseTag != IO_REPARSE_TAG_APPEXECLINK {
        return None;
    }
    let info = winapi_util::file::information(&handle).ok()?;
    Some(Manager::AppAlias {
        path: path.to_owned(),
        volume: info.volume_serial_number(),
        file: info.file_index(),
        written: info.last_write_time()?,
    })
}

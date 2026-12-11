use crate::HostEnv;
use std::{collections::BTreeMap, io, path::PathBuf};

pub(crate) fn command_environment<'a>(
    command: &mut tokio::process::Command,
    environment: impl IntoIterator<Item = (&'a std::ffi::OsStr, &'a std::ffi::OsStr)>,
    path: &std::ffi::OsStr,
    home: Option<&std::path::Path>,
) {
    command.env_clear().envs(environment).env("PATH", path);
    if let Some(home) = home {
        command
            .env("HOME", home)
            .env("USERPROFILE", home)
            .current_dir(home);
    }
}
pub fn host_env_from_process() -> io::Result<HostEnv> {
    let home = std::env::home_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the home directory is unknown"))?;
    Ok(HostEnv {
        home,
        vars: env_vars(std::env::vars_os(), cfg!(windows)),
    })
}

/// Windows matches environment names without regard to case and keeps whatever case set them
/// (`Path` is common), so there the names are uppercased for `HostEnv::var("PATH")` to find them.
fn env_vars(
    vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    ignore_case: bool,
) -> BTreeMap<std::ffi::OsString, std::ffi::OsString> {
    vars.map(|(name, value)| {
        let name = if ignore_case {
            name.to_str()
                .map(|name| name.to_ascii_uppercase().into())
                .unwrap_or(name)
        } else {
            name
        };
        (name, value)
    })
    .collect()
}

pub fn config_path(host: &HostEnv, variable: &str, default: &str) -> PathBuf {
    host.var_os(variable)
        .map_or_else(|| host.home.join(default), PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_windows_folds_environment_names() {
        for (windows, key) in [(true, "PATH"), (false, "Path")] {
            let vars = env_vars([("Path".into(), "tools".into())].into_iter(), windows);
            assert_eq!(vars[std::ffi::OsStr::new(key)], "tools");
        }
    }
}

#[cfg(all(test, unix))]
mod native_environment_tests {
    use super::*;
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    #[test]
    fn native_names_and_values_are_preserved_without_lossy_conversion() {
        let key = OsString::from_vec(vec![b'X', 255]);
        let value = OsString::from_vec(vec![254]);
        let vars = env_vars([(key.clone(), value.clone())].into_iter(), false);
        assert_eq!(vars.get(&key), Some(&value));
    }
}

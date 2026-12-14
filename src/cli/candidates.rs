//! Enumerate possible launchers without changing normal selection or running any candidate.
use super::{launcher_names, native_npm_entry, orphaned_npm_shim};
use crate::{CandidateSource, HostEnv, Target};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
};

/// Search evidence only. A directory match does not identify the owner of an installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidatePath {
    pub executable: PathBuf,
    /// Directory to put first for a new discovery. Windows npm entries may be nested below it.
    pub search_dir: Option<PathBuf>,
    pub sources: Vec<CandidateSource>,
}

type Location = (PathBuf, CandidateSource);

pub(super) fn locations(host: &HostEnv) -> Vec<Location> {
    use CandidateSource as S;
    let mut dirs: Vec<_> = std::env::split_paths(host.var_os("PATH").unwrap_or_default())
        .map(|path| (path, S::Path))
        .collect();
    dirs.extend([
        (host.home.join(".local/bin"), S::LocalBin),
        (host.home.join(".claude/local"), S::ClaudeLocal),
        (host.home.join(".volta/bin"), S::Volta),
        (host.home.join(".bun/bin"), S::Bun),
        (host.home.join("AppData/Roaming/npm"), S::WindowsNpm),
        (PathBuf::from("/opt/homebrew/bin"), S::System),
        (PathBuf::from("/usr/local/bin"), S::System),
        (PathBuf::from("/usr/bin"), S::System),
        (PathBuf::from("/bin"), S::System),
    ]);
    if let Ok(versions) = std::fs::read_dir(host.home.join(".nvm/versions/node")) {
        let mut versions: Vec<_> = versions
            .flatten()
            .map(|v| {
                let version = v
                    .file_name()
                    .to_str()
                    .and_then(|name| crate::Version::parse(name.trim_start_matches('v')).ok());
                (version, v.path().join("bin"))
            })
            .collect();
        versions.sort_unstable_by(|a, b| b.cmp(a));
        dirs.extend(versions.into_iter().map(|(_, path)| (path, S::Nvm)));
    }
    dirs
}

// Accept only literal absolute prefixes or ~/ relative to the supplied home.
// Never evaluate configuration, interpolate secrets or include file contents in diagnostics.
fn npmrc_prefix(home: &Path) -> Option<PathBuf> {
    const LIMIT: u64 = 64 * 1024;
    let path = home.join(".npmrc");
    if !path.is_file() {
        return None;
    }
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NONBLOCK.bits());
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    if file.take(LIMIT + 1).read_to_string(&mut text).ok()? as u64 > LIMIT {
        return None;
    }
    let value = text.lines().rev().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("prefix")
            .then(|| value.trim())
    })?;
    let value = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(value);
    if value.contains(['$', '`', '#', ';', '\0', '"']) {
        return None;
    }
    let prefix = match value.strip_prefix("~/") {
        Some(relative) if !Path::new(relative).is_absolute() => home.join(relative),
        _ => PathBuf::from(value),
    };
    prefix.is_absolute().then_some(prefix)
}

fn extended_locations(host: &HostEnv) -> Vec<Location> {
    use CandidateSource as S;
    let mut dirs = locations(host);
    if let Some(path) = host.var_os("PNPM_HOME") {
        dirs.push((path.into(), S::Pnpm));
    }
    if cfg!(target_os = "macos") {
        dirs.push((host.home.join("Library/pnpm"), S::Pnpm));
    }
    let npm_bin = |prefix: PathBuf| {
        if cfg!(windows) {
            prefix
        } else {
            prefix.join("bin")
        }
    };
    dirs.push((npm_bin(host.home.join(".npm-global")), S::NpmGlobal));
    if let Some(path) = host
        .var_os("npm_config_prefix")
        .or_else(|| host.var_os("NPM_CONFIG_PREFIX"))
    {
        dirs.push((npm_bin(path.into()), S::NpmPrefix));
    }
    if let Some(prefix) = npmrc_prefix(&host.home) {
        dirs.push((npm_bin(prefix), S::Npmrc));
    }
    dirs
}

/// Ordered potential installations, including broken launchers. Explicit overrides are exclusive,
/// even when invalid. Search roots beyond the normal PATH and built-ins are opt-in here only.
pub fn candidate_paths(host: &HostEnv, target: Target<'_>) -> Vec<CandidatePath> {
    checked_paths(host, target, &|| Ok(())).expect("infallible inventory callback")
}

pub(crate) fn checked_paths(
    host: &HostEnv,
    target: Target<'_>,
    check: &dyn Fn() -> Result<(), crate::Error>,
) -> Result<Vec<CandidatePath>, crate::Error> {
    let cli = &target.cli;
    if let Some(pin) = host.var_os(cli.override_variable) {
        return Ok(vec![CandidatePath {
            executable: pin.into(),
            search_dir: None,
            sources: vec![CandidateSource::Override],
        }]);
    }
    let mut paths: Vec<CandidatePath> = Vec::new();
    let mut indices = HashMap::new();
    let mut add = |path: PathBuf, dir: &Path, source: CandidateSource| {
        let index = *indices.entry(path.clone()).or_insert_with(|| {
            paths.push(CandidatePath {
                executable: path,
                search_dir: Some(dir.to_owned()),
                sources: vec![],
            });
            paths.len() - 1
        });
        if !paths[index].sources.contains(&source) {
            paths[index].sources.push(source);
        }
    };
    let names = launcher_names(cli);
    let locations = extended_locations(host).into_iter();
    #[cfg(target_os = "macos")]
    let locations = locations.chain(
        crate::app_bundle::directories(host, target, check)?
            .into_iter()
            .map(|dir| (dir, CandidateSource::Path)),
    );
    for (dir, source) in locations {
        check()?;
        if !dir.is_absolute() || std::env::join_paths([&dir]).is_err() {
            continue;
        }
        for name in &names {
            let path = dir.join(name);
            if path.is_file() || path.is_symlink() {
                add(path, &dir, source.clone());
            }
        }
        if cfg!(windows)
            && let Some(path) = native_npm_entry(&dir, cli).or_else(|| orphaned_npm_shim(&dir, cli))
        {
            add(path, &dir, source);
        }
    }
    if let Some(path) = target
        .recipe
        .and_then(|r| r.standalone)
        .and_then(|s| s.launcher_path(host))
        && path.is_absolute()
        && (path.is_file() || path.is_symlink())
        && let Some(dir) = path.parent()
    {
        add(path.clone(), dir, CandidateSource::Standalone);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CandidateSource as S, providers::CODEX};
    use std::fs;

    #[test]
    fn extra_prefixes_are_opt_in_and_never_override_a_pin() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let mut host = HostEnv {
            home: home.into(),
            ..Default::default()
        };
        let bin = |dir: &str| {
            if cfg!(windows) {
                home.join(dir)
            } else {
                home.join(dir).join("bin")
            }
        };
        let pnpm = home.join("pnpm");
        let name = super::super::executable_name("codex");
        let paths = [
            pnpm.clone(),
            bin(".npm-global"),
            bin("private path"),
            bin("from-env"),
        ];
        for dir in &paths {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(&name), "diagnostic only").unwrap();
        }
        host.vars.insert("PNPM_HOME".into(), pnpm.clone().into());
        host.vars
            .insert("NPM_CONFIG_PREFIX".into(), home.join("from-env").into());
        fs::write(
            home.join(".npmrc"),
            "//example.invalid/:_authToken=private-marker\nprefix = ~/private path\n",
        )
        .unwrap();
        let normal = super::super::search_dirs(&host);
        assert!(paths.iter().all(|p| !normal.contains(p)));
        let candidates = candidate_paths(&host, CODEX);
        for (dir, source) in paths
            .iter()
            .zip([S::Pnpm, S::NpmGlobal, S::Npmrc, S::NpmPrefix])
        {
            assert!(
                candidates
                    .iter()
                    .any(|c| c.search_dir.as_ref() == Some(dir) && c.sources.contains(&source))
            );
        }
        assert!(!format!("{candidates:?}").contains("private-marker"));
        host.vars
            .insert("PATH".into(), std::env::join_paths([&pnpm, &pnpm]).unwrap());
        let candidates = candidate_paths(&host, CODEX);
        assert_eq!(candidates[0].sources, vec![S::Path, S::Pnpm]);
        assert_eq!(
            candidates
                .iter()
                .filter(|c| c.executable == pnpm.join(&name))
                .count(),
            1
        );
        host.vars.insert(
            CODEX.cli.override_variable.into(),
            home.join("absent").into(),
        );
        let pinned = candidate_paths(&host, CODEX);
        assert_eq!(pinned.len(), 1);
        assert_eq!(pinned[0].sources, vec![S::Override]);
    }

    #[test]
    fn ignores_dynamic_and_oversized_npm_configuration() {
        let temp = tempfile::tempdir().unwrap();
        for value in [
            "relative",
            "~/${TOKEN}",
            "~/$(echo hidden)",
            "~/`pwd`",
            &"x".repeat(65536),
        ] {
            std::fs::write(temp.path().join(".npmrc"), format!("prefix={value}")).unwrap();
            assert!(npmrc_prefix(temp.path()).is_none());
        }
    }

    #[test]
    fn nvm_releases_sort_by_version() {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            ..Default::default()
        };
        let versions = host.home.join(".nvm/versions/node");
        for v in ["v9.11.0", "v22.2.0", "v22.10.0"] {
            fs::create_dir_all(versions.join(v).join("bin")).unwrap();
        }
        let dirs = locations(&host)
            .into_iter()
            .filter(|(_, s)| *s == S::Nvm)
            .map(|(dir, _)| dir)
            .collect::<Vec<_>>();
        assert_eq!(dirs[0], versions.join("v22.10.0/bin"));
        assert_eq!(dirs[2], versions.join("v9.11.0/bin"));
    }
}

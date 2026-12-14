//! Only inspect the two known Desktop download layouts. Sessions and VMs are private.
use super::{DesktopDiagnostic, Evidence, Stage, Verifier, failure};
use crate::{
    ApplicationMaintenance, ClaudeDesktop, ClaudeLayout, ClaudePublisher, DesktopEntry,
    DesktopEntryKind, HostEnv,
};
use core_foundation::{
    base::{CFType, TCFType},
    data::CFData,
    dictionary::CFDictionary,
    propertylist::{CFPropertyList, create_with_data},
    string::CFString,
};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const ROOT: &str = "Library/Application Support/Claude";
const FIXED: &str = "claude-code-fixed";
const DOWNLOADS: &str = "claude-code";
const CLI: &str = "claude.app/Contents/MacOS/claude";
const ID: &str = "com.anthropic.claude-code";

type Check<'a> = &'a dyn Fn() -> Result<(), crate::Error>;

fn children(parent: &Path, check: Check<'_>) -> Result<Vec<PathBuf>, crate::Error> {
    check()?;
    let mut result = vec![];
    if !parent.is_symlink()
        && let Ok(entries) = fs::read_dir(parent)
    {
        for entry in entries {
            check()?;
            if let Ok(e) = entry
                && !e.file_name().as_encoded_bytes().starts_with(b".")
                && e.file_type().is_ok_and(|t| t.is_dir())
            {
                result.push(e.path());
            }
        }
    }
    Ok(result)
}

// CF handles binary and XML plists. Check dynamic types before accessing any strings.
fn declared_version(path: &Path) -> Option<semver::Version> {
    const LIMIT: u64 = 256 * 1024;
    let flags = nix::fcntl::OFlag::O_NOFOLLOW | nix::fcntl::OFlag::O_NONBLOCK;
    let file = fs::File::options()
        .read(true)
        .custom_flags(flags.bits())
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > LIMIT {
        return None;
    }
    let (value, _) = create_with_data(CFData::from_buffer(&data), 0).ok()?;
    // SAFETY: create_with_data returns a retained property list on success.
    let dict =
        unsafe { CFPropertyList::wrap_under_create_rule(value) }.downcast::<CFDictionary>()?;
    let string = |key: &str| {
        let key = CFString::new(key);
        let value = dict.find(key.as_CFTypeRef())?;
        // SAFETY: the immutable plist owns its CF values throughout this lookup.
        unsafe { CFType::wrap_under_get_rule(*value) }
            .downcast::<CFString>()
            .map(|s| s.to_string())
    };
    if string("CFBundleIdentifier")? != ID {
        return None;
    }
    let version = string("CFBundleShortVersionString")?
        .parse::<semver::Version>()
        .ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

fn layout(root: &Path, cli: &Path) -> Option<ClaudeLayout> {
    let directory = cli.ancestors().nth(4)?;
    let mut slots = directory.strip_prefix(root).ok()?.iter();
    let layout = match slots.next()?.to_str()? {
        FIXED => ClaudeLayout::Fixed,
        DOWNLOADS => ClaudeLayout::Download,
        _ => return None,
    };
    let expected = if layout == ClaudeLayout::Fixed { 1 } else { 2 };
    if slots.clone().count() != expected
        || slots.any(|name| name.as_encoded_bytes().starts_with(b"."))
        || cli != directory.join(CLI)
        || !crate::cli::runnable(cli)
        || cli.canonicalize().ok()? != cli
    {
        return None;
    }
    Some(layout)
}

fn metadata(root: &Path, cli: &Path) -> Result<ClaudeDesktop, DesktopDiagnostic> {
    let layout = layout(root, cli).ok_or_else(|| failure(Stage::PathValidation))?;
    let contents = cli
        .ancestors()
        .nth(2)
        .ok_or_else(|| failure(Stage::PathValidation))?;
    let declared_version =
        declared_version(&contents.join("Info.plist")).ok_or_else(|| failure(Stage::Metadata))?;
    Ok(ClaudeDesktop {
        layout,
        publisher: None,
        declared_version,
    })
}

pub(super) fn directories(host: &HostEnv, check: Check<'_>) -> Result<Vec<PathBuf>, crate::Error> {
    let Ok(home) = host.home.canonicalize() else {
        return Ok(vec![]);
    };
    let root = home.join(ROOT);
    if root.canonicalize().ok().as_ref() != Some(&root) {
        return Ok(vec![]);
    }
    let mut result = vec![];
    for group in [FIXED, DOWNLOADS] {
        let mut slots = children(&root.join(group), check)?;
        if group == DOWNLOADS {
            let versions = std::mem::take(&mut slots);
            for version in versions {
                slots.extend(children(&version, check)?);
            }
        }
        let mut entries = vec![];
        for slot in slots {
            check()?;
            let cli = slot.join(CLI);
            if let Ok(info) = metadata(&root, &cli)
                && let Some(parent) = cli.parent()
            {
                entries.push((info.declared_version, parent.to_owned()));
            }
        }
        check()?;
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        result.extend(entries.into_iter().map(|(_, path)| path));
    }
    check()?;
    Ok(result)
}

// Check both spellings before grouping aliases. A case-insensitive volume can expose
// the same directory under multiple spellings. Compare filesystem identity there.
pub(crate) fn managed(host: &HostEnv, path: &Path) -> bool {
    let root = host.home.join(ROOT);
    [FIXED, DOWNLOADS]
        .iter()
        .any(|tree| under(path, &root.join(tree)))
}

fn under(path: &Path, root: &Path) -> bool {
    if path.starts_with(root) {
        return true;
    }
    let Ok(base) = root.symlink_metadata() else {
        return false;
    };
    path.ancestors().any(|p| {
        p.symlink_metadata()
            .is_ok_and(|m| (m.dev(), m.ino()) == (base.dev(), base.ino()))
    })
}

pub(super) fn evidence(
    host: &HostEnv,
    path: &Path,
    real: &Path,
    verifier: &mut Verifier,
) -> Evidence {
    evaluate(host, path, real, |p, team, id| {
        verifier.publisher(p, team, id)
    })
}

fn evaluate(
    host: &HostEnv,
    path: &Path,
    real: &Path,
    verify: impl FnOnce(&Path, &'static str, &'static str) -> Result<(), DesktopDiagnostic>,
) -> Evidence {
    if !managed(host, path) && !managed(host, real) {
        return Evidence::default();
    }
    let read_info = || {
        host.home
            .canonicalize()
            .map_err(|_| failure(Stage::PathValidation))
            .and_then(|home| metadata(&home.join(ROOT), real))
    };
    let info = read_info();
    let mut desktop = DesktopEntry {
        diagnostic: info.as_ref().err().copied(),
        kind: DesktopEntryKind::Native,
        publisher: None,
        maintenance: None,
        claude_desktop: info.ok(),
    };
    if let Some(slot) = desktop.claude_desktop.as_mut() {
        match verify(real, "Q6L2SF6YDW", ID) {
            Err(reason) => desktop.diagnostic = Some(reason),
            Ok(()) if read_info().as_ref() == Ok(slot) => {
                slot.publisher = Some(ClaudePublisher::Anthropic);
                desktop.maintenance = Some(ApplicationMaintenance::ParentApplication);
            }
            Ok(()) => desktop.diagnostic = Some(failure(Stage::Identity)),
        }
    }
    Evidence {
        codex_layout: None,
        desktop: Some(desktop),
        owner: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn fixture(root: &Path, slot: &str, version: &str, identifier: &str) -> PathBuf {
        let contents = root.join(slot).join("claude.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
            ),
        )
        .unwrap();
        let cli = contents.join("MacOS/claude");
        fs::write(&cli, "#!/bin/sh\necho ran > \"$HOME/ran\"\n").unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        cli
    }

    #[test]
    fn fixed_first_then_numeric_versions_with_stable_ties_and_scoped_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: dir.path().canonicalize().unwrap(),
            ..Default::default()
        };
        let root = host.home.join(ROOT);
        let a = fixture(&root, "claude-code-fixed/a", "2.1.1", ID);
        let b = fixture(&root, "claude-code-fixed/b", "2.1.2", ID);
        let c = fixture(&root, "claude-code/old/build", "2.1.9", ID);
        let d = fixture(&root, "claude-code/new/b", "2.1.10", ID);
        let e = fixture(&root, "claude-code/new/a", "2.1.10", ID);
        fixture(&root, "claude-code-fixed/bad", "2.1.50", "other");
        fixture(&root, "claude-code-fixed/.hidden", "2.1.50", ID);
        fixture(&root, "claude-code-fixed/broken", "not-semver", ID);
        fixture(&root, "sessions/unrelated", "2.9.0", ID);
        symlink(root.join("sessions"), root.join("claude-code/link")).unwrap();
        assert_eq!(
            directories(&host, &|| Ok(())).unwrap(),
            [&b, &a, &e, &d, &c].map(|p| p.parent().unwrap())
        );
        let result = evaluate(&host, &a, &a, |path, team, identifier| {
            assert_eq!(path, a);
            assert_eq!(
                (team, identifier),
                ("Q6L2SF6YDW", "com.anthropic.claude-code")
            );
            Ok(())
        });
        let failure = DesktopDiagnostic {
            os_status: Some(-67061),
            ..failure(Stage::SignatureValidation)
        };
        let refused = evaluate(&host, &a, &a, |_, _, _| Err(failure));
        assert!(refused.rejected());
        let desktop = refused.desktop.unwrap();
        assert_eq!(desktop.diagnostic, Some(failure));
        assert!(desktop.maintenance.is_none());
        assert!(desktop.claude_desktop.unwrap().publisher.is_none());
        assert!(!result.rejected());
        let json = serde_json::to_value(&result.desktop).unwrap();
        assert!(json["publisher"].is_null());
        assert_eq!(json["claude_desktop"]["publisher"], "anthropic");
        let entry = result.desktop.unwrap();
        assert_eq!(
            entry.claude_desktop.unwrap().publisher,
            Some(ClaudePublisher::Anthropic)
        );
        assert_eq!(
            entry.maintenance,
            Some(ApplicationMaintenance::ParentApplication)
        );
        assert!(result.owner.is_none());
        fs::remove_dir_all(root.join(FIXED)).unwrap();
        assert_eq!(
            directories(&host, &|| Ok(())).unwrap()[0],
            e.parent().unwrap()
        );
    }

    #[test]
    fn check_between_slots_and_leave_unrelated_tools_alone() {
        let dir = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: dir.path().canonicalize().unwrap(),
            ..Default::default()
        };
        let root = host.home.join(ROOT);
        let tools = root.join("tools");
        fs::create_dir_all(&tools).unwrap();
        let standalone = tools.join("claude");
        fs::write(&standalone, b"ordinary").unwrap();
        let alias = tools.join("alias");
        symlink(&standalone, &alias).unwrap();
        assert!(!super::super::blocked_link(&host, &alias));
        assert!(
            evaluate(&host, &alias, &standalone, |_, _, _| unreachable!())
                .desktop
                .is_none()
        );
        fixture(&root, "claude-code-fixed/a", "2.1.1", ID);
        fixture(&root, "claude-code-fixed/b", "2.1.2", ID);
        let calls = std::cell::Cell::new(0);
        let result = directories(&host, &|| {
            calls.set(calls.get() + 1);
            if calls.get() == 5 {
                Err(crate::Error::Busy)
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(crate::Error::Busy)));
        assert_eq!(calls.get(), 5);
    }

    #[test]
    fn an_escaping_slot_does_not_suppress_a_standalone_copy() {
        let dir = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: dir.path().canonicalize().unwrap(),
            ..Default::default()
        };
        let root = host.home.join(ROOT);
        let cli = fixture(&root, "claude-code-fixed/a", "2.1.10", ID);
        let standalone = host.home.join("claude");
        fs::rename(&cli, &standalone).unwrap();
        symlink(&standalone, &cli).unwrap();
        let alias = host.home.join("via-slot");
        symlink(&cli, &alias).unwrap();
        assert!(directories(&host, &|| Ok(())).unwrap().is_empty());
        assert!(super::super::blocked_link(&host, &alias));
        assert!(!super::super::blocked_link(&host, &standalone));
    }

    #[test]
    fn custom_adapter_and_invalid_slots_still_require_managed_verification() {
        let dir = tempfile::tempdir().unwrap();
        let mut host = HostEnv {
            home: dir.path().canonicalize().unwrap(),
            ..Default::default()
        };
        let root = host.home.join(ROOT);
        let cli = fixture(&root, "claude-code-fixed/a", "2.1.1", ID);
        let mut target = crate::providers::CLAUDE_CODE;
        target.cli.override_variable = "CUSTOM_CLAUDE";
        assert!(
            crate::cli::candidate_paths(&host, target)
                .iter()
                .any(|p| p.executable == cli)
        );
        let mut codex = crate::providers::CODEX;
        codex.name = target.name;
        assert!(
            super::super::directories(&host, codex, &|| Ok(()))
                .unwrap()
                .iter()
                .any(|d| d.ends_with("Codex.app/Contents/Resources"))
        );
        target.cli.program = "custom";
        target.name = "Voice custom provider";
        let invalid = root.join("claude-code-fixed/a/claude");
        fs::copy(&cli, &invalid).unwrap();
        let alias = host.home.join("claude");
        symlink(&invalid, &alias).unwrap();
        assert_eq!(
            metadata(&root, &invalid).unwrap_err().stage,
            Stage::PathValidation
        );
        let malformed = fixture(&root, "claude-code-fixed/c", "invalid", ID);
        assert_eq!(
            metadata(&root, &malformed).unwrap_err().stage,
            Stage::Metadata
        );
        for path in [cli, invalid, alias, malformed] {
            host.vars
                .insert(target.cli.override_variable.into(), path.into());
            assert!(crate::inspect(&host, target).is_err());
            let plan = crate::plan_update(&host, target);
            assert!(plan.desktop.is_some());
            assert!(plan.installation.plan.commands.is_empty());
            assert!(plan.target_key.is_none());
        }
        assert!(!host.home.join("ran").exists());
    }

    #[test]
    fn unsigned_downloads_are_visible_but_never_probed_or_upgraded_through_aliases() {
        let dir = tempfile::tempdir().unwrap();
        let mut host = HostEnv {
            home: dir.path().canonicalize().unwrap(),
            ..Default::default()
        };
        let cli = fixture(
            &host.home.join(ROOT),
            "claude-code/2.1.10/hash",
            "2.1.10",
            ID,
        );
        let alias = host.home.join("claude");
        symlink(&cli, &alias).unwrap();
        let target = crate::providers::CLAUDE_CODE;
        host.vars
            .insert(target.cli.override_variable.into(), alias.into());
        let plan = crate::plan_update(&host, target);
        assert!(plan.application_owner.is_none() && plan.target_key.is_none());
        assert!(plan.installation.plan.commands.is_empty() && !plan.installation.plan.automatic);
        let desktop = plan.desktop.unwrap();
        assert!(desktop.publisher.is_none() && desktop.maintenance.is_none());
        let info = desktop.claude_desktop.unwrap();
        assert_eq!(info.layout, ClaudeLayout::Download);
        assert_eq!(info.declared_version.to_string(), "2.1.10");
        let client = crate::MaintenanceClient::new(host.clone());
        let result = client.discover(target, &Default::default(), true).unwrap();
        assert_eq!(result.candidates.len(), 1);
        assert!(matches!(
            result.candidates[0].probe,
            crate::CandidateProbe::Unavailable
        ));
        assert!(crate::inspect(&host, target).is_err());
        assert!(!host.home.join("ran").exists());
    }
}

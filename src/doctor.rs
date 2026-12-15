//! Interpret local launch evidence without authorizing, installing or signing in.
use crate::{
    CandidateProbe, CliUpdateMethod, DesktopEntry, DoctorFinding, DoctorLauncher, DoctorReport,
    Error, FindingCode, FindingSeverity, HostEnv, LaunchInfo, Target, Version, discovery, launch,
    operation::Control,
};
use std::path::Path;

/// Signal-aware CLI entry point. Embedded callers should use MaintenanceClient::doctor.
pub fn doctor_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    probe: bool,
) -> Result<DoctorReport, Error> {
    crate::interrupt::scope(probe, || {
        collect(host, target, probe, true, &Control::detached())
    })
}

fn display_path(home: &Path, path: &Path) -> String {
    if home.is_absolute()
        && let Ok(relative) = path.strip_prefix(home)
    {
        return Path::new("~").join(relative).to_string_lossy().into_owned();
    }
    path.to_string_lossy().into_owned()
}

// Restrict hints to native layouts already recognized by launch resolution.
// Do not interpret arbitrary directory names, app versions or npm package names.
fn release_hint(target: Target<'_>, launch: &LaunchInfo) -> Option<Version> {
    if launch.method != Some(CliUpdateMethod::Native) || launch.problem.is_some() {
        return None;
    }
    let resolved = launch.resolved.as_deref()?;
    let recipe = target.recipe?;
    if recipe.native.is_some() {
        return Version::parse(resolved.file_name()?.to_str()?).ok();
    }
    recipe.standalone?;
    let parent = resolved.parent()?;
    let release = if parent.ends_with("bin") {
        parent.parent()?
    } else {
        parent
    };
    if !release.parent()?.ends_with("releases") {
        return None;
    }
    let name = release.file_name()?.to_str()?;
    let suffixes = [
        "-aarch64-apple-darwin",
        "-x86_64-apple-darwin",
        "-x86_64-pc-windows-msvc",
        "-aarch64-pc-windows-msvc",
    ];
    let version = suffixes
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    let parsed = Version::parse(version).ok()?;
    // An unfamiliar platform suffix could parse as a pre-release identifier.
    (version != name || parsed.pre.is_empty()).then_some(parsed)
}

fn claude_owner(entry: &DesktopEntry) -> Option<String> {
    entry.maintenance.as_ref()?;
    entry.claude_desktop.as_ref()?.publisher?;
    Some("Claude Desktop".into())
}

pub(crate) fn collect(
    host: &HostEnv,
    target: Target<'_>,
    probe: bool,
    interruptible: bool,
    control: &Control,
) -> Result<DoctorReport, Error> {
    control.check()?;
    let selection = launch::resolve(host, target, None)?;
    let inventory = discovery::collect(host, target, probe, interruptible, control)?;
    let install = crate::plan(host, target);
    if launch::resolve(host, target, None)? != selection
        || (selection.problem.is_none() && install.executable != selection.executable)
    {
        return Err(Error::TargetChanged);
    }
    control.check()?;
    let mut report = DoctorReport {
        provider: target.name.to_owned(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        probed: probe,
        selection_problem: selection.problem,
        automatic_update: selection.problem.is_none() && install.plan.automatic,
        manual_reason: install.plan.reason,
        launchers: Vec::new(),
        findings: Vec::new(),
    };
    let dirs: Vec<_> = host
        .var_os("PATH")
        .into_iter()
        .flat_map(std::env::split_paths)
        .collect();
    for candidate in inventory.candidates {
        use FindingCode::*;
        use FindingSeverity::*;
        let index = Some(report.launchers.len() as u32);
        let mut note = |code, severity| {
            report.findings.push(DoctorFinding {
                code,
                severity,
                launcher: index,
            })
        };
        let launch = candidate.launch;
        // An alias was not probed independently. Never transfer version evidence to it.
        let selected = selection.problem.is_none()
            && selection.executable.is_some()
            && selection.executable == launch.executable
            && selection.resolved == launch.resolved
            && selection.node == launch.node
            && launch.problem.is_none();
        if launch.problem.is_some() {
            note(LaunchProblem, Error);
        }
        if candidate.requires_pin {
            note(RequiresPin, Info);
        }
        let owner = candidate
            .application_owner
            .as_ref()
            .map(|app| app.name.clone())
            .or_else(|| candidate.desktop.as_ref().and_then(claude_owner));
        if owner.is_some() {
            note(AppManaged, Info);
        } else if candidate.desktop.is_some() {
            note(DesktopUnverified, Warning);
        }
        let on_path = launch
            .executable
            .iter()
            .chain(&candidate.aliases)
            .any(|p| p.parent().is_some_and(|d| dirs.iter().any(|dir| dir == d)));
        let version = match candidate.probe {
            CandidateProbe::Ok { version } => Some(version),
            CandidateProbe::Failed { .. } => {
                note(ProbeFailed, Warning);
                None
            }
            CandidateProbe::Unavailable if launch.problem.is_none() => {
                note(ProbeUnavailable, Warning);
                None
            }
            _ => None,
        };
        report.launchers.push(DoctorLauncher {
            path: launch
                .executable
                .as_deref()
                .map(|p| display_path(&host.home, p))
                .unwrap_or_default(),
            selected,
            inferred_version: if version.is_none() {
                release_hint(target, &launch)
            } else {
                None
            },
            version,
            desktop: candidate.desktop,
            aliases: candidate
                .aliases
                .iter()
                .map(|p| display_path(&host.home, p))
                .collect(),
            on_path: Some(on_path),
            owner_path: candidate
                .application_owner
                .map(|app| display_path(&host.home, &app.bundle_path)),
            method: launch.method,
            problem: launch.problem,
            owner,
        });
    }
    summarize(&mut report);
    Ok(report)
}

fn summarize(report: &mut DoctorReport) {
    use FindingCode::*;
    use FindingSeverity::*;
    let mut note = |code, severity| {
        report.findings.push(DoctorFinding {
            code,
            severity,
            launcher: None,
        })
    };
    let rows = &report.launchers;
    let selected = rows.iter().find(|row| row.selected);
    if rows.is_empty() {
        note(NoLaunchers, Error);
    } else if selected.is_none() {
        note(NoSelection, Warning);
    }
    if rows.len() > 1 {
        note(MultipleLaunchers, Info);
    }
    let mut versions = rows.iter().filter_map(|row| row.version.as_ref());
    if let Some(first) = versions.next()
        && versions.any(|v| !v.cmp_precedence(first).is_eq())
    {
        note(DifferentVersions, Info);
        // A bundled CLI and a standalone installation have separate update channels.
        let independent = |r: &&DoctorLauncher| r.owner.is_none() && r.desktop.is_none();
        if let Some(current) = selected
            .filter(independent)
            .and_then(|s| s.version.as_ref())
            && rows
                .iter()
                .filter(independent)
                .filter_map(|r| r.version.as_ref())
                .any(|v| {
                    (v.pre.is_empty() || !current.pre.is_empty())
                        && v.cmp_precedence(current).is_gt()
                })
        {
            note(OlderSelectedVersion, Warning);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{MaintenanceClient, OperationOptions};
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn native_hints_require_a_known_layout_and_method() {
        let mut launch = LaunchInfo {
            executable: Some("/bin/fixture".into()),
            resolved: Some("/versions/2.1.332".into()),
            node: None,
            method: Some(CliUpdateMethod::Native),
            path_prepend: vec![],
            problem: None,
        };
        let claude = crate::providers::CLAUDE_CODE;
        let codex = crate::providers::CODEX;
        assert_eq!(release_hint(claude, &launch), Some(Version::new(2, 1, 332)));
        assert_eq!(release_hint(codex, &launch), None);
        launch.resolved = Some("/versions/latest".into());
        assert_eq!(release_hint(claude, &launch), None);
        for (name, version) in [
            ("0.177.3-aarch64-apple-darwin", Some("0.177.3")),
            (
                "0.178.0-alpha.5-x86_64-pc-windows-msvc",
                Some("0.178.0-alpha.5"),
            ),
            ("0.5.0-custom", None),
            ("latest", None),
        ] {
            launch.resolved = Some(format!("/releases/{name}/bin/codex").into());
            assert_eq!(
                release_hint(codex, &launch),
                version.map(|v| Version::parse(v).unwrap())
            );
        }
        launch.method = Some(CliUpdateMethod::Npm);
        launch.resolved = Some("/versions/2.1.332".into());
        assert_eq!(release_hint(claude, &launch), None);
    }

    #[test]
    fn desktop_metadata_never_establishes_ownership_or_an_upgrade_by_itself() {
        let mut desktop = DesktopEntry {
            kind: crate::DesktopEntryKind::Native,
            publisher: None,
            maintenance: None,
            diagnostic: None,
            claude_desktop: Some(crate::ClaudeDesktop {
                layout: crate::ClaudeLayout::Fixed,
                publisher: None,
                declared_version: Version::new(2, 1, 345),
            }),
        };
        assert_eq!(claude_owner(&desktop), None);
        desktop.maintenance = Some(crate::ApplicationMaintenance::ParentApplication);
        assert_eq!(claude_owner(&desktop), None);
        desktop.claude_desktop.as_mut().unwrap().publisher =
            Some(crate::ClaudePublisher::Anthropic);
        assert_eq!(claude_owner(&desktop).as_deref(), Some("Claude Desktop"));
        let mut report: DoctorReport = serde_json::from_value(serde_json::json!({
            "provider":"Claude Code","os":"macos","arch":"aarch64","probed":true,
            "automatic_update":true,"findings":[],
            "launchers":[
                {"path":"~/bin/claude","selected":true,"version":"2.1.332","method":"native"},
                {"path":"~/app/claude","selected":false,"version":"2.1.345","desktop":desktop,"owner":"Claude Desktop"}
            ]
        })).unwrap();
        summarize(&mut report);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.code == FindingCode::DifferentVersions)
        );
        assert!(
            report
                .findings
                .iter()
                .all(|f| f.severity == FindingSeverity::Info)
        );
        report.launchers[1].owner = None;
        report.launchers[1].desktop = None;
        report.launchers[1].version = Some(Version::parse("2.2.0-alpha.5").unwrap());
        report.findings.clear();
        summarize(&mut report);
        assert!(
            report
                .findings
                .iter()
                .all(|f| f.severity == FindingSeverity::Info)
        );
    }

    #[test]
    fn selection_uses_search_order_and_version_precedence_not_inventory_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut target = crate::providers::CODEX;
        target.cli.program = "fixture-doctor-test";
        let mut host = HostEnv {
            home: dir.path().into(),
            ..Default::default()
        };
        let opts = OperationOptions::default();
        let diagnose = |host: &HostEnv, probe| {
            MaintenanceClient::new(host.clone())
                .doctor(target, &opts, probe)
                .unwrap()
        };
        let missing = diagnose(&host, false);
        assert_eq!(missing.findings[0].code, FindingCode::NoLaunchers);
        let bins = ["a", "b", "c"].map(|name| dir.path().join(name));
        for (bin, v) in bins.iter().zip(["0.9.0", "0.10.0", "bad"]) {
            fs::create_dir(bin).unwrap();
            let path = bin.join(target.cli.program);
            fs::write(
                &path,
                format!("#!/bin/sh\necho probed > \"$HOME/marker\"\necho codex-cli {v}\n"),
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        host.vars
            .insert("PATH".into(), std::env::join_paths(&bins).unwrap());
        let inventory = diagnose(&host, false);
        assert!(!dir.path().join("marker").exists());
        assert!(inventory.launchers.iter().all(|l| l.version.is_none()));
        let report = diagnose(&host, true);
        assert_eq!(report.launchers.len(), 3);
        assert!(report.launchers[0].selected);
        assert!(report.launchers.iter().all(|row| row.on_path == Some(true)));
        for code in [
            FindingCode::MultipleLaunchers,
            FindingCode::OlderSelectedVersion,
            FindingCode::DifferentVersions,
            FindingCode::ProbeFailed,
        ] {
            assert!(report.findings.iter().any(|f| f.code == code));
        }
        host.vars.insert(
            "PATH".into(),
            std::env::join_paths(bins.iter().rev().skip(1)).unwrap(),
        );
        let newer = diagnose(&host, true);
        assert!(newer.launchers[0].path.starts_with("~/b/"));
        assert!(
            !newer
                .findings
                .iter()
                .any(|f| f.code == FindingCode::OlderSelectedVersion)
        );
    }
}

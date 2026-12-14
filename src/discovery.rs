//! A host chooses a launcher from read-only evidence. Discovery never creates update authority.
use crate::{
    Candidate, CandidateProbe, CliProbeError, Discovery, Error, HostEnv, LaunchInfo, LaunchProblem,
    Maintenance, Target, cli, launch, operation::Control, selection::Selection,
};
use std::path::Path;

/// Standalone signal-aware discovery. Like check_interruptible this owns signal handlers.
/// Embedded callers use MaintenanceClient::discover.
pub fn discover_interruptible(
    host: &HostEnv,
    target: Target<'_>,
    probe: bool,
) -> Result<Discovery, Error> {
    crate::interrupt::scope(probe, || {
        collect(host, target, probe, true, &Control::detached())
    })
}

pub(crate) fn collect(
    host: &HostEnv,
    target: Target<'_>,
    probe: bool,
    interruptible: bool,
    control: &Control,
) -> Result<Discovery, Error> {
    control.check()?;
    if probe && Maintenance::is_busy(host)? {
        return Err(Error::Busy);
    }
    let mut verifier = crate::app_bundle::Verifier::default();
    let mut candidates: Vec<Candidate> = Vec::new();
    let paths = cli::checked_paths(host, target, &|| control.check())?;
    #[cfg(target_os = "macos")]
    if !probe && crate::app_bundle::codex(target) {
        return codex_inventory(host, target, paths, control);
    }
    for path in paths {
        control.check()?;
        #[cfg(target_os = "macos")]
        let snapshot = crate::app_bundle::Snapshot::read(&path.executable);
        let (context, launch, requires_pin) = candidate_context(host, target, &path)?;
        let executable = path.executable;
        #[cfg(target_os = "macos")]
        let confirm = || {
            crate::app_bundle::Snapshot::confirm(
                snapshot.as_ref(),
                &executable,
                launch.resolved.as_deref(),
            )
        };
        #[cfg(target_os = "macos")]
        let evidence = {
            confirm()?;
            let facts = verifier.inventory_evidence(host, &executable, snapshot.as_ref());
            confirm()?;
            facts
        };
        #[cfg(not(target_os = "macos"))]
        let evidence = verifier.evidence(host, &executable);
        #[cfg(target_os = "macos")]
        let entrypoints = if crate::app_bundle::codex(target) {
            crate::app_bundle::entries(&launch, &evidence)
        } else {
            None
        };
        #[cfg(not(target_os = "macos"))]
        let entrypoints: Option<crate::CodexEntrypoints> = None;
        if let Some(first) = equivalent(
            &mut candidates,
            &launch,
            &evidence.desktop,
            &entrypoints,
            requires_pin,
        ) {
            first.aliases.push(executable);
            continue;
        }
        let result = if launch.problem.is_some() {
            CandidateProbe::Unavailable
        } else if !probe {
            CandidateProbe::NotRequested
        } else if evidence.rejected() {
            CandidateProbe::Unavailable
        } else {
            probe_version(
                &context,
                target,
                &executable,
                &launch,
                &mut verifier,
                interruptible,
                control,
            )?
        };
        #[cfg(target_os = "macos")]
        confirm()?;
        candidates.push(Candidate {
            codex_entrypoints: entrypoints.map(|mut entry| {
                entry.recommended &= matches!(
                    result,
                    CandidateProbe::NotRequested | CandidateProbe::Ok { .. }
                );
                entry
            }),
            application_owner: evidence.owner,
            desktop: evidence.desktop,
            launch,
            search_dir: path.search_dir,
            sources: path.sources,
            aliases: vec![],
            requires_pin,
            probe: result,
        });
    }
    control.check()?;
    Ok(Discovery { candidates })
}

fn equivalent<'a>(
    candidates: &'a mut [Candidate],
    launch: &LaunchInfo,
    desktop: &Option<crate::DesktopEntry>,
    entrypoints: &Option<crate::CodexEntrypoints>,
    requires_pin: bool,
) -> Option<&'a mut Candidate> {
    fn paths(entry: &crate::CodexEntrypoints) -> (&Path, Option<&Path>) {
        (&entry.native, entry.wrapper.as_deref())
    }
    candidates.iter_mut().find(|c| {
        launch.problem.is_none()
            && c.launch.problem.is_none()
            && &c.desktop == desktop
            && c.codex_entrypoints.as_ref().map(paths) == entrypoints.as_ref().map(paths)
            && c.launch.resolved == launch.resolved
            && c.launch.node == launch.node
            && c.launch.method == launch.method
            && c.requires_pin == requires_pin
            && !matches!(c.probe, CandidateProbe::Failed { .. })
    })
}

// No probes. Resolve all launch contexts first, then sign off each pair together.
// No parent-seal cache survives a filesystem walk or a separate operation.
#[cfg(target_os = "macos")]
fn codex_inventory(
    host: &HostEnv,
    target: Target<'_>,
    paths: Vec<cli::CandidatePath>,
    control: &Control,
) -> Result<Discovery, Error> {
    use crate::app_bundle::{self, Evidence, Snapshot};
    fn finish(row: &mut Candidate, evidence: Evidence) {
        row.codex_entrypoints = app_bundle::entries(&row.launch, &evidence);
        row.application_owner = evidence.owner;
        row.desktop = evidence.desktop;
    }
    let mut rows = Vec::with_capacity(paths.len());
    let mut positions = std::collections::HashMap::new();
    for path in paths {
        control.check()?;
        let snapshot = Snapshot::read(&path.executable);
        let (_, launch, requires_pin) = candidate_context(host, target, &path)?;
        Snapshot::confirm(
            snapshot.as_ref(),
            &path.executable,
            launch.resolved.as_deref(),
        )?;
        positions.insert(path.executable.clone(), rows.len());
        let probe = if launch.problem.is_some() {
            CandidateProbe::Unavailable
        } else {
            CandidateProbe::NotRequested
        };
        rows.push((
            path.executable,
            snapshot,
            Candidate {
                codex_entrypoints: None,
                application_owner: None,
                desktop: None,
                launch,
                search_dir: path.search_dir,
                sources: path.sources,
                aliases: vec![],
                requires_pin,
                probe,
            },
        ));
    }
    let mut verifier = app_bundle::Verifier::default();
    for i in 0..rows.len() {
        control.check()?;
        let wrapper = &rows[i].0;
        if let Some(native) = app_bundle::payload(wrapper)
            && let Some(&j) = positions.get(&native)
            && let (Some(script_id), Some(native_id)) = (&rows[i].1, &rows[j].1)
            && let Some((script, binary)) =
                verifier.inventory_pair(host, target, wrapper, &native, script_id, native_id)
        {
            finish(&mut rows[i].2, script);
            finish(&mut rows[j].2, binary);
        }
    }
    let mut candidates = Vec::new();
    for (path, snapshot, mut row) in rows {
        control.check()?;
        if row.desktop.is_none() {
            finish(
                &mut row,
                verifier.inventory_evidence(host, &path, snapshot.as_ref()),
            );
        }
        Snapshot::confirm(snapshot.as_ref(), &path, row.launch.resolved.as_deref())?;
        if let Some(first) = equivalent(
            &mut candidates,
            &row.launch,
            &row.desktop,
            &row.codex_entrypoints,
            row.requires_pin,
        ) {
            first.aliases.push(path);
        } else {
            candidates.push(row);
        }
    }
    control.check()?;
    Ok(Discovery { candidates })
}

fn candidate_context(
    host: &HostEnv,
    target: Target<'_>,
    candidate: &cli::CandidatePath,
) -> Result<(HostEnv, LaunchInfo, bool), Error> {
    let mut context = cli::with_search_dirs(host.clone(), candidate.search_dir.as_slice())?;
    let path = &candidate.executable;
    let Some(root) = &candidate.search_dir else {
        let pinned = launch::resolve(&context, target, None)?;
        return Ok((context, pinned, true));
    };
    let cmd = cfg!(windows)
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("cmd"));
    // Leftover shims for native npm entries are repair evidence only.
    let orphan = cmd && !target.cli.cmd_shim;
    if orphan || !cli::runnable(path) {
        let problem = if !orphan && path.is_file() {
            LaunchProblem::NotExecutable
        } else {
            LaunchProblem::BrokenLauncher
        };
        return Ok((
            context,
            LaunchInfo {
                executable: Some(path.clone()),
                resolved: path.canonicalize().ok(),
                method: None,
                node: None,
                path_prepend: vec![],
                problem: Some(problem),
            },
            false,
        ));
    }
    match launch::resolve(&context, target, Some(path)) {
        Ok(launch) => Ok((context, launch, false)),
        // A top-level .exe wins over both a sibling .cmd and a nested native npm
        // entry. Only this same-root collision can be reproduced by pinning the
        // other candidate. A different search root still means the target changed.
        Err(Error::LauncherChanged(change))
            if cfg!(windows)
                && change.selected == Some(root.join(cli::executable_name(target.cli.program)))
                && (cmd
                    || target.cli.native_npm_package.is_some_and(|package| {
                        path.starts_with(root.join("node_modules").join(package))
                    })) =>
        {
            context
                .vars
                .insert(target.cli.override_variable.into(), path.clone().into());
            let pinned = launch::resolve(&context, target, Some(path))?;
            Ok((context, pinned, true))
        }
        Err(error) => Err(error),
    }
}

fn probe_version(
    host: &HostEnv,
    target: Target<'_>,
    path: &Path,
    launch: &LaunchInfo,
    verifier: &mut crate::app_bundle::Verifier,
    interruptible: bool,
    control: &Control,
) -> Result<CandidateProbe, Error> {
    control.check()?;
    if Maintenance::is_busy(host)? {
        return Err(Error::Busy);
    }
    let selection = match Selection::verified(host, target, Some(path), verifier) {
        Ok(value) => value,
        Err(Error::Message(_) | Error::Io(_) | Error::BrokenLauncher { .. }) => {
            return Ok(CandidateProbe::Failed {
                error: CliProbeError::VersionCheck {
                    agent: target.name.into(),
                    detail: crate::SystemText::verbatim("cannot verify launcher identity"),
                },
            });
        }
        Err(error) => return Err(error),
    };
    if Some(selection.resolved()) != launch.resolved.as_deref() {
        return Err(Error::TargetChanged);
    }
    let outcome = crate::verification::inspect_snapshot(
        host,
        target,
        &selection,
        launch.method,
        interruptible,
        Some(control),
    );
    let result = match outcome {
        Ok(inspection) => CandidateProbe::Ok {
            version: inspection.version,
        },
        Err(Error::Probe(error)) => CandidateProbe::Failed { error },
        Err(error) => return Err(error),
    };
    selection.recheck(host, target)?;
    if launch::resolve(host, target, Some(path))? != *launch {
        return Err(Error::TargetChanged);
    }
    Ok(result)
}

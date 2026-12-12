use super::*;
use std::os::unix::fs::PermissionsExt;

pub(super) fn host() -> (tempfile::TempDir, HostEnv) {
    let temp = tempfile::tempdir().expect("isolated installation home");
    let host = HostEnv {
        home: temp.path().into(),
        vars: [("PATH".into(), "/usr/bin:/bin".into())].into(),
    };
    (temp, host)
}

fn installed_fixture() -> (tempfile::TempDir, HostEnv, std::path::PathBuf) {
    let (temp, mut host) = host();
    let bin = host.home.join(".local/bin");
    std::fs::create_dir_all(&bin).expect("create isolated fixture bin directory");
    let program = bin.join("codex");
    host.vars.insert(
        "AGENT_CLI_CODEX_PATH".into(),
        program.to_string_lossy().into_owned().into(),
    );
    (temp, host, program)
}

fn recipe() -> CliFirstInstall {
    CliFirstInstall {
        publisher: "Test publisher",
        url: "https://example.invalid/install.sh",
        sha256: "invalid",
        kind: InstallerKind::Shell,
        unsupported_home_chars: &[],
        args: &[],
        env: &[],
        remove_env: &[],
    }
}

#[tokio::test(flavor = "current_thread")]
async fn corrupted_installer_never_executes_and_valid_bytes_do() {
    let (temp, host) = host();
    let script = temp.path().join("installer.sh");
    let bytes = b"#!/bin/sh\nprintf installed > \"$HOME/marker\"\n";
    std::fs::write(&script, bytes).unwrap();
    let shutdown = Arc::default();
    let (_cancel, stopping) = watch::channel(false);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut seen = Vec::new();
    assert!(matches!(
        install_verified(
            &host,
            recipe(),
            &script,
            &shutdown,
            stopping.clone(),
            deadline,
            &mut |event| seen.push(event.step)
        )
        .await,
        Err(ref error) if matches!(error.root(), Error::Integrity) && error.install_diagnostic().unwrap().step == InstallStep::VerifyBootstrap
    ));
    assert_eq!(seen, [Some(InstallStep::VerifyBootstrap)]);
    assert!(!temp.path().join("marker").exists());
    let mut trusted = recipe();
    let digest = format!("{:x}", Sha256::digest(bytes));
    // Keep this fixture's trust anchor local rather than adding production test URL overrides.
    trusted.sha256 = Box::leak(digest.into_boxed_str());
    install_verified(
        &host,
        trusted,
        &script,
        &shutdown,
        stopping,
        deadline,
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("marker")).unwrap(),
        "installed"
    );
}

#[test]
fn planning_reuses_the_host_selected_cli_and_never_repairs_an_explicit_path_by_installing_elsewhere()
 {
    let (_temp, mut host) = host();
    let adapter = crate::providers::CODEX;
    let mut target: Target<'_> = adapter;
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    assert_eq!(
        crate::install_plan(&host, target, &Requirements::default())
            .unwrap()
            .action,
        CliInstallAction::Install
    );
    host.vars.insert(
        "AGENT_CLI_CODEX_PATH".into(),
        host.home
            .join("missing")
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    assert_eq!(
        crate::install_plan(&host, target, &Requirements::default())
            .unwrap()
            .action,
        CliInstallAction::Repair
    );
    host.vars
        .remove(std::ffi::OsStr::new("AGENT_CLI_CODEX_PATH"));
    let program = host.home.join(".local/bin/codex");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    for version in ["0.174.0", "0.172.0"] {
        std::fs::write(&program, format!("#!/bin/sh\necho 'codex-cli {version}'\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            crate::install_plan(&host, target, &Requirements::default())
                .unwrap()
                .action,
            CliInstallAction::Ready
        );
    }
}

#[test]
fn installer_success_is_not_enough_and_login_errors_are_not_called_signed_out() {
    let (_temp, host, program) = installed_fixture();
    let adapter = crate::providers::CODEX;
    let mut target: Target<'_> = adapter;
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    let shutdown = Arc::default();
    let mut guard = Maintenance::acquire(&host).unwrap();
    for (status, expected) in [
        (
            "echo 'Not logged in' >&2; exit 1",
            CliAuthentication::Required,
        ),
        (
            "echo 'Error checking login status: config unreadable' >&2; exit 1",
            CliAuthentication::Unknown,
        ),
        ("exec /bin/sleep 30", CliAuthentication::Unknown),
        ("exit 0", CliAuthentication::Authenticated),
    ] {
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'codex-cli 0.174.0'; else {status}; fi\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (_cancel, stopping) = watch::channel(false);
        let mut phases = Vec::new();
        let result = guard
            .install(
                target,
                &Requirements::default(),
                &shutdown,
                stopping,
                |phase| phases.push(phase),
            )
            .unwrap();
        assert_eq!(phases, [CliInstallPhase::Verifying]);
        assert_eq!(result.authentication, expected);
    }
}

#[test]
fn install_rejects_replacement_during_version_verification() {
    let (_temp, host, program) = installed_fixture();
    let adapter = crate::providers::CODEX;
    let mut target: Target<'_> = adapter;
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    std::fs::write(
        &program,
        r#"#!/bin/sh
if test -f "$0.verify"; then /bin/mv "$0.next" "$0"; fi
echo 'codex-cli 0.174.0'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::copy(&program, program.with_extension("next")).unwrap();
    let result = install(&host, target, &Requirements::default(), false, |phase| {
        if phase == CliInstallPhase::Verifying {
            std::fs::write(program.with_extension("verify"), "").unwrap();
        }
    });
    let error = result.unwrap_err();
    assert!(error.to_string().contains("selection changed"));
    assert_eq!(
        error.install_diagnostic().unwrap().step,
        InstallStep::VerifyInstallation
    );
}

#[test]
fn an_install_status_timeout_does_not_hide_executable_replacement() {
    let (_temp, host, program) = installed_fixture();
    let adapter = crate::providers::CODEX;
    let mut target: Target<'_> = adapter;
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    std::fs::write(
        &program,
        r#"#!/bin/sh
if test "$1" = login; then /bin/mv "$0.next" "$0"; exec /bin/sleep 30; fi
echo 'codex-cli 0.174.0'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::copy(&program, program.with_extension("next")).unwrap();
    let error = install(&host, target, &Requirements::default(), false, |_| {}).unwrap_err();
    assert!(error.to_string().contains("selection changed"));
    assert_eq!(
        error.install_diagnostic().unwrap().step,
        InstallStep::CheckAuthentication
    );
}

#[test]
fn first_install_can_target_an_official_native_launcher_without_a_standalone_release_tree() {
    let (_temp, mut host) = host();
    host.vars.insert(
        "PATH".into(),
        host.home.join("bin").to_string_lossy().into_owned().into(),
    );
    let adapter = crate::providers::CLAUDE_CODE;
    let mut target: Target<'_> = adapter;
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    let expected = host.home.join(".local/bin/claude");
    let plan = crate::install_plan(&host, target, &Requirements::default()).unwrap();
    assert_eq!(plan.action, CliInstallAction::Install);
    assert_eq!(plan.location.as_deref(), expected.to_str());
    let child = commands::installer_host(&host, target, recipe(), &expected).unwrap();
    assert_eq!(
        child.var("CLAUDE_CONFIG_DIR"),
        host.home.join(".claude").to_str()
    );
    host.vars.insert(
        "AGENT_CLI_CLAUDE_PATH".into(),
        host.home
            .join("missing")
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    assert_eq!(
        crate::install_plan(&host, target, &Requirements::default())
            .unwrap()
            .action,
        CliInstallAction::Repair
    );
}

#[test]
fn a_bootstrap_with_wildcard_path_handling_is_manual_in_a_bracketed_home() {
    let (_temp, mut host) = host();
    host.home = host.home.join("Sam[Work]");
    let adapter = crate::providers::CLAUDE_CODE;
    let mut target: Target<'_> = adapter;
    target.recipe.as_mut().unwrap().first_install = Some(CliFirstInstall {
        unsupported_home_chars: &['[', ']', '`'],
        ..recipe()
    });
    let plan = crate::install_plan(&host, target, &Requirements::default()).unwrap();
    assert_eq!(plan.action, CliInstallAction::Unsupported);
    assert!(plan.detail.unwrap().as_str().contains("wildcards"));
}

#[test]
fn shutdown_waits_for_the_existing_installation_version_probe() {
    use crate::shutdown::ShutdownError;
    use std::time::Instant;
    let (_temp, mut host, program) = installed_fixture();
    host.vars
        .insert("HOME".into(), host.home.to_str().unwrap().into());
    std::fs::write(
        &program,
        br#"#!/bin/sh
: > "$HOME/probing"
while test ! -f "$HOME/release"; do /bin/sleep 0.01; done
echo 'codex-cli 0.174.0'
"#,
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let shutdown = Arc::new(Shutdown::default());
    let (_cancel, receiver) = watch::channel(false);
    std::thread::scope(|scope| {
        let install = scope.spawn(|| {
            Maintenance::acquire(&host).unwrap().install(
                crate::providers::CODEX,
                &Requirements::default(),
                &shutdown,
                receiver,
                |_| {},
            )
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        while !host.home.join("probing").exists() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        shutdown.close();
        assert!(shutdown.wait(Instant::now()).is_err());
        std::fs::write(host.home.join("release"), b"").unwrap();
        assert!(matches!(
            install.join().unwrap(),
            Err(Error::Shutdown(ShutdownError::Stopping))
        ));
        assert!(
            shutdown
                .wait(Instant::now() + Duration::from_secs(1))
                .is_ok()
        );
    });
}

#[test]
fn a_broken_launcher_needs_repair_before_bootstrap() {
    let (_temp, host) = host();
    let program = host.home.join(".local/bin/claude");
    std::fs::create_dir_all(program.parent().unwrap()).unwrap();
    std::fs::write(program, b"not executable").unwrap();
    let mut target = crate::providers::CLAUDE_CODE;
    target.cli.program = "fixture-claude";
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    let plan = crate::install_plan(&host, target, &Requirements::default()).unwrap();
    assert_eq!(plan.action, CliInstallAction::Repair);
}

#[test]
fn install_plan_identifies_a_broken_search_entry_and_skips_unrelated_directories() {
    let (_temp, mut host) = host();
    let bin = host.home.join("bin");
    let path = bin.join("test-tool");
    std::fs::create_dir_all(&path).unwrap();
    host.vars
        .insert("PATH".into(), bin.to_str().unwrap().into());
    let mut target = crate::providers::CODEX;
    target.cli.program = "test-tool";
    target.recipe.as_mut().unwrap().first_install = Some(recipe());
    assert_eq!(
        crate::install_plan(&host, target, &Requirements::default())
            .unwrap()
            .action,
        CliInstallAction::Install
    );
    std::fs::remove_dir(&path).unwrap();
    std::os::unix::fs::symlink("../unrelated/test-tool", &path).unwrap();
    assert_eq!(
        crate::install_plan(&host, target, &Requirements::default())
            .unwrap()
            .action,
        CliInstallAction::Install
    );
    std::fs::remove_file(&path).unwrap();
    let alias = bin.join("helper");
    std::os::unix::fs::symlink("../node_modules/@openai/codex/bin/missing", &alias).unwrap();
    std::os::unix::fs::symlink("helper", &path).unwrap();
    let broken_link = crate::install_plan(&host, target, &Requirements::default()).unwrap();
    assert_eq!(broken_link.action, CliInstallAction::Repair);
    assert_eq!(broken_link.location.as_deref(), path.to_str());
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"broken").unwrap();
    let plan = crate::install_plan(&host, target, &Requirements::default()).unwrap();
    assert_eq!(plan.action, CliInstallAction::Repair);
    assert_eq!(plan.location.as_deref(), path.to_str());
    assert!(
        plan.detail
            .unwrap()
            .as_str()
            .contains(path.to_str().unwrap())
    );
}

#[test]
fn delayed_bootstrap_and_payload_share_one_budget_and_only_report_verified_bytes() {
    let (temp, host) = host();
    let bytes = b"echo installed > \"$HOME/marker\"\n";
    let mut trusted = recipe();
    trusted.sha256 = Box::leak(format!("{:x}", Sha256::digest(bytes)).into_boxed_str());
    let source = temp.path().join("fixture.sh");
    std::fs::write(&source, bytes).unwrap();
    let marker = temp.path().join("marker");
    let runtime = crate::runtime::blocking().unwrap();
    for (ms, delay, succeeds) in [(50, "30", false), (5000, "0.1", true)] {
        let shutdown = Arc::default();
        let (_cancel, stopping) = watch::channel(false);
        let mut events = Vec::new();
        let result = crate::with_timeouts(
            crate::TimeoutOptions {
                install_ms: std::num::NonZeroU32::new(ms),
                ..Default::default()
            },
            || {
                runtime.block_on(run(
                    &host,
                    trusted,
                    &shutdown,
                    stopping,
                    &mut |e| events.push(serde_json::to_value(e).unwrap()),
                    |_, _, path| {
                        Ok(commands::local(
                            Path::new("/bin/sh"),
                            &[
                                "-c",
                                "sleep \"$1\" && cp \"$2\" \"$3\"",
                                "fixture",
                                delay,
                                source.to_str().unwrap(),
                                path.to_str().unwrap(),
                            ],
                        ))
                    },
                ))
            },
        );
        assert_eq!(marker.exists(), succeeds);
        assert_eq!(
            events[0],
            serde_json::json!({"phase":"downloading","step":"download_bootstrap"})
        );
        if succeeds {
            result.unwrap();
            assert_eq!(
                events[1],
                serde_json::json!({"phase":"downloading","step":"verify_bootstrap"})
            );
            assert_eq!(
                events[2],
                serde_json::json!({"phase":"installing","step":"run_installer","bootstrap_bytes":bytes.len()})
            );
        } else {
            let err = result.unwrap_err();
            assert!(matches!(err.root(), Error::TimedOut));
            assert_eq!(
                err.install_diagnostic().unwrap().step,
                InstallStep::DownloadBootstrap
            );
            assert_eq!(events.len(), 1);
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn failed_bootstrap_reports_tool_status_without_private_output() {
    let (_temp, host) = host();
    let (_stop, stopping) = watch::channel(false);
    let installer = commands::local(
        Path::new("/bin/sh"),
        &["-c", "echo private-marker >&2; exit 6"],
    );
    let err = run(
        &host,
        recipe(),
        &Arc::default(),
        stopping,
        &mut |_| {},
        |_, _, _| Ok(installer),
    )
    .await
    .unwrap_err();
    let response = serde_json::to_value(err.response()).unwrap();
    assert_eq!(response["stage"], "install");
    assert_eq!(
        response["install_diagnostic"],
        serde_json::json!({"step":"download_bootstrap","tool":"sh","exit_code":6})
    );
    assert!(!response.to_string().contains("private-marker"));
}

#[test]
fn cleanup_precedes_install_diagnostics() {
    let error = Error::Shutdown(crate::shutdown::ShutdownError::Unconfirmed)
        .install_step(InstallStep::RunInstaller)
        .at_stage(crate::Stage::Install);
    let response = serde_json::to_value(error.response()).unwrap();
    assert_eq!(response["stage"], "cleanup");
    assert_eq!(response["reason"], "unconfirmed");
    assert!(response.get("install_diagnostic").is_none());
}

#[test]
fn detailed_steps_do_not_duplicate_phase_only_callbacks() {
    use InstallStep::*;
    let mut seen = Vec::new();
    {
        let mut report = phases(|phase| seen.push(phase));
        for step in [
            DownloadBootstrap,
            VerifyBootstrap,
            RunInstaller,
            DownloadPayload,
            DownloadPayload,
            VerifyInstallation,
            CheckAuthentication,
        ] {
            report(event(step));
        }
    }
    assert_eq!(
        seen,
        [
            CliInstallPhase::Downloading,
            CliInstallPhase::Installing,
            CliInstallPhase::Verifying
        ]
    );
}

#[test]
fn authentication_step_cannot_launch_a_replacement_or_ignore_cancellation() {
    for cancel in [false, true] {
        let (_home, host, program) = installed_fixture();
        let mut target = crate::providers::CODEX;
        target.recipe.as_mut().unwrap().first_install = Some(recipe());
        std::fs::write(&program, "#!/bin/sh\nif test \"$1\" = --version; then echo 'codex-cli 0.174.0'; else touch \"$HOME/probed\"; fi\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let replacement = program.with_extension("new");
        std::fs::copy(&program, &replacement).unwrap();
        let (stop, stopping) = watch::channel(false);
        let mut steps = vec![];
        let error = Maintenance::acquire(&host)
            .unwrap()
            .install_inner(
                target,
                &Requirements::default(),
                &Arc::default(),
                stopping,
                false,
                |event| {
                    steps.push(event.step.unwrap());
                    if event.step == Some(InstallStep::CheckAuthentication) {
                        if cancel {
                            stop.send_replace(true);
                        } else {
                            std::fs::rename(&replacement, &program).unwrap();
                        }
                    }
                },
            )
            .unwrap_err();
        assert_eq!(
            steps,
            [
                InstallStep::VerifyInstallation,
                InstallStep::CheckAuthentication
            ]
        );
        assert!(!host.home.join("probed").exists());
        if cancel {
            assert!(matches!(
                error.root(),
                Error::Shutdown(crate::shutdown::ShutdownError::Stopping)
            ));
        } else {
            assert!(matches!(error.root(), Error::TargetChanged));
        }
    }
}

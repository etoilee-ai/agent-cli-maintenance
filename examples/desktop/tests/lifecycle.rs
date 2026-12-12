use agent_cli_maintenance::{
    HostEnv, MaintenanceClient, Requirements, Version, providers,
    shutdown::{Shutdown, ShutdownError},
};
use maintenance_desktop_example::{Controller, State};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock, mpsc},
    time::{Duration, Instant},
};

fn fixture() -> &'static Path {
    static FILE: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    &FILE
        .get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join(if cfg!(windows) {
                "provider.exe"
            } else {
                "provider"
            });
            let output = Command::new("rustc")
                .args(["--edition=2024", "--crate-name", "desktop_fixture"])
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/cli.rs"))
                .arg("-o")
                .arg(&file)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            (dir, file)
        })
        .1
}
fn environment(home: &Path, mode: &str) -> HostEnv {
    let bin = home.join(".local/bin");
    let versions = home.join(".local/share/claude/versions");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&versions).unwrap();
    #[cfg(unix)]
    {
        fs::copy(fixture(), versions.join("fixture")).unwrap();
        std::os::unix::fs::symlink(versions.join("fixture"), bin.join("claude")).unwrap();
    }
    #[cfg(windows)]
    fs::copy(fixture(), bin.join("claude.exe")).unwrap();
    HostEnv {
        home: home.into(),
        vars: [
            ("PATH".into(), bin.into_os_string()),
            ("MAINTENANCE_FIXTURE_MODE".into(), mode.into()),
        ]
        .into(),
    }
}
fn settle(controller: &mut Controller, expected: State) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        controller.poll();
        if controller.state() == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "state {:?}: {}",
            controller.state(),
            controller.message
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn explicit_install_and_target_bound_update_report_results_and_progress() {
    let temp = tempfile::tempdir().unwrap();
    let rt = runtime();
    let client = MaintenanceClient::new(environment(temp.path(), ""));
    let mut ui = Controller::new(client, rt.handle().clone(), providers::CLAUDE_CODE);
    assert!(ui.confirm_install().is_err());
    assert!(ui.confirm_update().is_err());
    ui.inspect().unwrap();
    settle(&mut ui, State::Idle);
    assert!(ui.message.starts_with("Selected "));
    ui.plan_install(Requirements::default()).unwrap();
    settle(&mut ui, State::Idle);
    assert!(ui.can_install());
    ui.confirm_install().unwrap();
    settle(&mut ui, State::Idle);
    assert!(ui.message.contains("requirements satisfied: true"));
    assert!(!temp.path().join("logins").exists());
    ui.plan_update(Requirements {
        minimum: Some(Version::new(99, 0, 0)),
        ..Default::default()
    })
    .unwrap();
    settle(&mut ui, State::Idle);
    assert!(ui.can_update());
    assert!(ui.message.contains("Minimum version: 99.0.0"));
    assert!(ui.message.contains("Executable: "));
    assert!(ui.message.contains("Update method: Native"));
    ui.confirm_update().unwrap();
    assert!(ui.confirm_update().is_err());
    settle(&mut ui, State::Idle);
    assert!(
        ui.message.contains("requirements satisfied: false"),
        "{}",
        ui.message
    );
    assert!(!ui.progress.is_empty());
    assert!(!ui.can_update());
    ui.request_close(Duration::from_secs(3));
    settle(&mut ui, State::Closed);
}

#[test]
fn cancellation_and_repeated_window_close_keep_the_ui_responsive_and_wait_for_exit() {
    let temp = tempfile::tempdir().unwrap();
    let rt = runtime();
    let parent = Arc::new(Shutdown::default());
    let client = MaintenanceClient::with_shutdown(environment(temp.path(), "hold"), parent.clone());
    let mut ui = Controller::new(client, rt.handle().clone(), providers::CLAUDE_CODE);
    ui.plan_update(Requirements::default()).unwrap();
    settle(&mut ui, State::Idle);
    ui.confirm_update().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !temp.path().join("tree-ready").exists() {
        ui.poll();
        assert_eq!(ui.state(), State::Busy);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Provider readiness proves progress was sent, not that the UI has drained it.
    ui.poll();
    let saw_progress = !ui.progress.is_empty();
    ui.cancel();
    ui.request_close(Duration::from_secs(5));
    ui.request_close(Duration::from_secs(5));
    assert!(ui.inspect().is_err());
    settle(&mut ui, State::Closed);
    ui.poll();
    assert_eq!(ui.state(), State::Closed);
    parent.wait(Instant::now()).unwrap();
    assert!(saw_progress);
    assert!(!parent.is_closing());
    // Verify the native updater and helper have exited, not just their UI observer.
    for name in ["updater-pid", "helper-pid"] {
        let pid = fs::read_to_string(temp.path().join(name)).unwrap();
        #[cfg(unix)]
        assert!(
            !Command::new("kill")
                .args(["-0", pid.trim()])
                .output()
                .unwrap()
                .status
                .success()
        );
        #[cfg(windows)]
        {
            let output = Command::new("tasklist")
                .args([
                    "/FI",
                    &format!("PID eq {}", pid.trim()),
                    "/FO",
                    "CSV",
                    "/NH",
                ])
                .output()
                .unwrap();
            assert!(
                !String::from_utf8_lossy(&output.stdout).contains(&format!("\"{}\"", pid.trim()))
            );
        }
    }
}

#[test]
fn shutdown_timeout_stays_visible_and_a_later_wait_can_confirm_cleanup() {
    let temp = tempfile::tempdir().unwrap();
    let rt = runtime();
    let client = MaintenanceClient::new(environment(temp.path(), ""));
    let (ready, started) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let operation = {
        let _enter = rt.enter();
        client
            .spawn(Default::default(), move |_, _| {
                ready.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            })
            .unwrap()
    };
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    let mut ui = Controller::new(client, rt.handle().clone(), providers::CLAUDE_CODE);
    ui.request_close(Duration::from_millis(25));
    settle(&mut ui, State::CloseFailed);
    assert!(ui.message.contains("not confirmed"));
    assert!(ui.inspect().is_err());
    release.send(()).unwrap();
    rt.block_on(operation.wait()).unwrap();
    ui.request_close(Duration::from_secs(2));
    settle(&mut ui, State::Closed);
    assert!(ui.inspect().is_err());
}

#[test]
fn a_changed_target_is_reported_and_never_retried_by_the_host() {
    let temp = tempfile::tempdir().unwrap();
    let rt = runtime();
    let host = environment(temp.path(), "");
    let client = MaintenanceClient::new(host);
    let mut ui = Controller::new(client, rt.handle().clone(), providers::CLAUDE_CODE);
    ui.plan_update(Requirements::default()).unwrap();
    settle(&mut ui, State::Idle);
    let launcher = temp.path().join(if cfg!(windows) {
        ".local/bin/claude.exe"
    } else {
        ".local/bin/claude"
    });
    let next = launcher.with_extension("new");
    fs::copy(fixture(), &next).unwrap();
    fs::remove_file(&launcher).unwrap();
    fs::rename(next, launcher).unwrap();
    ui.confirm_update().unwrap();
    settle(&mut ui, State::Idle);
    assert!(ui.message.contains("changed"), "{}", ui.message);
    assert!(!ui.can_update());
    assert!(!temp.path().join("updated").exists());
    ui.request_close(Duration::from_secs(2));
    settle(&mut ui, State::Closed);
}

#[test]
fn an_unconfirmed_worker_never_permits_window_exit() {
    let temp = tempfile::tempdir().unwrap();
    let rt = runtime();
    let client = MaintenanceClient::new(environment(temp.path(), ""));
    rt.block_on(async {
        let worker = client
            .spawn(
                Default::default(),
                |_, _| -> Result<(), agent_cli_maintenance::Error> {
                    Err(ShutdownError::Unconfirmed.into())
                },
            )
            .unwrap();
        assert!(worker.wait().await.is_err());
    });
    let mut ui = Controller::new(client, rt.handle().clone(), providers::CLAUDE_CODE);
    ui.request_close(Duration::from_secs(1));
    settle(&mut ui, State::CloseFailed);
    ui.request_close(Duration::from_secs(1));
    settle(&mut ui, State::CloseFailed);
}

#[test]
fn unknown_installations_show_alternatives_without_claiming_an_update_method() {
    let temp = tempfile::tempdir().unwrap();
    let rt = runtime();
    let mut host = environment(temp.path(), "");
    let custom = temp.path().join(if cfg!(windows) {
        "custom.exe"
    } else {
        "custom"
    });
    fs::copy(fixture(), &custom).unwrap();
    host.vars
        .insert("AGENT_CLI_CLAUDE_PATH".into(), custom.into_os_string());
    let client = MaintenanceClient::new(host);
    let mut ui = Controller::new(client, rt.handle().clone(), providers::CLAUDE_CODE);
    ui.plan_update(Requirements::default()).unwrap();
    settle(&mut ui, State::Idle);
    assert!(!ui.can_update());
    assert!(
        ui.message.contains("Possible alternative"),
        "{}",
        ui.message
    );
    assert!(!ui.message.contains("Update method:"));
}

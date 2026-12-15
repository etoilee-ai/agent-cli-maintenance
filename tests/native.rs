//! Public JSON and blocking-library regressions shared by macOS and Windows.
mod common;
use agent_cli_maintenance::{HostEnv, providers};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn host(home: &Path, agent: &str) -> HostEnv {
    let cli = home.join(if cfg!(windows) {
        format!("{agent}.exe")
    } else {
        agent.into()
    });
    fs::copy(common::fixture_binary(), &cli).unwrap();
    let key = if agent == "codex" {
        "AGENT_CLI_CODEX_PATH"
    } else {
        "AGENT_CLI_CLAUDE_PATH"
    };
    HostEnv {
        home: home.into(),
        vars: [
            (key.into(), cli.as_os_str().to_owned()),
            ("MAINTENANCE_FIXTURE_AGENT".into(), agent.into()),
        ]
        .into(),
    }
}

fn command(host: &HostEnv) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"));
    command
        .env_clear()
        .envs(&host.vars)
        .env("HOME", &host.home)
        .env("USERPROFILE", &host.home);
    command
}

fn invoke(host: &HostEnv, operation: &str, agent: &str, ok: bool) -> Value {
    let output = command(host).args([operation, agent]).output().unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.success(), ok, "{value}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-marker"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-marker"));
    value
}

#[test]
fn version_requirements_belong_to_the_caller() {
    use agent_cli_maintenance::{Requirements, Version, verify};

    for (agent, id, target) in [
        ("codex", "codex", providers::CODEX),
        ("claude", "claude-code", providers::CLAUDE_CODE),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = host(temp.path(), agent);
        // A version below the former provider floor still passes without caller requirements.
        host.vars
            .insert("MAINTENANCE_FIXTURE_VERSION".into(), "0.1.0".into());
        let result = verify(&host, target, &Requirements::default()).unwrap();
        assert!(result.minimum.is_none());
        assert!(result.meets_minimum.is_none());
        assert!(result.satisfies_requirements());
        let json = invoke(&host, "verify", id, true);
        assert!(json["minimum"].is_null());
        assert!(json["meets_minimum"].is_null());
        assert_eq!(invoke(&host, "install-plan", id, true)["action"], "ready");
        let installed = invoke(&host, "install", id, true);
        assert!(installed["after"]["minimum"].is_null());
        assert!(installed["after"]["meets_minimum"].is_null());

        for (minimum, satisfied) in [("0.0.1", true), ("9.0.0", false)] {
            let result = verify(
                &host,
                target,
                &Requirements {
                    minimum: Some(Version::parse(minimum).unwrap()),
                    ..Requirements::default()
                },
            )
            .unwrap();
            assert_eq!(result.meets_minimum, Some(satisfied));
            assert_eq!(result.satisfies_requirements(), satisfied);
            let output = command(&host)
                .args(["verify", id, "--minimum", minimum])
                .output()
                .unwrap();
            let json: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(output.status.success(), satisfied, "{json}");
            assert_eq!(json["minimum"], minimum);
            assert_eq!(json["meets_minimum"], satisfied);
        }
        let output = command(&host)
            .args(["verify", id, "--channel-version", "9.0.0"])
            .output()
            .unwrap();
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!output.status.success(), "{json}");
        assert!(json["minimum"].is_null());
        assert_eq!(json["channel_status"], "behind");
    }
}

#[test]
fn native_login_rechecks_status_and_reuses_authentication_for_both_providers() {
    for (agent, id) in [("codex", "codex"), ("claude", "claude-code")] {
        let temp = tempfile::tempdir().unwrap();
        let host = host(temp.path(), agent);
        assert_eq!(
            invoke(&host, "auth-status", id, true)["authentication"],
            "required"
        );
        for _ in 0..2 {
            assert_eq!(
                invoke(&host, "login", id, true)["authentication"],
                "authenticated"
            );
        }
        assert_eq!(
            fs::read_to_string(temp.path().join("logins")).unwrap(),
            "attempt\n"
        );
    }
}

#[test]
fn unknown_and_failed_native_login_never_expose_provider_output() {
    for mode in ["unknown", "login-fails"] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = host(temp.path(), "claude");
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), mode.into());
        assert_eq!(
            invoke(&host, "login", "claude-code", false)["error"],
            "manual_login"
        );
        assert_eq!(temp.path().join("logins").exists(), mode == "login-fails");
    }
}

#[test]
fn host_environment_and_home_are_used_by_version_probes() {
    if std::env::var_os("MAINTENANCE_ENV_TEST_CHILD").is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "host_environment_and_home_are_used_by_version_probes",
                "--nocapture",
            ])
            .env("MAINTENANCE_ENV_TEST_CHILD", "1")
            .env("MAINTENANCE_AMBIENT_SECRET", "must-not-reach-the-provider")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let mut host = host(temp.path(), "codex");
    host.vars
        .insert("MAINTENANCE_FIXTURE_MODE".into(), "environment".into());
    host.vars.insert(
        "MAINTENANCE_FIXTURE_HOME".into(),
        temp.path().to_string_lossy().into_owned().into(),
    );
    // These supplied values must be normalized to HostEnv.home, just as for installation/login.
    host.vars.insert("HOME".into(), "incorrect-home".into());
    host.vars
        .insert("USERPROFILE".into(), "incorrect-profile".into());
    assert_eq!(
        agent_cli_maintenance::inspect(&host, providers::CODEX)
            .unwrap()
            .version
            .to_string(),
        "0.174.0"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn blocking_apis_work_via_spawn_blocking() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path(), "codex");
    let inspected = tokio::task::spawn_blocking(move || {
        agent_cli_maintenance::inspect(&host, providers::CODEX)
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(inspected.version.to_string(), "0.174.0");
}

fn native_claude(home: &Path) -> HostEnv {
    let name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let bin = home.join(".local/bin");
    let versions = home.join(".local/share/claude/versions");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&versions).unwrap();
    #[cfg(unix)]
    {
        fs::copy(common::fixture_binary(), versions.join("fixture")).unwrap();
        std::os::unix::fs::symlink(versions.join("fixture"), bin.join(name)).unwrap();
    }
    #[cfg(windows)]
    fs::copy(common::fixture_binary(), bin.join(name)).unwrap();
    HostEnv {
        home: home.into(),
        vars: [("PATH".into(), bin.as_os_str().to_owned())].into(),
    }
}

#[test]
fn native_guarded_update_and_minimum_verification_use_the_selected_installation() {
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let plan = invoke(&host, "plan", "claude-code", true);
    assert_eq!(plan["plan"]["automatic"], true);
    let output = command(&host)
        .args(["update", "claude-code", "--expect-target", "stale-key"])
        .output()
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"],
        "target_changed"
    );
    assert!(!temp.path().join("updated").exists());
    let output = command(&host)
        .args(["verify", "claude-code", "--minimum", "2.1.90"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["meets_minimum"],
        false
    );
    let output = command(&host)
        .args([
            "update",
            "claude-code",
            "--expect-target",
            plan["target_key"].as_str().unwrap(),
            "--minimum",
            "2.1.90",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["after"]["installation"]["version"],
        "2.1.90"
    );
}

/// Even a failing regression must clean up its fixture tree instead of leaking local processes.
#[cfg(unix)]
struct ClientGuard {
    child: Option<std::process::Child>,
    home: std::path::PathBuf,
    confirmed: bool,
}

#[cfg(unix)]
impl Drop for ClientGuard {
    fn drop(&mut self) {
        if !self.confirmed
            && let Ok(pid) = fs::read_to_string(self.home.join("updater-pid"))
            && let Ok(pid) = pid.parse::<i32>()
        {
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(unix)]
#[test]
fn sigterm_cleans_up_the_owned_update_tree_before_releasing_the_lock() {
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };
    use std::{
        thread,
        time::{Duration, Instant},
    };
    for (operation, mode, provider_signal, expected_error) in [
        ("update", "hold", None, "shutdown"),
        ("update", "hold-final-probe", None, "shutdown"),
        ("inspect", "hold-probe", None, "shutdown"),
        ("verify", "hold-probe", None, "shutdown"),
        ("install-plan", "hold-probe", None, "shutdown"),
        ("install", "hold-probe", None, "shutdown"),
        ("install", "hold-status", None, "shutdown"),
        ("auth-status", "hold-status", None, "shutdown"),
        ("login-plan", "hold-status", None, "shutdown"),
        ("login", "hold-login", None, "shutdown"),
        (
            "auth-status",
            "hold-status",
            Some(Signal::SIGTERM),
            "failed",
        ),
        (
            "auth-status",
            "hold-status",
            Some(Signal::SIGKILL),
            "failed",
        ),
        ("install", "hold-status", Some(Signal::SIGTERM), "failed"),
        ("login", "hold-login", Some(Signal::SIGTERM), "failed"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = native_claude(temp.path());
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), mode.into());
        let child = command(&host)
            .args([operation, "claude-code"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = ClientGuard {
            child: Some(child),
            home: temp.path().into(),
            confirmed: false,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !temp.path().join("tree-ready").exists() {
            assert!(Instant::now() < deadline, "updater failed to start");
            thread::sleep(Duration::from_millis(10));
        }
        if ["update", "install", "login"].contains(&operation) {
            assert_eq!(
                invoke(&host, "update", "claude-code", false)["error"],
                "busy"
            );
        }
        let pid = if provider_signal.is_some() {
            fs::read_to_string(temp.path().join("updater-pid"))
                .unwrap()
                .parse()
                .unwrap()
        } else {
            client.child.as_ref().unwrap().id() as i32
        };
        kill(
            Pid::from_raw(pid),
            provider_signal.unwrap_or(Signal::SIGTERM),
        )
        .unwrap();
        while client.child.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "SIGTERM cleanup did not finish");
            thread::sleep(Duration::from_millis(10));
        }
        let output = client.child.take().unwrap().wait_with_output().unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["error"],
            expected_error
        );
        if expected_error == "shutdown" {
            assert_eq!(
                serde_json::from_slice::<Value>(&output.stdout).unwrap()["reason"],
                "stopping"
            );
        }
        for file in ["updater-pid", "helper-pid"] {
            let pid = fs::read_to_string(temp.path().join(file))
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(
                kill(Pid::from_raw(pid), None),
                Err(nix::errno::Errno::ESRCH)
            );
        }
        client.confirmed = true;
        host.vars
            .remove(std::ffi::OsStr::new("MAINTENANCE_FIXTURE_MODE"));
        invoke(&host, "update", "claude-code", true);
    }
}

#[cfg(unix)]
#[test]
fn sigterm_during_synchronous_progress_is_retained_between_phases() {
    use agent_cli_maintenance::{Error, Phase, Requirements, shutdown::ShutdownError};
    use std::{
        thread,
        time::{Duration, Instant},
    };
    if let Some(stage) = std::env::var_os("MAINTENANCE_PHASE_STAGE") {
        let home = std::path::PathBuf::from(std::env::var_os("MAINTENANCE_PHASE_HOME").unwrap());
        let host = HostEnv {
            home: home.clone(),
            vars: [("PATH".into(), home.join(".local/bin").into_os_string())].into(),
        };
        let pause = || {
            fs::write(home.join("phase-ready"), "ready").unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while !home.join("resume").exists() {
                assert!(
                    Instant::now() < deadline,
                    "progress callback was not released"
                );
                thread::sleep(Duration::from_millis(5));
            }
        };
        let result = if stage == "install-verifying" {
            agent_cli_maintenance::install(
                &host,
                providers::CLAUDE_CODE,
                &Requirements::default(),
                true,
                |phase| {
                    if phase == agent_cli_maintenance::CliInstallPhase::Verifying {
                        pause();
                    }
                },
            )
            .map(|_| ())
        } else {
            agent_cli_maintenance::update(
                &host,
                providers::CLAUDE_CODE,
                &Requirements::default(),
                true,
                |phase| {
                    let current = match phase {
                        Phase::Inspect => "inspect",
                        Phase::Update => "update",
                        Phase::Verify => "verify",
                    };
                    if stage == current {
                        pause();
                    }
                },
            )
            .map(|_| ())
        };
        assert!(
            matches!(&result, Err(error) if matches!(error.root(), Error::Shutdown(ShutdownError::Stopping))),
            "{result:?}"
        );
        assert_eq!(home.join("updated").exists(), stage == "verify");
        return;
    }
    for stage in ["inspect", "update", "verify", "install-verifying"] {
        let temp = tempfile::tempdir().unwrap();
        native_claude(temp.path());
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sigterm_during_synchronous_progress_is_retained_between_phases",
                "--nocapture",
            ])
            .env("MAINTENANCE_PHASE_STAGE", stage)
            .env("MAINTENANCE_PHASE_HOME", temp.path())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = ClientGuard {
            child: Some(child),
            home: temp.path().into(),
            confirmed: false,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while !temp.path().join("phase-ready").exists() {
            assert!(Instant::now() < deadline, "{stage} callback did not start");
            thread::sleep(Duration::from_millis(5));
        }
        nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(client.child.as_ref().unwrap().id() as i32),
            nix::sys::signal::Signal::SIGTERM,
        )
        .unwrap();
        // The calling thread remains blocked here while the independent signal driver latches it.
        thread::sleep(Duration::from_millis(100));
        fs::write(temp.path().join("resume"), "resume").unwrap();
        while client.child.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "{stage} cancellation did not return"
            );
            thread::sleep(Duration::from_millis(5));
        }
        let output = client.child.take().unwrap().wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{stage}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        client.confirmed = true;
    }
}

#[cfg(unix)]
#[test]
fn an_independently_terminated_embedded_auth_probe_does_not_close_the_host() {
    use agent_cli_maintenance::{Error, shutdown::Shutdown};
    use std::{
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    let mut host = host(temp.path(), "claude");
    host.vars
        .insert("MAINTENANCE_FIXTURE_MODE".into(), "hold-status".into());
    let shutdown = Arc::new(Shutdown::default());
    let gate = shutdown.clone();
    let worker = thread::spawn(move || {
        agent_cli_maintenance::auth_status_with_shutdown(&host, providers::CLAUDE_CODE, &gate)
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !temp.path().join("tree-ready").exists() {
        assert!(
            Instant::now() < deadline,
            "authentication probe failed to start"
        );
        thread::sleep(Duration::from_millis(5));
    }
    let pid = fs::read_to_string(temp.path().join("updater-pid"))
        .unwrap()
        .parse()
        .unwrap();
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(pid),
        nix::sys::signal::Signal::SIGTERM,
    )
    .unwrap();
    let result = worker.join().unwrap();
    assert!(
        matches!(result, Err(Error::Message(ref message)) if message.contains("authentication command terminated by signal")),
        "{result:?}"
    );
    assert!(!shutdown.is_closing());
    shutdown.wait(Instant::now()).unwrap();
    let admission = shutdown
        .admit()
        .expect("the host still admits work after a child command fails");
    admission.confirm();
    for file in ["updater-pid", "helper-pid"] {
        let pid = fs::read_to_string(temp.path().join(file))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
            Err(nix::errno::Errno::ESRCH)
        );
    }
}

#[test]
fn install_planning_and_execution_share_caller_requirements() {
    use agent_cli_maintenance::{CliInstallAction, Requirements, Version, install_plan};
    for (agent, id, target) in [
        ("codex", "codex", providers::CODEX),
        ("claude", "claude-code", providers::CLAUDE_CODE),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let host = host(temp.path(), agent);
        for option in ["--minimum", "--channel-version"] {
            for (version, expected) in [
                ("0.0.1", CliInstallAction::Ready),
                ("9.0.0", CliInstallAction::Update),
            ] {
                let mut requirements = Requirements::default();
                if option == "--minimum" {
                    requirements.minimum = Some(Version::parse(version).unwrap());
                } else {
                    requirements.channel_version = Some(Version::parse(version).unwrap());
                }
                assert_eq!(
                    install_plan(&host, target, &requirements).unwrap().action,
                    expected
                );
                let planned = command(&host)
                    .args(["install-plan", id, option, version])
                    .output()
                    .unwrap();
                assert!(planned.status.success());
                let planned: Value = serde_json::from_slice(&planned.stdout).unwrap();
                assert_eq!(planned["action"], serde_json::to_value(expected).unwrap());
                let installed = command(&host)
                    .args(["install", id, option, version])
                    .output()
                    .unwrap();
                assert_eq!(
                    installed.status.success(),
                    expected == CliInstallAction::Ready
                );
                let installed: Value = serde_json::from_slice(&installed.stdout).unwrap();
                if expected == CliInstallAction::Update {
                    assert_eq!(installed["error"], "plan_changed");
                    assert_eq!(installed["plan"], planned);
                }
            }
        }
        let duplicate = command(&host)
            .args([
                "install-plan",
                id,
                "--minimum",
                "1.0.0",
                "--minimum",
                "2.0.0",
            ])
            .output()
            .unwrap();
        assert!(!duplicate.status.success());
    }
}

#[test]
fn install_planning_distinguishes_lock_contention_from_io_failure() {
    use agent_cli_maintenance::{CliInstallAction, Error, Maintenance, Requirements, install_plan};
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path(), "codex");
    let requirements = Requirements::default();
    assert_eq!(
        install_plan(&host, providers::CODEX, &requirements)
            .unwrap()
            .action,
        CliInstallAction::Ready
    );
    {
        let _guard = Maintenance::acquire(&host).unwrap();
        assert_eq!(invoke(&host, "login-plan", "codex", false)["error"], "busy");
        assert_eq!(
            install_plan(&host, providers::CODEX, &requirements)
                .unwrap()
                .action,
            CliInstallAction::Busy
        );
        assert_eq!(
            invoke(&host, "install-plan", "codex", true)["action"],
            "busy"
        );
    }
    assert_eq!(
        install_plan(&host, providers::CODEX, &requirements)
            .unwrap()
            .action,
        CliInstallAction::Ready
    );
    // Put a regular file where the state directory must be. This is deterministic on both
    // supported OSes, unlike chmod-based failures under administrators or root.
    let directory = if cfg!(target_os = "macos") {
        temp.path()
            .join("Library/Application Support/agent-cli-maintenance")
    } else if cfg!(windows) {
        temp.path().join("AppData/Local/agent-cli-maintenance")
    } else {
        temp.path().join(".local/state/agent-cli-maintenance")
    };
    fs::remove_file(directory.join("update.lock")).unwrap();
    assert_eq!(
        install_plan(&host, providers::CODEX, &requirements)
            .unwrap()
            .action,
        CliInstallAction::Ready
    );
    fs::create_dir(directory.join("update.lock")).unwrap();
    assert!(matches!(
        install_plan(&host, providers::CODEX, &requirements),
        Err(Error::Io(_))
    ));
    assert_eq!(
        invoke(&host, "install-plan", "codex", false)["error"],
        "failed"
    );
    fs::remove_dir(directory.join("update.lock")).unwrap();
    fs::remove_dir(&directory).unwrap();
    fs::write(directory, "not a directory").unwrap();
    assert!(matches!(
        install_plan(&host, providers::CODEX, &requirements),
        Err(Error::Io(_))
    ));
    let response = invoke(&host, "install-plan", "codex", false);
    assert_eq!(response["error"], "failed");
    assert!(response.get("action").is_none());
}

#[test]
fn embedded_update_binds_the_target_and_verifies_with_the_callers_requirements() {
    use agent_cli_maintenance::{
        Error, Maintenance, Phase, Requirements, Version, plan_update, shutdown::Shutdown,
    };
    use std::{sync::Arc, time::Instant};
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let key = plan_update(&host, providers::CLAUDE_CODE)
        .target_key
        .unwrap();
    let shutdown = Arc::new(Shutdown::default());
    let (_cancel, stopping) = tokio::sync::watch::channel(false);
    let mut guard = Maintenance::acquire(&host).unwrap();
    let stale = guard.update(
        providers::CLAUDE_CODE,
        &Requirements::default(),
        Some("stale"),
        &shutdown,
        stopping.clone(),
        |_| {},
    );
    assert!(matches!(stale, Err(Error::TargetChanged)));
    assert!(!temp.path().join("updated").exists());
    let mut phases = Vec::new();
    let result = guard
        .update(
            providers::CLAUDE_CODE,
            &Requirements {
                minimum: Some(Version::parse("9.0.0").unwrap()),
                ..Requirements::default()
            },
            Some(&key),
            &shutdown,
            stopping,
            |phase| {
                assert!(Maintenance::is_busy(&host).unwrap());
                assert!(
                    shutdown.wait(Instant::now()).is_err(),
                    "operation remains registered across callbacks"
                );
                phases.push(match phase {
                    Phase::Inspect => "inspect",
                    Phase::Update => "update",
                    Phase::Verify => "verify",
                });
            },
        )
        .unwrap();
    assert_eq!(phases, ["inspect", "update", "verify"]);
    assert_eq!(result.before.unwrap().version.to_string(), "2.1.89");
    assert_eq!(result.after.installation.version.to_string(), "2.1.90");
    assert!(!result.after.satisfies_requirements());
    shutdown.wait(Instant::now()).unwrap();
    assert!(Maintenance::is_busy(&host).unwrap());
    drop(guard);
    assert!(!Maintenance::is_busy(&host).unwrap());
}

#[test]
fn embedded_update_rechecks_the_target_after_the_update_callback() {
    use agent_cli_maintenance::{Error, Maintenance, Phase, Requirements, plan_update};
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let planned = plan_update(&host, providers::CLAUDE_CODE);
    let launcher = planned.installation.executable.unwrap();
    let (_cancel, stopping) = tokio::sync::watch::channel(false);
    let result = Maintenance::acquire(&host).unwrap().update(
        providers::CLAUDE_CODE,
        &Requirements::default(),
        planned.target_key.as_deref(),
        &Default::default(),
        stopping,
        |phase| {
            if matches!(phase, Phase::Update) {
                let replaced = launcher.with_extension("previous");
                fs::rename(&launcher, replaced).unwrap();
                fs::copy(common::fixture_binary(), &launcher).unwrap();
            }
        },
    );
    assert!(matches!(result, Err(Error::TargetChanged)), "{result:?}");
    assert!(!temp.path().join("updated").exists());
}

#[test]
fn embedded_update_honors_cancellation_and_closed_admission_between_phases() {
    use agent_cli_maintenance::{
        Error, Maintenance, Phase, Requirements, plan_update,
        shutdown::{Shutdown, ShutdownError},
    };
    use std::{sync::Arc, time::Instant};
    for stage in ["before", "inspect", "update", "verify"] {
        for close in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let host = native_claude(temp.path());
            let key = plan_update(&host, providers::CLAUDE_CODE)
                .target_key
                .unwrap();
            let shutdown = Arc::new(Shutdown::default());
            let (cancel, stopping) = tokio::sync::watch::channel(false);
            let stop = || {
                if close {
                    shutdown.close();
                } else {
                    cancel.send_replace(true);
                }
            };
            if stage == "before" {
                stop();
            }
            let result = Maintenance::acquire(&host).unwrap().update(
                providers::CLAUDE_CODE,
                &Requirements::default(),
                Some(&key),
                &shutdown,
                stopping,
                |phase| {
                    if stage
                        == match phase {
                            Phase::Inspect => "inspect",
                            Phase::Update => "update",
                            Phase::Verify => "verify",
                        }
                    {
                        stop();
                    }
                },
            );
            assert!(
                matches!(&result, Err(error) if matches!(error.root(), Error::Shutdown(ShutdownError::Stopping))),
                "{stage}: {result:?}"
            );
            assert_eq!(temp.path().join("updated").exists(), stage == "verify");
            shutdown.wait(Instant::now()).unwrap();
            assert!(!Maintenance::is_busy(&host).unwrap());
        }
    }
}

#[test]
fn embedded_maintenance_cancels_owned_children_during_both_probes_and_execution() {
    use agent_cli_maintenance::{
        Error, Maintenance, Requirements, plan_update,
        shutdown::{Shutdown, ShutdownError},
    };
    use std::{
        sync::{Arc, mpsc},
        thread,
        time::{Duration, Instant},
    };
    for (operation, mode) in [
        ("update", "hold-probe"),
        ("update", "hold"),
        ("update", "hold-final-probe"),
        ("install", "hold-probe"),
        ("install", "hold-second-probe"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = native_claude(temp.path());
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), mode.into());
        let key = plan_update(&host, providers::CLAUDE_CODE)
            .target_key
            .unwrap();
        let shutdown = Arc::new(Shutdown::default());
        let (cancel, stopping) = tokio::sync::watch::channel(false);
        let gate = shutdown.clone();
        let worker_host = host.clone();
        let (done, result) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut guard = Maintenance::acquire(&worker_host).unwrap();
            let result = if operation == "update" {
                guard
                    .update(
                        providers::CLAUDE_CODE,
                        &Requirements::default(),
                        Some(&key),
                        &gate,
                        stopping,
                        |_| {},
                    )
                    .map(|_| ())
            } else {
                guard
                    .install(
                        providers::CLAUDE_CODE,
                        &Requirements::default(),
                        &gate,
                        stopping,
                        |_| {},
                    )
                    .map(|_| ())
            };
            done.send(result).unwrap();
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while !temp.path().join("tree-ready").exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        let ready = temp.path().join("tree-ready").exists();
        cancel.send_replace(true);
        let result = result
            .recv_timeout(Duration::from_secs(10))
            .expect("bounded cancellation and cleanup");
        worker.join().unwrap();
        assert!(ready, "{mode}: provider did not start");
        assert!(
            matches!(&result, Err(error) if matches!(error.root(), Error::Shutdown(ShutdownError::Stopping))),
            "{mode}: {result:?}"
        );
        shutdown.wait(Instant::now()).unwrap();
        assert!(!Maintenance::is_busy(&host).unwrap());
        #[cfg(unix)]
        for file in ["updater-pid", "helper-pid"] {
            let pid = fs::read_to_string(temp.path().join(file))
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(
                nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
                Err(nix::errno::Errno::ESRCH)
            );
        }
    }
}

#[test]
fn facade_preserves_caller_requirements_in_sync_and_async_hosts() {
    use agent_cli_maintenance::{MaintenanceClient, OperationOptions, Version};
    let temp = tempfile::tempdir().unwrap();
    let client = MaintenanceClient::new(host(temp.path(), "codex"));
    let mut options = OperationOptions::default();
    assert!(
        client
            .verify(providers::CODEX, &options)
            .unwrap()
            .satisfies_requirements()
    );
    options.requirements.minimum = Some(Version::new(99, 0, 0));
    assert!(
        !client
            .verify(providers::CODEX, &options)
            .unwrap()
            .satisfies_requirements()
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let handle = client
            .spawn(options, |client, options| {
                client.verify(providers::CODEX, options)
            })
            .unwrap();
        assert!(!handle.wait().await.unwrap().satisfies_requirements());
    });
}

#[test]
fn facade_cancellation_and_deadlines_wait_for_cleanup() {
    use agent_cli_maintenance::{
        Error, MaintenanceClient, OperationOptions, shutdown::ShutdownError,
    };
    use std::time::{Duration, Instant};
    for cancel in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = host(temp.path(), "codex");
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), "hold-probe".into());
        let client = MaintenanceClient::new(host);
        let mut options = OperationOptions::default();
        options.timeouts.probe = Duration::from_secs(20);
        if !cancel {
            options.timeouts.total = Some(Duration::from_millis(100));
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let error = runtime.block_on(async {
            let handle = client
                .spawn(options, |client, options| {
                    client.inspect(providers::CODEX, options)
                })
                .unwrap();
            if cancel {
                tokio::time::sleep(Duration::from_millis(100)).await;
                handle.cancel();
            }
            handle.wait().await.unwrap_err()
        });
        if cancel {
            assert!(matches!(
                error.root(),
                Error::Shutdown(ShutdownError::Stopping)
            ));
        } else {
            assert!(matches!(
                error.response().category,
                agent_cli_maintenance::ErrorCategory::Timeout
            ));
        }
        client.close();
        client
            .wait_closed(Instant::now() + Duration::from_secs(1))
            .unwrap();
    }
}

#[cfg(unix)]
#[test]
fn process_environment_keeps_unrelated_non_unicode_values() {
    use std::os::unix::ffi::OsStringExt;
    let temp = tempfile::tempdir().unwrap();
    let mut host = host(temp.path(), "codex");
    host.vars.insert(
        "UNRELATED_BINARY_VALUE".into(),
        std::ffi::OsString::from_vec(vec![255]),
    );
    let result = invoke(&host, "inspect", "codex", true);
    assert_eq!(result["version"], "0.174.0");
}

#[test]
fn stdin_cancellation_returns_a_structured_response_after_cleanup() {
    use std::{
        io::Write,
        process::Stdio,
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    let mut host = host(temp.path(), "codex");
    host.vars
        .insert("MAINTENANCE_FIXTURE_MODE".into(), "hold-probe".into());
    let mut child = command(&host)
        .args(["inspect", "codex", "--cancel-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    child.stdin.take().unwrap().write_all(b"cancel\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("stdin cancellation did not complete");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let output = child.wait_with_output().unwrap();
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["error"], "shutdown");
    assert_eq!(result["reason"], "stopping");
}

#[test]
fn total_deadline_prevents_mutation_after_a_slow_progress_callback() {
    use agent_cli_maintenance::{Error, Maintenance, MaintenanceClient, OperationOptions, Phase};
    use std::time::Duration;
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let client = MaintenanceClient::new(host.clone());
    let mut options = OperationOptions::default();
    options.timeouts.total = Some(Duration::from_millis(50));
    let error = client
        .update(providers::CLAUDE_CODE, &options, |phase| {
            if matches!(phase, Phase::Inspect) {
                std::thread::sleep(Duration::from_millis(100));
            }
        })
        .unwrap_err();
    assert!(matches!(error.root(), Error::TimedOut));
    assert!(!temp.path().join("updated").exists());
    assert!(!Maintenance::is_busy(&host).unwrap());
}

// Linux permits these byte paths; APFS rejects their creation. The binary unit test
// still checks fallible path serialization on all Unix platforms.
#[cfg(target_os = "linux")]
#[test]
fn non_unicode_executable_paths_return_json_errors_instead_of_panicking() {
    use std::os::unix::{ffi::OsStringExt, fs::PermissionsExt};
    let temp = tempfile::tempdir().unwrap();
    let path = temp
        .path()
        .join(std::ffi::OsString::from_vec(b"cli-\xff".to_vec()));
    fs::write(&path, "#!/bin/sh\necho codex-cli 0.1.0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let host = HostEnv {
        home: temp.path().into(),
        vars: [("AGENT_CLI_CODEX_PATH".into(), path.into_os_string())].into(),
    };
    for extra in [None, Some("--cancel-stdin")] {
        for operation in ["inspect", "verify", "plan"] {
            let mut command = command(&host);
            command.args([operation, "codex"]);
            if let Some(flag) = extra {
                command.arg(flag);
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(1));
            let response: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(response["error"], "failed");
            assert!(
                response["detail"]
                    .as_str()
                    .unwrap()
                    .starts_with("cannot encode maintenance response:")
            );
        }
    }
}

#[test]
fn planned_updates_freeze_requirements_and_reject_replaced_targets_without_locking_confirmation() {
    use agent_cli_maintenance::{
        Error, ExecutionOptions, Maintenance, MaintenanceClient, OperationOptions, Version,
    };
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let client = MaintenanceClient::new(host.clone());
    let mut options = OperationOptions::default();
    options.requirements.minimum = Some(Version::new(99, 0, 0));
    let prepared = {
        let name = format!("Runtime adapter {}", std::process::id());
        client
            .prepare_update(
                agent_cli_maintenance::Target {
                    name: &name,
                    ..providers::CLAUDE_CODE
                },
                &options,
            )
            .unwrap()
    };
    options.requirements.minimum = None;
    assert_eq!(
        prepared.requirements().minimum,
        Some(Version::new(99, 0, 0))
    );
    drop(Maintenance::acquire(&host).unwrap()); // User confirmation never retains the lock.
    let changed = client
        .prepare_update(providers::CLAUDE_CODE, &options)
        .unwrap();
    let updated = prepared
        .execute(ExecutionOptions::default(), |_| {})
        .unwrap();
    assert!(!updated.after.satisfies_requirements());
    // A replacement at the same pathname invalidates the other plan.
    let executable = changed.plan().installation.executable.as_ref().unwrap();
    let replacement = executable.with_extension("replacement");
    fs::copy(common::fixture_binary(), &replacement).unwrap();
    fs::remove_file(executable).unwrap();
    fs::rename(replacement, executable).unwrap();
    fs::remove_file(temp.path().join("updated")).unwrap();
    assert!(matches!(
        changed
            .execute(ExecutionOptions::default(), |_| {})
            .unwrap_err()
            .root(),
        Error::TargetChanged
    ));
    assert!(!temp.path().join("updated").exists());
    client.close();
    assert!(
        client
            .prepare_update(providers::CLAUDE_CODE, &options)
            .is_err()
    );
}

#[test]
fn host_gate_closure_cancels_native_work_and_waits_for_cleanup() {
    use agent_cli_maintenance::{
        Error, Maintenance, MaintenanceClient, OperationOptions,
        shutdown::{Shutdown, ShutdownError},
    };
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    let mut host = native_claude(temp.path());
    host.vars
        .insert("MAINTENANCE_FIXTURE_MODE".into(), "hold".into());
    let parent = Arc::new(Shutdown::default());
    let client = MaintenanceClient::with_shutdown(host.clone(), parent.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let operation = client
            .spawn(OperationOptions::default(), |client, options| {
                client.update(providers::CLAUDE_CODE, options, |_| {})
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !temp.path().join("tree-ready").exists() {
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        parent.close();
        client
            .shutdown(Instant::now() + Duration::from_secs(10))
            .await
            .unwrap();
        assert!(matches!(
            operation.wait().await.unwrap_err().root(),
            Error::Shutdown(ShutdownError::Stopping)
        ));
    });
    parent
        .wait(Instant::now() + Duration::from_secs(1))
        .unwrap();
    drop(Maintenance::acquire(&host).unwrap());
}

#[test]
fn prepared_updates_cannot_bypass_manual_decisions_or_a_closed_client() {
    use agent_cli_maintenance::{
        Error, ExecutionOptions, MaintenanceClient, OperationOptions, shutdown::ShutdownError,
    };
    let manual_home = tempfile::tempdir().unwrap();
    let manual = MaintenanceClient::new(host(manual_home.path(), "codex"));
    let prepared = manual
        .prepare_update(providers::CODEX, &OperationOptions::default())
        .unwrap();
    assert!(matches!(
        prepared
            .execute(ExecutionOptions::default(), |_| {})
            .unwrap_err()
            .root(),
        Error::Manual(_)
    ));
    let home = tempfile::tempdir().unwrap();
    let client = MaintenanceClient::new(native_claude(home.path()));
    let prepared = client
        .prepare_update(providers::CLAUDE_CODE, &OperationOptions::default())
        .unwrap();
    client.request_shutdown();
    assert!(matches!(
        prepared
            .execute(ExecutionOptions::default(), |_| {})
            .unwrap_err()
            .root(),
        Error::Shutdown(ShutdownError::Stopping)
    ));
    assert!(!home.path().join("updated").exists());
}

#[test]
fn probe_diagnostics_keep_typed_causes_and_operation_stages() {
    use agent_cli_maintenance::{CliProbeError, Error, MaintenanceClient, OperationOptions, Stage};
    for (mode, kind) in [
        ("invalid-version", "version_invalid"),
        ("oversized-version", "version_output_too_large"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = native_claude(temp.path());
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), mode.into());
        let client = MaintenanceClient::new(host);
        let error = client
            .inspect(providers::CLAUDE_CODE, &OperationOptions::default())
            .unwrap_err();
        assert!(matches!(error.stage(), Some(Stage::Inspect)));
        assert!(matches!(
            error.root(),
            Error::Probe(
                CliProbeError::VersionInvalid { .. } | CliProbeError::VersionOutputTooLarge { .. }
            )
        ));
        let response = serde_json::to_value(error.response()).unwrap();
        assert_eq!(response["probe"]["kind"], kind);
        assert_eq!(response["probe"]["agent"], "Claude Code");
        let decoded: agent_cli_maintenance::ErrorResponse =
            serde_json::from_value(response).unwrap();
        assert!(decoded.probe.is_some());
        client.check_admission().unwrap();
    }
    for install in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = native_claude(temp.path());
        host.vars.insert(
            "MAINTENANCE_FIXTURE_MODE".into(),
            "invalid-final-version".into(),
        );
        let client = MaintenanceClient::new(host);
        let error = if install {
            client
                .install(providers::CLAUDE_CODE, &Default::default(), |phase| {
                    if phase == agent_cli_maintenance::CliInstallPhase::Verifying {
                        fs::write(temp.path().join("updated"), "ready").unwrap();
                    }
                })
                .unwrap_err()
        } else {
            client
                .prepare_update(providers::CLAUDE_CODE, &Default::default())
                .unwrap()
                .execute(Default::default(), |_| {})
                .unwrap_err()
        };
        assert!(temp.path().join("updated").exists());
        assert!(matches!(error.stage(), Some(Stage::Verify)), "{error:?}");
        assert!(
            matches!(
                error.root(),
                Error::Probe(CliProbeError::VersionInvalid { .. })
            ),
            "{error:?}"
        );
        assert_eq!(
            serde_json::to_value(error.response()).unwrap()["stage"],
            "verify"
        );
        client.check_admission().unwrap();
    }
}

#[test]
fn a_derived_environment_probe_obeys_shared_shutdown_and_confirms_cleanup() {
    use agent_cli_maintenance::{
        Error, MaintenanceClient, OperationOptions, shutdown::ShutdownError,
    };
    use std::time::{Duration, Instant};
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let client = MaintenanceClient::new(host.clone());
    let mut effective = host;
    effective
        .vars
        .insert("MAINTENANCE_FIXTURE_MODE".into(), "hold-probe".into());
    let derived = client.with_environment(effective);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let probe = derived
            .spawn(OperationOptions::default(), |client, options| {
                client.inspect(providers::CLAUDE_CODE, options)
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !temp.path().join("tree-ready").exists() {
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        client.shutdown(deadline).await.unwrap();
        assert!(matches!(
            probe.wait().await.unwrap_err().root(),
            Error::Shutdown(ShutdownError::Stopping)
        ));
        assert_eq!(derived.status().pending, 0);
        assert!(!derived.status().unconfirmed);
        assert_eq!(derived.check_admission(), Err(ShutdownError::Stopping));
    });
}

#[test]
fn final_install_verification_refusal_has_the_same_stage_as_its_probe() {
    use agent_cli_maintenance::{
        Cancellation, CliInstallPhase, Error, MaintenanceClient, OperationOptions, Stage,
        shutdown::{Shutdown, ShutdownError},
    };
    use std::sync::Arc;
    for closing in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let parent = Arc::new(Shutdown::default());
        let client = MaintenanceClient::with_shutdown(native_claude(temp.path()), parent.clone());
        let cancellation = Cancellation::default();
        let options = OperationOptions {
            cancellation: cancellation.clone(),
            ..Default::default()
        };
        let error = client
            .install(providers::CLAUDE_CODE, &options, |phase| {
                if phase == CliInstallPhase::Verifying {
                    if closing {
                        parent.close();
                    } else {
                        cancellation.cancel();
                    }
                }
            })
            .unwrap_err();
        assert!(matches!(
            error.root(),
            Error::Shutdown(ShutdownError::Stopping)
        ));
        assert!(matches!(error.stage(), Some(Stage::Verify)), "{error:?}");
        assert!(!client.status().unconfirmed);
    }
}

#[test]
fn remembered_launcher_detects_shadowing_and_missing_copies_without_mutation() {
    for (agent, id) in [("codex", "codex"), ("claude", "claude-code")] {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let a = home.join("a");
        let b = home.join("b");
        let file = agent_cli_maintenance::cli::executable_name(agent);
        for dir in [&a, &b] {
            fs::create_dir(dir).unwrap();
            fs::copy(common::fixture_binary(), dir.join(&file)).unwrap();
        }
        let host = HostEnv {
            home: home.to_owned(),
            vars: [
                ("PATH".into(), std::env::join_paths([&b, &a]).unwrap()),
                ("MAINTENANCE_FIXTURE_AGENT".into(), agent.into()),
            ]
            .into(),
        };
        for reason in ["mismatch", "missing"] {
            if reason == "missing" {
                fs::remove_file(a.join(&file)).unwrap();
            }
            for op in ["plan", "login"] {
                for stdin in [true, false] {
                    let mut cmd = command(&host);
                    cmd.args([op, id, "--remembered-launcher"])
                        .arg(a.join(&file));
                    if stdin {
                        cmd.arg("--cancel-stdin");
                    }
                    let output = cmd.output().unwrap();
                    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
                    assert!(!output.status.success(), "{response}");
                    assert_eq!(response["error"], "target_changed");
                    assert_eq!(response["launcher_change"]["reason"], reason);
                    assert_eq!(
                        response["launcher_change"]["selected"],
                        b.join(&file).to_str().unwrap()
                    );
                    assert!(response.get("target_key").is_none());
                }
            }
        }
        assert!(!home.join("logins").exists());
        assert!(!home.join("updated").exists());
    }
}

#[test]
fn remembered_discovery_keeps_normal_ownership_and_requires_a_fresh_binding() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let host = native_claude(home);
    let launcher = home
        .join(".local/bin")
        .join(agent_cli_maintenance::cli::executable_name("claude"));
    let plan = || {
        let result = command(&host)
            .args(["plan", "claude-code", "--remembered-launcher"])
            .arg(&launcher)
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert!(result.status.success(), "{value}");
        assert_eq!(value["plan"]["automatic"], true);
        value["target_key"].as_str().unwrap().to_owned()
    };
    let update = |key: &str| {
        let result = command(&host)
            .args(["update", "claude-code", "--expect-target", key])
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };
    let stale = plan();
    let target = launcher.canonicalize().unwrap();
    let replacement = target.with_extension("new");
    fs::copy(common::fixture_binary(), &replacement).unwrap();
    fs::rename(replacement, &target).unwrap();
    assert_eq!(update(&stale)["error"], "target_changed");
    assert!(!home.join("updated").exists());
    let after = update(&plan());
    assert_eq!(after["after"]["installation"]["version"], "2.1.90");
    assert_eq!(
        invoke(&host, "inspect", "claude-code", true)["executable"],
        launcher.to_str().unwrap()
    );

    let mut pinned = host.clone();
    pinned
        .vars
        .insert("AGENT_CLI_CLAUDE_PATH".into(), launcher.as_os_str().into());
    let result = command(&pinned)
        .args(["plan", "claude-code", "--remembered-launcher"])
        .arg(&launcher)
        .output()
        .unwrap();
    let value: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["plan"]["reason"], "custom_path");
    assert!(value["target_key"].is_null());
}

#[test]
fn resolve_uses_host_directories_without_leaking_the_environment_or_running_the_cli() {
    for (agent, id) in [("codex", "codex"), ("claude", "claude-code")] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = host(temp.path(), agent);
        let launcher = host
            .vars
            .remove(std::ffi::OsStr::new(
                providers::get(id).unwrap().cli.override_variable,
            ))
            .unwrap();
        host.vars
            .insert("PRIVATE_VALUE".into(), "private-marker".into());
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), "invalid-version".into());
        let output = command(&host)
            .args(["resolve", id, "--search-dir"])
            .arg(&host.home)
            .arg("--remembered-launcher")
            .arg(&launcher)
            .output()
            .unwrap();
        let facts: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{facts}");
        assert_eq!(facts["executable"], launcher.to_str().unwrap());
        assert_eq!(facts["path_prepend"][0], host.home.to_str().unwrap());
        assert_eq!(facts["problem"], Value::Null);
        assert!(facts["node"].is_null());
        assert!(!facts.to_string().contains("private-marker"));
        assert!(
            !command(&host)
                .args(["resolve", id, "--search-dir", "relative"])
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn capabilities_report_native_installer_support_for_the_build_target() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path(), "codex");
    let platform = (std::env::consts::OS, std::env::consts::ARCH);
    let supported = matches!(
        platform,
        ("macos", "x86_64" | "aarch64") | ("windows", "x86_64")
    );
    for id in ["codex", "claude-code"] {
        let caps = invoke(&host, "capabilities", id, true);
        assert_eq!(caps["os"], platform.0);
        assert_eq!(caps["arch"], platform.1);
        assert_eq!(caps["bundled"], supported);
        assert_eq!(
            caps["operations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|op| op == "install"),
            supported
        );
        let recipe = providers::get(id).unwrap().recipe.unwrap().first_install;
        assert_eq!(recipe.is_some(), supported);
        if platform.0 == "macos" && supported {
            use agent_cli_maintenance::recipe::InstallerKind;
            let installer = recipe.unwrap();
            let expected = if id == "codex" {
                InstallerKind::Shell
            } else {
                InstallerKind::Bash
            };
            assert_eq!(installer.kind, expected);
            assert!(installer.url.ends_with(".sh"));
        }
    }
}

#[test]
fn check_reports_independent_facts_without_launching_maintenance() {
    for (agent, id) in [("codex", "codex"), ("claude", "claude-code")] {
        let temp = tempfile::tempdir().unwrap();
        let host = host(temp.path(), agent);
        let caps = invoke(&host, "capabilities", id, true);
        assert_eq!(caps["protocol_version"], 2);
        assert_eq!(caps["interactive_login"], false);
        let operations = caps["operations"].as_array().unwrap();
        assert!(operations.iter().any(|op| op == "check"));
        assert_eq!(
            operations.iter().any(|op| op == "install"),
            providers::get(id)
                .unwrap()
                .recipe
                .unwrap()
                .first_install
                .is_some()
        );
        let result = invoke(&host, "check", id, true);
        assert_eq!(result["action"], "ready");
        assert_eq!(result["manual_reason"], "custom_path");
        assert_eq!(result["can_update"], false);
        assert_eq!(result["authentication"], "required");
        assert_eq!(
            result["launch"]["executable"],
            result["verification"]["installation"]["executable"]
        );
        assert!(result.get("target_key").is_none());
        let output = command(&host)
            .args(["check", id, "--cancel-stdin", "--minimum", "99.0.0"])
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{result}");
        assert_eq!(result["action"], "update");
        assert_eq!(result["verification"]["meets_minimum"], false);
        assert_eq!(result["authentication"], "required");
        let output = command(&host)
            .args(["check", id])
            .env("MAINTENANCE_FIXTURE_MODE", "invalid-version")
            .output()
            .unwrap();
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["action"], "repair");
        assert_eq!(result["probe"]["kind"], "version_invalid");
        assert!(result["authentication"].is_null());
        let _guard = agent_cli_maintenance::Maintenance::acquire(&host).unwrap();
        assert_eq!(invoke(&host, "check", id, false)["error"], "busy");
        for marker in ["updated", "logins", "authorized"] {
            assert!(!temp.path().join(marker).exists());
        }
    }
}

#[test]
fn json_budget_overrides_reach_both_signal_and_stdin_operations() {
    for (agent, id) in [("codex", "codex"), ("claude", "claude-code")] {
        let temp = tempfile::tempdir().unwrap();
        let mut host = host(temp.path(), agent);
        assert_eq!(
            invoke(&host, "capabilities", id, true)["native_timeouts"],
            true
        );
        host.vars
            .insert("MAINTENANCE_FIXTURE_MODE".into(), "hold-probe".into());
        for cancel_stdin in [false, true] {
            for (flag, total) in [("--probe-timeout-ms", false), ("--total-timeout-ms", true)] {
                let mut cli = command(&host);
                cli.args(["inspect", id, flag, "80", "--cleanup-timeout-ms", "5000"]);
                if cancel_stdin {
                    cli.arg("--cancel-stdin");
                }
                let output = cli.output().unwrap();
                let value: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert!(!output.status.success());
                assert_eq!(value["category"], "timeout", "{value}");
                if total {
                    assert_eq!(value["error"], "timed_out", "{value}");
                } else {
                    assert_eq!(value["probe"]["kind"], "version_timeout", "{value}");
                }
            }
        }
    }
}

#[test]
fn unsupported_or_malformed_budgets_are_request_errors() {
    let temp = tempfile::tempdir().unwrap();
    let host = host(temp.path(), "codex");
    for args in [
        vec!["--download-stall-timeout-ms", "0"],
        vec![
            "--download-stall-timeout-ms",
            "1",
            "--download-stall-timeout-ms",
            "1",
        ],
        vec!["--install-timeout-ms", "0"],
        vec!["--install-timeout-ms", "-1"],
        vec!["--total-timeout-ms", "4294967296"],
        vec!["--cleanup-timeout-ms", "1.2"],
        vec!["--update-timeout-ms", "30"],
        vec!["--install-timeout-ms", "30", "--install-timeout-ms", "40"],
    ] {
        let output = command(&host)
            .args(["install", "codex"])
            .args(args)
            .output()
            .unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["category"], "invalid_input", "{value}");
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn restoring_a_second_copy_guards_login_planning_update_and_reinspection() {
    use agent_cli_maintenance::cli::executable_name;
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut host = native_claude(home);
    let name = executable_name("claude");
    let first = home.join("first");
    fs::create_dir_all(&first).unwrap();
    let second = home.join(".local/bin");
    let launcher = second.join(&name);
    let broken = first.join(&name);
    fs::write(&broken, "not an executable image").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&broken, fs::Permissions::from_mode(0o755)).unwrap();
    }
    host.vars.insert(
        "PATH".into(),
        std::env::join_paths([&first, &second]).unwrap(),
    );
    let inventory = invoke(&host, "discover", "claude-code", true);
    let candidates = inventory["candidates"].as_array().unwrap();
    assert_eq!(
        candidates[0]["launch"]["executable"],
        broken.to_str().unwrap()
    );
    assert_eq!(
        candidates[1]["launch"]["executable"],
        launcher.to_str().unwrap()
    );
    assert_eq!(candidates[1]["probe"]["status"], "not_requested");
    assert_eq!(candidates[1]["requires_pin"], false);
    assert!(!home.join("logins").exists() && !home.join("updated").exists());
    let dir = candidates[1]["search_dir"].as_str().unwrap();
    let saved = candidates[1]["launch"]["executable"].as_str().unwrap();
    let call = |op: &str, key: Option<&str>, ok: bool| {
        let mut cmd = command(&host);
        cmd.args([op, "claude-code", "--cancel-stdin", "--search-dir", dir]);
        if let Some(key) = key {
            cmd.args(["--expect-target", key]);
        } else {
            cmd.args(["--remembered-launcher", saved]);
        }
        let output = cmd.output().unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.success(), ok, "{value}");
        value
    };
    assert_eq!(call("check", None, true)["authentication"], "required");
    assert_eq!(call("login", None, true)["authentication"], "authenticated");
    fs::copy(common::fixture_binary(), &broken).unwrap();
    let plan = call("plan", None, true);
    assert_eq!(plan["executable"], saved);
    let key = plan["target_key"].as_str().unwrap();
    assert_eq!(
        call("update", Some(key), true)["after"]["installation"]["executable"],
        saved
    );
    assert_eq!(
        call("check", None, true)["verification"]["installation"]["version"],
        "2.1.90"
    );
    fs::remove_file(&launcher).unwrap();
    for op in ["check", "plan", "login"] {
        assert_eq!(
            call(op, None, false)["launcher_change"]["reason"],
            "missing"
        );
    }
    assert_eq!(call("update", Some(key), false)["error"], "target_changed");
    assert_eq!(
        fs::read_to_string(home.join("logins"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[cfg(windows)]
#[test]
fn discovery_explains_shadowed_shims_and_never_probes_orphaned_native_shims() {
    use agent_cli_maintenance::{
        CandidateProbe, LaunchProblem, MaintenanceClient, OperationOptions,
    };
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut codex = providers::CODEX;
    codex.cli.program = "isolated-codex";
    let mut claude = providers::CLAUDE_CODE;
    claude.cli.program = "isolated-claude";
    fs::copy(common::fixture_binary(), home.join("isolated-codex.exe")).unwrap();
    fs::write(
        home.join("isolated-codex.cmd"),
        "@echo off\r\necho codex-cli 1.0.0\r\n",
    )
    .unwrap();
    fs::write(home.join("isolated-claude.cmd"),"@echo off\r\necho ran > orphan-ran\r\n\"%~dp0node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe\" %*\r\n").unwrap();
    let client = MaintenanceClient::new(HostEnv {
        home: home.into(),
        vars: [
            ("PATH".into(), home.into()),
            ("MAINTENANCE_FIXTURE_AGENT".into(), "codex".into()),
        ]
        .into(),
    });
    let opts = OperationOptions::default();
    let found = client.discover(codex, &opts, true).unwrap().candidates;
    assert!(!found[0].requires_pin && found[1].requires_pin);
    assert!(matches!(&found[1].probe,CandidateProbe::Ok{version} if version.to_string()=="1.0.0"));
    let orphan = client.discover(claude, &opts, true).unwrap().candidates;
    assert_eq!(
        orphan[0].launch.problem,
        Some(LaunchProblem::BrokenLauncher)
    );
    assert!(matches!(orphan[0].probe, CandidateProbe::Unavailable));
    assert!(!home.join("orphan-ran").exists());
}

#[cfg(windows)]
#[test]
fn a_top_level_exe_cannot_hide_or_authorize_a_nested_native_npm_copy() {
    use agent_cli_maintenance::{CandidateProbe, MaintenanceClient, OperationOptions};
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut target = providers::CLAUDE_CODE;
    target.cli.program = "isolated-claude";
    let package = home.join("node_modules/@anthropic-ai/claude-code");
    fs::create_dir_all(package.join("bin")).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"name":"@anthropic-ai/claude-code","bin":{"isolated-claude":"bin/claude.exe"}}"#,
    )
    .unwrap();
    let outer = home.join("isolated-claude.exe");
    let nested = package.join("bin/claude.exe");
    fs::copy(common::fixture_binary(), &outer).unwrap();
    fs::copy(common::fixture_binary(), &nested).unwrap();
    let mut host = HostEnv {
        home: home.into(),
        vars: [("PATH".into(), home.into())].into(),
    };
    let client = MaintenanceClient::new(host.clone());
    let options = OperationOptions::default();
    for probe in [false, true] {
        let entries = client.discover(target, &options, probe).unwrap().candidates;
        assert_eq!(entries[0].launch.executable.as_ref(), Some(&outer));
        assert_eq!(entries[1].launch.executable.as_ref(), Some(&nested));
        assert!(!entries[0].requires_pin && entries[1].requires_pin);
        if probe {
            assert!(matches!(entries[1].probe, CandidateProbe::Ok { .. }));
        }
    }
    assert_eq!(
        client.resolve(target, &options, None).unwrap().executable,
        Some(outer)
    );
    host.vars
        .insert(target.cli.override_variable.into(), nested.into());
    let plan = agent_cli_maintenance::plan_update(&host, target);
    assert!(!plan.installation.plan.automatic && plan.target_key.is_none());
}

#[test]
fn host_owned_login_plan_binds_authentication_without_signing_in() {
    for (agent, id, args) in [
        ("codex", "codex", serde_json::json!(["login"])),
        (
            "claude",
            "claude-code",
            serde_json::json!(["auth", "login"]),
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let host = host(temp.path(), agent);
        let plan = invoke(&host, "login-plan", id, true);
        assert_eq!(plan["provider"], id);
        assert_eq!(plan["action"], "login", "{plan}");
        assert_eq!(plan["authentication"], "required");
        let cmd = &plan["command"];
        assert_eq!(cmd["args"], args);
        assert_eq!(cmd["cwd"], serde_json::json!(temp.path()));
        assert_eq!(cmd["path_prepend"][0], cmd["cwd"]);
        assert_eq!(
            cmd["path_append"][0],
            serde_json::json!(temp.path().join(".local/bin"))
        );
        let launcher = plan["launch"]["executable"].as_str().unwrap();
        assert_eq!(cmd["program"], launcher);
        let key = plan["target_key"].as_str().unwrap();
        let mut status = command(&host);
        status.args([
            "auth-status",
            id,
            "--remembered-launcher",
            launcher,
            "--expect-target",
            key,
        ]);
        for auth in ["required", "authenticated"] {
            if auth == "authenticated" {
                fs::write(temp.path().join("authorized"), "fixture").unwrap();
            }
            let output = status.output().unwrap();
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                serde_json::from_slice::<Value>(&output.stdout).unwrap()["authentication"],
                auth
            );
        }
        let done = invoke(&host, "login-plan", id, true);
        assert_eq!(done["action"], "authenticated");
        assert!(done["command"].is_null() && done["target_key"].is_null());
        assert!(!temp.path().join("logins").exists());
        let changed = status
            .env(
                if agent == "codex" {
                    "CODEX_HOME"
                } else {
                    "CLAUDE_CONFIG_DIR"
                },
                temp.path().join("other"),
            )
            .output()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&changed.stdout).unwrap()["error"],
            "target_changed"
        );
    }
}

#[test]
fn login_keys_are_distinct_from_update_keys_even_for_the_same_native_copy() {
    let temp = tempfile::tempdir().unwrap();
    let host = native_claude(temp.path());
    let login = invoke(&host, "login-plan", "claude-code", true);
    let update = invoke(&host, "plan", "claude-code", true);
    assert_eq!(login["command"]["program"], login["launch"]["resolved"]);
    for (operation, other) in [("auth-status", update), ("update", login)] {
        let result = command(&host)
            .args([
                operation,
                "claude-code",
                "--expect-target",
                other["target_key"].as_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stdout).unwrap()["error"],
            "target_changed"
        );
    }
    assert!(!temp.path().join("updated").exists());
}

#[test]
fn ambiguous_and_unavailable_login_plans_withhold_execution() {
    let temp = tempfile::tempdir().unwrap();
    let mut host = host(temp.path(), "claude");
    host.vars
        .insert("MAINTENANCE_FIXTURE_MODE".into(), "unknown".into());
    for action in ["manual", "unavailable"] {
        if action == "unavailable" {
            host.vars.insert(
                "AGENT_CLI_CLAUDE_PATH".into(),
                temp.path().join("missing").into_os_string(),
            );
        }
        let plan = invoke(&host, "login-plan", "claude-code", true);
        assert_eq!(plan["action"], action);
        assert!(plan["command"].is_null() && plan["target_key"].is_null());
    }
}

#[cfg(windows)]
#[test]
fn probe_key_rejects_windows_rewrite_with_restored_mtime() {
    use agent_cli_maintenance::{MaintenanceClient, OperationOptions};
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let target = providers::CODEX;
    let cli = home.join("codex.cmd");
    let script = "@echo off\r\necho codex-cli 1.2.3\r\n";
    fs::write(&cli, script).unwrap();
    let original = fs::metadata(&cli).unwrap().modified().unwrap();
    let client = MaintenanceClient::new(HostEnv {
        home: home.into(),
        vars: [(target.cli.override_variable.into(), cli.clone().into())].into(),
    });
    let opts = OperationOptions::default();
    let (_, key) = client.prepare_probe(target, &opts, Some(&cli)).unwrap();
    // Give the Windows system clock time to advance between the two writes.
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::write(&cli, script.replace("1.2.3", "1.2.4")).unwrap();
    fs::File::options()
        .write(true)
        .open(&cli)
        .unwrap()
        .set_modified(original)
        .unwrap();
    assert_eq!(fs::metadata(&cli).unwrap().modified().unwrap(), original);
    let error = client.inspect_bound(target, &opts, &key).unwrap_err();
    assert!(matches!(
        error.root(),
        agent_cli_maintenance::Error::TargetChanged
    ));
}

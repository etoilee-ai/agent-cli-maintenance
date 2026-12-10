//! Public regressions for library-owned naming, selection and state isolation.
use agent_cli_maintenance::{CliProbeError, Error, HostEnv, Maintenance, cli, inspect, providers};
use std::{fs, path::Path};

fn executable(path: &Path) {
    fs::write(path, "selection fixture; never executed").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn provider_overrides_use_the_library_namespace_and_ignore_unrelated_variables() {
    for (target, variable, unrelated_variable) in [
        (
            providers::CODEX,
            "AGENT_CLI_CODEX_PATH",
            "UNRELATED_CODEX_PATH",
        ),
        (
            providers::CLAUDE_CODE,
            "AGENT_CLI_CLAUDE_PATH",
            "UNRELATED_CLAUDE_PATH",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let tools = temp.path().join("tools");
        fs::create_dir(&tools).unwrap();
        let searched = tools.join(cli::executable_name(target.cli.program));
        let pinned = temp.path().join("selected-provider");
        let unrelated = temp.path().join("unrelated-provider");
        for path in [&searched, &pinned, &unrelated] {
            executable(path);
        }
        let mut host = HostEnv {
            home: temp.path().into(),
            vars: [(unrelated_variable.into(), unrelated.display().to_string())].into(),
        };
        let paths = [tools];
        assert_eq!(target.cli.override_variable, variable);
        assert_eq!(
            cli::find(&host, &paths, &target.cli),
            Some(searched.clone())
        );
        host.vars
            .insert(variable.into(), pinned.display().to_string());
        assert_eq!(cli::find(&host, &paths, &target.cli), Some(pinned));
        for invalid in [temp.path().join("missing"), "relative-provider".into()] {
            host.vars
                .insert(variable.into(), invalid.display().to_string());
            assert_eq!(cli::find(&host, &paths, &target.cli), None);
        }
        host.vars.insert(variable.into(), String::new());
        assert_eq!(cli::find(&host, &paths, &target.cli), Some(searched));
    }
}

#[test]
fn missing_provider_uses_the_shared_neutral_probe_error() {
    for (target, variable) in [
        (providers::CODEX, "AGENT_CLI_CODEX_PATH"),
        (providers::CLAUDE_CODE, "AGENT_CLI_CLAUDE_PATH"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            vars: [(
                variable.into(),
                temp.path().join("missing").display().to_string(),
            )]
            .into(),
        };
        let error = inspect(&host, target).unwrap_err();
        assert!(error.to_string().contains(variable));
        match error {
            Error::Probe(CliProbeError::MissingCli {
                program,
                override_variable,
            }) => {
                assert_eq!(program, target.cli.program);
                assert_eq!(override_variable, variable);
            }
            other => panic!("unexpected probe result: {other}"),
        }
    }
}

#[test]
fn the_neutral_state_lock_excludes_competitors_without_reading_unrelated_state() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    fs::create_dir(&home).unwrap();
    let state = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        temp.path().join("state")
    };
    let host = HostEnv {
        home,
        vars: [
            ("LOCALAPPDATA".into(), state.display().to_string()),
            ("XDG_STATE_HOME".into(), state.display().to_string()),
        ]
        .into(),
    };
    let unrelated = state.join("unrelated-application");
    fs::create_dir_all(&unrelated).unwrap();
    let unrelated_path = unrelated.join("update.lock");
    let before = b"unrelated fixture";
    fs::write(&unrelated_path, before).unwrap();
    let unrelated_lock = fs::File::options()
        .read(true)
        .write(true)
        .open(&unrelated_path)
        .unwrap();
    unrelated_lock.try_lock().unwrap();
    assert!(!Maintenance::is_busy(&host).unwrap());
    let guard = Maintenance::acquire(&host).unwrap();
    assert!(state.join("agent-cli-maintenance/update.lock").is_file());
    assert!(Maintenance::is_busy(&host).unwrap());
    assert!(matches!(Maintenance::acquire(&host), Err(Error::Busy)));
    drop(guard);
    assert!(!Maintenance::is_busy(&host).unwrap());
    drop(unrelated_lock);
    assert_eq!(fs::read(unrelated_path).unwrap(), before);
}

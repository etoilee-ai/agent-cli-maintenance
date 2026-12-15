//! Exercise the published JSON boundary in isolated native layouts.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use serde_json::Value;
mod common;

fn executable(path: &Path, version: &str, update: &str) {
    fs::create_dir_all(path.parent().expect("fixture bin directory")).expect("fixture directory");
    fs::write(path, format!("#!/bin/sh\ncase \"$1\" in\n--version) echo '{version}';;\nupdate) {update};;\n*) exit 9;;\nesac\n")).expect("write fixture program");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make fixture executable");
}

fn invoke(home: &Path, args: &[&str], ok: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home.join(".local/bin"))
        .args(args)
        .output()
        .expect("run JSON client");
    let result: Value = serde_json::from_slice(&output.stdout).expect("JSON response");
    assert_eq!(output.status.success(), ok, "{result}");
    for line in output
        .stderr
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
    {
        assert!(serde_json::from_slice::<Value>(line).expect("JSON progress")["phase"].is_string());
    }
    result
}

#[test]
fn codex_rediscovers_the_moving_launcher_and_checks_the_callers_floor() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let root = home.join(".codex/packages/standalone");
    fs::create_dir_all(home.join(".local/bin")).unwrap();
    executable(
        &root.join("releases/old/bin/codex"),
        "codex-cli 0.169.0",
        "cd \"$HOME/.codex/packages/standalone\" && /bin/rm current && /bin/ln -s releases/new current",
    );
    executable(
        &root.join("releases/new/bin/codex"),
        "codex-cli 0.173.0",
        "exit 0",
    );
    symlink("releases/old", root.join("current")).unwrap();
    symlink(
        root.join("current/bin/codex"),
        home.join(".local/bin/codex"),
    )
    .unwrap();
    assert_eq!(
        invoke(home, &["inspect", "codex"], true)["version"],
        "0.169.0"
    );
    assert_eq!(
        invoke(home, &["plan", "codex"], true)["args"],
        serde_json::json!(["update"])
    );
    let updated = invoke(home, &["update", "codex"], true);
    assert_eq!(updated["before"]["version"], "0.169.0");
    assert_eq!(updated["after"]["installation"]["version"], "0.173.0");
    assert_ne!(
        updated["before"]["resolved"],
        updated["after"]["installation"]["resolved"]
    );
    assert_eq!(updated["after"]["channel_status"], "unknown");
    assert_eq!(
        invoke(home, &["update", "codex", "--minimum", "0.174.0"], false)["after"]["meets_minimum"],
        false
    );
    assert!(invoke(home, &["verify", "codex"], true)["meets_minimum"].is_null());
    fs::remove_file(home.join(".local/bin/codex")).unwrap();
    symlink(root.join("releases/old/bin"), home.join("pinned")).unwrap();
    let manual = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home.join("pinned"))
        .args(["update", "codex"])
        .output()
        .unwrap();
    assert!(!manual.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&manual.stdout).unwrap()["error"],
        "manual_required"
    );
}

#[test]
fn claude_current_on_channel_can_still_be_below_the_hosts_floor() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let selected = home.join(".local/bin/claude");
    let version = home.join(".local/share/claude/versions/2.1.89");
    fs::create_dir_all(selected.parent().unwrap()).unwrap();
    executable(&version, "2.1.89 (Claude Code)", "echo updated > ran");
    symlink(&version, &selected).unwrap();
    assert_eq!(
        invoke(home, &["inspect", "claude-code"], true)["method"],
        "native"
    );
    assert_eq!(
        invoke(home, &["plan", "claude-code"], true)["plan"]["automatic"],
        true
    );
    let result = invoke(
        home,
        &[
            "update",
            "claude-code",
            "--channel-version",
            "2.1.89",
            "--minimum",
            "2.2.0",
        ],
        false,
    );
    assert_eq!(result["after"]["channel_status"], "current");
    assert_eq!(result["after"]["meets_minimum"], false);
    assert!(home.join("ran").is_file());
    assert_eq!(
        invoke(
            home,
            &["verify", "claude-code", "--channel-version", "2.1.89"],
            true
        )["channel_status"],
        "current"
    );
    fs::remove_file(&selected).unwrap();
    executable(&selected, "2.1.89 (Claude Code)", "exit 9");
    let result = invoke(home, &["update", "claude-code"], false);
    assert_eq!(result["error"], "manual_required");
    assert_eq!(result["plan"]["reason"], "unknown_installation");
}

#[test]
fn competing_client_is_busy_until_the_interrupted_installer_exits() {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let bin = home.join(".local/bin");
    let version = home.join(".local/share/claude/versions/2.1.89");
    fs::create_dir_all(&bin).unwrap();
    executable(
        &version,
        "2.1.89 (Claude Code)",
        "echo started > started; exec /bin/sleep 15",
    );
    symlink(&version, bin.join("claude")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", &bin)
        .args(["update", "claude-code"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !home.join("started").exists() {
        assert!(Instant::now() < deadline, "installer did not start");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        invoke(home, &["update", "claude-code"], false)["error"],
        "busy"
    );
    assert!(
        Command::new("/bin/kill")
            .arg("-INT")
            .arg(child.id().to_string())
            .status()
            .unwrap()
            .success()
    );
    let stopped = child.wait_with_output().unwrap();
    assert!(!stopped.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&stopped.stdout).unwrap()["error"],
        "shutdown"
    );
    executable(&version, "2.1.89 (Claude Code)", "exit 0");
    assert_eq!(
        invoke(home, &["update", "claude-code"], true)["after"]["installation"]["version"],
        "2.1.89"
    );
}

#[test]
fn updater_can_repair_an_unreadable_version_but_must_verify_the_result() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let versions = home.join(".local/share/claude/versions");
    let selected = home.join(".local/bin/claude");
    fs::create_dir_all(selected.parent().unwrap()).unwrap();
    let old = versions.join("broken");
    executable(&old, "invalid", "exit 0");
    symlink(&old, &selected).unwrap();
    assert!(invoke(home, &["update", "claude-code"], false)["error"].is_string());
    executable(&versions.join("fixed"), "2.1.89 (Claude Code)", "exit 0");
    executable(
        &old,
        "invalid",
        "/bin/ln -sf \"$HOME/.local/share/claude/versions/fixed\" \"$HOME/.local/bin/claude\"",
    );
    let report = invoke(home, &["update", "claude-code"], true);
    assert!(report["before"].is_null());
    assert!(
        report["before_error"]
            .as_str()
            .unwrap()
            .contains("unrecognized version")
    );
    assert_eq!(report["after"]["installation"]["version"], "2.1.89");
}

#[test]
fn oversized_version_output_reports_the_cap_and_reaps_the_probe() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let probe = bin.join("claude");
    fs::write(
        &probe,
        "#!/bin/sh\necho $$ > \"$HOME/probe-pid\"\nprintf '%070000d' 0\nexec /bin/sleep 20\n",
    )
    .unwrap();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
    let result = invoke(home, &["inspect", "claude-code"], false);
    assert_eq!(result["probe"]["kind"], "version_output_too_large");
    assert_eq!(result["probe"]["limit"], 65536);
    assert_eq!(result["stage"], "inspect");
    let pid = fs::read_to_string(home.join("probe-pid")).unwrap();
    assert!(
        !Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn writable_state_directory_allows_repair_with_a_read_only_home_root() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let state = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else {
        home.join(".local/state")
    };
    fs::create_dir_all(&state).unwrap();
    let version = home.join(".local/share/claude/versions/2.1.89");
    executable(&version, "2.1.89 (Claude Code)", "exit 0");
    fs::create_dir_all(home.join(".local/bin")).unwrap();
    symlink(&version, home.join(".local/bin/claude")).unwrap();
    fs::set_permissions(home, fs::Permissions::from_mode(0o555)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home.join(".local/bin"))
        .args(["update", "claude-code"])
        .output()
        .unwrap();
    fs::set_permissions(home, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(state.join("agent-cli-maintenance/update.lock").is_file());
}

#[cfg(target_os = "macos")]
#[test]
fn a_homebrew_confirmation_timeout_keeps_the_recovery_detail_in_json() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let prefix = home.join(".local");
    let bin = prefix.join("bin");
    let version = prefix.join("Caskroom/codex/0.173.0/codex");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(version.parent().unwrap()).unwrap();
    fs::write(
        &version,
        "#!/bin/sh\nif test -f \"$HOME/confirm\"; then exec /bin/sleep 30; fi\necho 'codex-cli 0.173.0'\n",
    )
    .unwrap();
    fs::set_permissions(&version, fs::Permissions::from_mode(0o755)).unwrap();
    symlink(&version, bin.join("codex")).unwrap();
    let brew = bin.join("brew");
    fs::write(
        &brew,
        r#"#!/bin/sh
case "$1" in
    update) echo 'tap could not refresh' >&2; exit 1;;
    info) : > "$HOME/confirm"; echo '{"casks":[{"token":"codex","version":"0.174.0"}]}';;
    upgrade) : > "$HOME/upgraded";;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(brew, fs::Permissions::from_mode(0o755)).unwrap();

    let response = invoke(home, &["update", "codex"], false);
    assert_eq!(response["error"], "timed_out");
    let detail = response["detail"].as_str().unwrap();
    assert!(
        detail.contains("tap could not refresh") && detail.contains("brew update"),
        "{detail}"
    );
    assert!(!home.join("upgraded").exists());
}

#[test]
fn a_plan_for_a_different_copy_cannot_start_the_updater() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let versions = home.join(".local/share/claude/versions");
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let launcher = bin.join("claude");
    for name in ["a", "b"] {
        executable(
            &versions.join(name),
            "2.1.89 (Claude Code)",
            &format!("echo ran > \"$HOME/{name}-ran\""),
        );
    }
    symlink(versions.join("a"), &launcher).unwrap();
    let first = invoke(home, &["plan", "claude-code"], true);
    let key = first["target_key"]
        .as_str()
        .expect("automatic plan must bind the selected copy");
    fs::remove_file(&launcher).unwrap();
    symlink(versions.join("b"), &launcher).unwrap();
    assert_eq!(
        invoke(
            home,
            &["update", "claude-code", "--expect-target", key],
            false
        )["error"],
        "target_changed"
    );
    assert!(!home.join("a-ran").exists() && !home.join("b-ran").exists());
    let second = invoke(home, &["plan", "claude-code"], true);
    let key = second["target_key"].as_str().unwrap();
    invoke(
        home,
        &["update", "claude-code", "--expect-target", key],
        true,
    );
    assert!(!home.join("a-ran").exists() && home.join("b-ran").is_file());
}

#[test]
fn updating_a_different_copy_leaves_the_selected_copy_behind_its_channel() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let versions = home.join(".local/share/claude/versions");
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    executable(
        &versions.join("selected"),
        "2.1.89 (Claude Code)",
        "/bin/ln -sf \"$HOME/.local/share/claude/versions/latest\" \"$HOME/other\"",
    );
    executable(
        &versions.join("other-old"),
        "2.1.89 (Claude Code)",
        "exit 0",
    );
    executable(&versions.join("latest"), "2.1.90 (Claude Code)", "exit 0");
    symlink(versions.join("selected"), bin.join("claude")).unwrap();
    symlink(versions.join("other-old"), home.join("other")).unwrap();
    let plan = invoke(home, &["plan", "claude-code"], true);
    let updated = invoke(
        home,
        &[
            "update",
            "claude-code",
            "--expect-target",
            plan["target_key"].as_str().unwrap(),
            "--minimum",
            "2.1.89",
            "--channel-version",
            "2.1.90",
        ],
        false,
    );
    assert_eq!(
        updated["after"]["installation"]["version"], "2.1.89",
        "{updated}"
    );
    assert_eq!(updated["after"]["channel_status"], "behind");
    assert_eq!(updated["after"]["meets_minimum"], true);
    assert_eq!(
        Command::new(home.join("other"))
            .arg("--version")
            .output()
            .unwrap()
            .stdout,
        b"2.1.90 (Claude Code)\n"
    );
}

#[test]
fn permission_denied_starting_the_manager_can_be_repaired_and_retried() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let bin = home.join(".local/bin");
    let package = home.join(".local/lib/node_modules/@openai/codex");
    let entry = package.join("bin/codex.js");
    fs::create_dir_all(&bin).unwrap();
    let payload = package.join("vendor/x86_64-unknown-linux-musl/bin/codex");
    fs::create_dir_all(payload.parent().unwrap()).unwrap();
    executable(&home.join("available"), "codex-cli 0.173.0", "exit 9");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(
        &entry,
        r#"#!/bin/sh
exec "$HOME/.local/lib/node_modules/@openai/codex/vendor/x86_64-unknown-linux-musl/bin/codex" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&entry, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"name":"@openai/codex","bin":{"codex":"bin/codex.js"}}"#,
    )
    .unwrap();
    symlink(&entry, bin.join("codex")).unwrap();
    let manager = bin.join("npm");
    fs::write(&manager, r#"#!/bin/sh
set -e
/bin/cp "$HOME/available" "$HOME/.local/lib/node_modules/@openai/codex/vendor/x86_64-unknown-linux-musl/bin/codex"
echo ran > "$HOME/manager-ran"
"#).unwrap();
    // The manager passes discovery, but its interpreter cannot be executed until repaired.
    let interpreter = home.join("manager-shell");
    fs::copy(common::fixture_binary(), &interpreter).unwrap();
    fs::set_permissions(&interpreter, fs::Permissions::from_mode(0o644)).unwrap();
    let script = fs::read_to_string(&manager).unwrap().replacen(
        "#!/bin/sh",
        &format!("#!{}", interpreter.display()),
        1,
    );
    fs::write(&manager, script).unwrap();
    fs::set_permissions(&manager, fs::Permissions::from_mode(0o755)).unwrap();
    let plan = invoke(home, &["plan", "codex"], true);
    let key = plan["target_key"].as_str().unwrap();
    let failed = invoke(home, &["update", "codex", "--expect-target", key], false);
    assert!(
        failed["detail"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("permission denied"),
        "{failed}"
    );
    assert!(!home.join("manager-ran").exists());
    fs::set_permissions(&interpreter, fs::Permissions::from_mode(0o755)).unwrap();
    let retry = invoke(home, &["plan", "codex"], true);
    let repaired = invoke(
        home,
        &[
            "update",
            "codex",
            "--expect-target",
            retry["target_key"].as_str().unwrap(),
        ],
        true,
    );
    assert!(repaired["before"].is_null() && repaired["before_error"].is_string());
    assert_eq!(repaired["after"]["installation"]["version"], "0.173.0");
    assert!(home.join("manager-ran").is_file());
}

#[test]
fn a_launcher_redirected_by_the_version_probe_is_rechecked_before_updating() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let versions = home.join(".local/share/claude/versions");
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let launcher = bin.join("claude");
    let first = versions.join("a");
    executable(
        &versions.join("b"),
        "2.1.89 (Claude Code)",
        "echo ran > \"$HOME/b-ran\"",
    );
    fs::write(
        &first,
        r#"#!/bin/sh
case "$1" in
--version) /bin/ln -sf "$HOME/.local/share/claude/versions/b" "$HOME/.local/bin/claude"; echo '2.1.89 (Claude Code)';;
update) echo ran > "$HOME/a-ran";;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&first, fs::Permissions::from_mode(0o755)).unwrap();
    symlink(first, &launcher).unwrap();
    let plan = invoke(home, &["plan", "claude-code"], true);
    let key = plan["target_key"].as_str().unwrap();
    let result = invoke(
        home,
        &["update", "claude-code", "--expect-target", key],
        false,
    );
    assert_eq!(result["error"], "target_changed");
    assert_eq!(fs::read_link(launcher).unwrap(), versions.join("b"));
    assert!(!home.join("a-ran").exists() && !home.join("b-ran").exists());
}

#[test]
fn non_unicode_path_is_preserved_without_rejecting_the_host() {
    use std::os::unix::ffi::OsStringExt;
    let result = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env("PATH", std::ffi::OsString::from_vec(vec![0xff]))
        .args(["plan", "codex"])
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(serde_json::from_slice::<Value>(&result.stdout).unwrap()["plan"].is_object());
}

#[test]
fn verify_rejects_a_launcher_that_moves_during_the_version_probe() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let versions = home.join(".local/share/claude/versions");
    let launcher = home.join(".local/bin/claude");
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    executable(&versions.join("old"), "2.1.89 (Claude Code)", "exit 0");
    fs::write(
        versions.join("new"),
        r#"#!/bin/sh
/bin/ln -sf "$HOME/.local/share/claude/versions/old" "$HOME/.local/bin/claude"
echo '2.1.90 (Claude Code)'
"#,
    )
    .unwrap();
    fs::set_permissions(versions.join("new"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink(versions.join("new"), &launcher).unwrap();
    let result = invoke(
        home,
        &["verify", "claude-code", "--minimum", "2.1.90"],
        false,
    );
    assert_eq!(result["error"], "target_changed");
    assert_eq!(
        launcher.canonicalize().unwrap(),
        versions.join("old").canonicalize().unwrap()
    );
}

#[test]
fn inspect_rejects_same_path_executable_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let cli = home.join(".local/bin/claude");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    fs::write(
        &cli,
        "#!/bin/sh\n/bin/mv \"$HOME/replacement\" \"$0\"\necho '2.1.90 (Claude Code)'\n",
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    executable(&home.join("replacement"), "2.1.89 (Claude Code)", "exit 0");
    assert_eq!(
        invoke(home, &["inspect", "claude-code"], false)["error"],
        "target_changed"
    );
}

#[test]
fn update_rejects_payload_replacement_during_final_verification() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let package = home.join(".local/lib/node_modules/@openai/codex");
    let entry = package.join("bin/codex.js");
    let payload = package.join("vendor/x86_64-unknown-linux-musl/bin/codex");
    let bin = home.join(".local/bin");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::create_dir_all(payload.parent().unwrap()).unwrap();
    fs::create_dir_all(&bin).unwrap();
    fs::write(&payload, "original payload").unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"name":"@openai/codex","bin":{"codex":"bin/codex.js"}}"#,
    )
    .unwrap();
    fs::write(&entry, r#"#!/bin/sh
if test -f "$HOME/updated"; then
  echo 'different payload' > "$HOME/.local/lib/node_modules/@openai/codex/vendor/x86_64-unknown-linux-musl/bin/codex"
fi
echo 'codex-cli 0.174.0'
"#).unwrap();
    fs::set_permissions(&entry, fs::Permissions::from_mode(0o755)).unwrap();
    symlink(&entry, bin.join("codex")).unwrap();
    fs::write(bin.join("npm"), "#!/bin/sh\n: > \"$HOME/updated\"\n").unwrap();
    fs::set_permissions(bin.join("npm"), fs::Permissions::from_mode(0o755)).unwrap();
    let plan = invoke(home, &["plan", "codex"], true);
    let result = invoke(
        home,
        &[
            "update",
            "codex",
            "--expect-target",
            plan["target_key"].as_str().unwrap(),
        ],
        false,
    );
    assert_eq!(result["error"], "target_changed");
    assert!(home.join("updated").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn native_execution_does_not_depend_on_representable_recovery_commands() {
    use agent_cli_maintenance::{
        CliUpdateMethod, CliUpdateReason, HostEnv, Requirements, plan, plan_update, providers,
        update_with_expected_target,
    };
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let temp = tempfile::tempdir().unwrap();
    for codex in [false, true] {
        let home = temp.path().join(OsString::from_vec(if codex {
            b"codex-\xff".to_vec()
        } else {
            b"claude-\xff".to_vec()
        }));
        let target = if codex {
            providers::CODEX
        } else {
            providers::CLAUDE_CODE
        };
        let release = if codex {
            home.join(".codex/packages/standalone/releases/old/bin/codex")
        } else {
            home.join(".local/share/claude/versions/old")
        };
        let launcher = home.join(".local/bin").join(target.cli.program);
        executable(
            &release,
            if codex {
                "codex-cli 0.1.0"
            } else {
                "2.1.89 (Claude Code)"
            },
            "echo updated > \"$HOME/updated\"",
        );
        fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        if codex {
            let root = home.join(".codex/packages/standalone");
            symlink("releases/old", root.join("current")).unwrap();
            symlink(root.join("current/bin/codex"), &launcher).unwrap();
        } else {
            symlink(&release, &launcher).unwrap();
        }
        let mut host = HostEnv {
            home: home.clone(),
            vars: [("PATH".into(), home.join(".local/bin").into_os_string())].into(),
        };
        if codex {
            host.vars
                .insert("CODEX_HOME".into(), home.join(".codex").into_os_string());
        }
        let selected = plan(&host, target);
        assert!(selected.plan.automatic);
        assert!(selected.plan.commands.is_empty());
        assert_eq!(selected.execution_method(), Some(CliUpdateMethod::Native));
        let key = plan_update(&host, target)
            .target_key
            .expect("native identity must be bindable");
        for cooperative in [false, true] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"));
            command
                .env_clear()
                .envs(&host.vars)
                .env("HOME", &host.home)
                .args(["update", if codex { "codex" } else { "claude-code" }]);
            if cooperative {
                command.arg("--cancel-stdin");
            }
            let output = command.output().unwrap();
            let response: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(output.status.code(), Some(1));
            assert_eq!(response["stage"], "environment");
            assert!(
                !home.join("updated").exists(),
                "JSON adapter must fail before mutation"
            );
        }
        let verified = update_with_expected_target(
            &host,
            target,
            &Requirements::default(),
            Some(&key),
            false,
            |_| {},
        )
        .unwrap();
        assert!(verified.after.satisfies_requirements());
        assert_eq!(
            verified.after.installation.method,
            Some(CliUpdateMethod::Native)
        );
        assert!(home.join("updated").exists());
        host.vars.insert(
            target.cli.override_variable.into(),
            launcher.into_os_string(),
        );
        let explicit = plan(&host, target);
        assert!(!explicit.plan.automatic);
        assert!(matches!(
            explicit.plan.reason,
            Some(CliUpdateReason::CustomPath)
        ));
        assert!(explicit.plan.commands.is_empty());
    }
}

#[test]
fn an_env_node_launcher_uses_its_neighbor_for_both_inspection_and_authentication() {
    use agent_cli_maintenance::{HostEnv, MaintenanceClient, OperationOptions, providers};
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    let other = home.path().join("other");
    for dir in [&bin, &other] {
        std::fs::create_dir(dir).unwrap();
    }
    for (file, contents) in [
        (bin.join("codex"), "#!/usr/bin/env node\n"),
        (other.join("node"), "#!/bin/sh\nexit 42\n"),
        (
            bin.join("node"),
            "#!/bin/sh\ncase \"$2\" in --version) echo codex-cli 1.0.0;; login) echo 'Logged in';; *) exit 42;; esac\n",
        ),
    ] {
        std::fs::write(&file, contents).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let client = MaintenanceClient::new(HostEnv {
        home: home.path().into(),
        vars: [("PATH".into(), std::env::join_paths([&other, &bin]).unwrap())].into(),
    });
    let options = OperationOptions::default();
    let facts = client.resolve(providers::CODEX, &options, None).unwrap();
    assert_eq!(facts.node, Some(bin.join("node")));
    assert_eq!(
        client
            .inspect(providers::CODEX, &options)
            .unwrap()
            .version
            .to_string(),
        "1.0.0"
    );
    assert!(matches!(
        client.auth_status(providers::CODEX, &options).unwrap(),
        agent_cli_maintenance::CliAuthentication::Authenticated
    ));
}

#[test]
fn check_rejects_replacement_during_auth_after_a_single_version_read() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let cli = home.join("codex");
    fs::write(
        &cli,
        r#"#!/bin/sh
case "$*" in
    --version) echo v >> "$HOME/reads"; echo codex-cli 1.0.0 ;;
    "login status") /bin/mv "$HOME/next" "$HOME/codex"; echo 'Logged in' ;;
    *) exit 98 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    fs::copy(&cli, home.join("next")).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home)
        .args(["check", "codex", "--remembered-launcher"])
        .arg(&cli)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["error"], "target_changed");
    assert!(result.get("verification").is_none());
    assert_eq!(fs::read_to_string(home.join("reads")).unwrap(), "v\n");
}

#[test]
fn script_interpreters_are_consistent_across_resolution_and_probes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let bin = home.join(".local/bin");
    let real = home.join("scripts");
    for folder in [&bin, &real] {
        fs::create_dir_all(folder).unwrap();
    }
    let script = real.join("codex.js");
    let node = real.join("node");
    let write = |path: &Path, body: &str| {
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    write(&script, "#!/usr/bin/env node\n");
    let shell = "#!/bin/sh\ncase \"$2\" in --version) echo 'codex-cli 1.2.3';; login) echo 'Not logged in' >&2; exit 1;; esac\n";
    write(&node, shell);
    symlink(&script, bin.join("codex")).unwrap();
    let checked = invoke(home, &["check", "codex"], true);
    assert_eq!(
        checked["launch"]["node"],
        node.canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(checked["verification"]["installation"]["version"], "1.2.3");
    assert_eq!(checked["authentication"], "required");
    write(&bin.join("node"), "#!/bin/sh\nexit 9\n");
    assert_eq!(
        invoke(home, &["resolve", "codex"], true)["node"],
        bin.join("node").to_str().unwrap()
    );
    write(&script, &format!("#!{}\n", node.display()));
    assert_eq!(
        invoke(home, &["resolve", "codex"], true)["node"],
        node.to_str().unwrap()
    );
    fs::remove_file(node).unwrap();
    assert_eq!(
        invoke(home, &["resolve", "codex"], true)["problem"],
        "missing_runtime"
    );
}

#[test]
fn bound_update_does_not_probe_a_fallback_after_losing_the_launcher() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin).unwrap();
    let release = home.join(".local/share/claude/versions/one");
    executable(
        &release,
        "1.2.3 (Claude Code)",
        "/bin/rm \"$HOME/.local/bin/claude\"",
    );
    symlink(release, bin.join("claude")).unwrap();
    let fallback = home.join(".claude/local/claude");
    executable(&fallback, "2.0.0 (Claude Code)", "exit 1");
    fs::write(
        &fallback,
        "#!/bin/sh\ntouch \"$HOME/switched\"\necho '2.0.0 (Claude Code)'\n",
    )
    .unwrap();
    let plan = invoke(home, &["plan", "claude-code"], true);
    let result = invoke(
        home,
        &[
            "update",
            "claude-code",
            "--expect-target",
            plan["target_key"].as_str().unwrap(),
        ],
        false,
    );
    assert_eq!(result["error"], "target_changed", "{result}");
    assert_eq!(result["stage"], "verify");
    assert!(!home.join("switched").exists());
}

fn discovery_script(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn discovery_keeps_broken_entries_and_probes_once_per_runtime() {
    use agent_cli_maintenance::{
        CandidateProbe, HostEnv, LaunchProblem, MaintenanceClient, OperationOptions, providers,
    };
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut target = providers::CODEX;
    target.cli.program = "fixture-discover-codex";
    let bins = ["dead", "broken", "one", "alias", "other"].map(|name| home.join(name));
    for bin in &bins {
        fs::create_dir_all(bin).unwrap();
    }
    let cmd = |i: usize| bins[i].join(target.cli.program);
    discovery_script(&cmd(0), "#!/bin/sh\necho private-marker >&2\nexit 7\n");
    symlink(home.join("missing"), cmd(1)).unwrap();
    let entry = home.join("script");
    discovery_script(&entry, "#!/usr/bin/env node\n");
    for i in 2..=4 {
        symlink(&entry, cmd(i)).unwrap();
    }
    for (name, version) in [("one", "1.2.3"), ("other", "2.0.0")] {
        discovery_script(
            &home.join(name).join("node"),
            &format!(
                "#!/bin/sh\n[ \"$2\" = --version ] || exit 9\necho run >> \"$HOME/probes\"\necho 'codex-cli {version}'\n"
            ),
        );
    }
    let host = HostEnv {
        home: home.into(),
        vars: [("PATH".into(), std::env::join_paths(&bins).unwrap())].into(),
    };
    let client = MaintenanceClient::new(host);
    let opts = OperationOptions::default();
    let listed = client.discover(target, &opts, false).unwrap().candidates;
    assert!(!home.join("probes").exists());
    assert_eq!(listed.len(), 4);
    assert!(matches!(listed[0].probe, CandidateProbe::NotRequested));
    assert_eq!(
        listed[1].launch.problem,
        Some(LaunchProblem::BrokenLauncher)
    );
    let probed = client.discover(target, &opts, true).unwrap().candidates;
    assert!(
        !serde_json::to_string(&probed)
            .unwrap()
            .contains("private-marker")
    );
    assert_eq!(probed.len(), 4, "{probed:?}");
    assert!(matches!(
        probed[0].probe,
        CandidateProbe::Failed {
            error: agent_cli_maintenance::CliProbeError::VersionExited { .. }
        }
    ));
    assert!(matches!(probed[1].probe, CandidateProbe::Unavailable));
    assert!(
        matches!(&probed[2].probe, CandidateProbe::Ok { version } if version.to_string() == "1.2.3"),
        "{:?}",
        probed[2].probe
    );
    assert_eq!(probed[2].aliases, vec![cmd(3)]);
    assert!(
        matches!(&probed[3].probe, CandidateProbe::Ok { version } if version.to_string() == "2.0.0"),
        "{:?}",
        probed[3].probe
    );
    assert_eq!(
        fs::read_to_string(home.join("probes")).unwrap(),
        "run\nrun\n"
    );
}

#[test]
fn discovery_probes_an_alias_after_the_first_launcher_fails() {
    use agent_cli_maintenance::{
        CandidateProbe, CliProbeError, HostEnv, MaintenanceClient, OperationOptions, providers,
    };
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let mut target = providers::CODEX;
    target.cli.program = "fixture-alias-codex";
    let bins = ["first", "fallback", "alias"].map(|name| home.join(name));
    let entry = home.join("script");
    discovery_script(&entry, "#!/usr/bin/env node\n");
    for bin in &bins {
        fs::create_dir(bin).unwrap();
        symlink(&entry, bin.join(target.cli.program)).unwrap();
    }
    // All launchers share one runtime. Only the first launcher fails.
    discovery_script(
        &home.join("node"),
        r#"#!/bin/sh
printf '%s\n' "$1" >> "$HOME/probes"
[ "$2" = --version ] || exit 9
case "$1" in "$HOME"/first/*) exit 7 ;; esac
echo 'codex-cli 1.2.3'
"#,
    );
    let host = HostEnv {
        home: home.into(),
        vars: [("PATH".into(), std::env::join_paths(&bins).unwrap())].into(),
    };
    let client = MaintenanceClient::new(host);
    let opts = OperationOptions::default();
    let probed = client.discover(target, &opts, true).unwrap().candidates;
    let [failed, fallback] = probed.as_slice() else {
        panic!("expected a failed launcher and a working fallback: {probed:?}");
    };
    let first_path = bins[0].join(target.cli.program);
    let fallback_path = bins[1].join(target.cli.program);
    assert_eq!(
        fs::read_to_string(home.join("probes")).unwrap(),
        format!("{}\n{}\n", first_path.display(), fallback_path.display())
    );
    assert_eq!(failed.launch.executable, Some(first_path));
    assert!(matches!(
        failed.probe,
        CandidateProbe::Failed {
            error: CliProbeError::VersionExited { .. }
        }
    ));
    assert!(failed.aliases.is_empty());
    assert_eq!(fallback.launch.executable, Some(fallback_path));
    assert_eq!(fallback.launch.resolved, failed.launch.resolved);
    assert_eq!(fallback.launch.node, failed.launch.node);
    assert!(
        matches!(&fallback.probe, CandidateProbe::Ok { version } if version.to_string() == "1.2.3")
    );
    assert_eq!(fallback.aliases, vec![bins[2].join(target.cli.program)]);
}

#[test]
fn discovery_reports_a_blocked_version_as_a_candidate_timeout() {
    use agent_cli_maintenance::{
        CandidateProbe, CliProbeError, HostEnv, MaintenanceClient, OperationOptions, providers,
    };
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let launcher = home.join("fixture-blocked-codex");
    // Exit after the configured deadline but before the default probe timeout.
    discovery_script(
        &launcher,
        "#!/bin/sh\necho 'codex-cli 1.2.3'\nexec /bin/sleep 1\n",
    );
    let target = providers::CODEX;
    let host = HostEnv {
        home: home.into(),
        vars: [(target.cli.override_variable.into(), launcher.clone().into())].into(),
    };
    let client = MaintenanceClient::new(host);
    let mut opts = OperationOptions::default();
    opts.timeouts.probe = std::time::Duration::from_millis(400);
    let probed = client.discover(target, &opts, true).unwrap().candidates;
    assert_eq!(probed.len(), 1);
    assert_eq!(probed[0].launch.executable.as_ref(), Some(&launcher));
    assert!(matches!(
        probed[0].probe,
        CandidateProbe::Failed {
            error: CliProbeError::VersionTimeout { .. }
        }
    ));
}

#[test]
fn stale_login_binding_rejects_runtime_or_launcher_changes_before_probing() {
    for file in ["node", "codex"] {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let bin = home.join(".local/bin");
        fs::create_dir_all(&bin).unwrap();
        for (name, script) in [
            ("codex", "#!/usr/bin/env node\n"),
            (
                "node",
                "#!/bin/sh\necho probe >> \"$HOME/probes\"\necho 'Not logged in'\nexit 1\n",
            ),
        ] {
            fs::write(bin.join(name), script).unwrap();
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let plan = invoke(home, &["login-plan", "codex"], true);
        let key = plan["target_key"].as_str().unwrap();
        fs::copy(bin.join(file), bin.join("replacement")).unwrap();
        fs::rename(bin.join("replacement"), bin.join(file)).unwrap();
        let result = invoke(
            home,
            &["auth-status", "codex", "--expect-target", key],
            false,
        );
        assert_eq!(result["error"], "target_changed");
        assert_eq!(fs::read_to_string(home.join("probes")).unwrap(), "probe\n");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn app_candidates_are_inventory_only_and_bundle_aliases_never_offer_updates() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let resources = home.join("Applications/ChatGPT.app/Contents/Resources");
    let wrapper = resources.join("codex-cli/bin/codex");
    let payload = resources.join("codex-cli/CodexCLI.app/Contents/MacOS/codex");
    let direct = home.join("Applications/Codex.app/Contents/Resources/codex");
    let pnpm = home.join("Library/pnpm/codex");
    for path in [&wrapper, &direct, &pnpm] {
        executable(path, "codex-cli 1.2.3", "exit 1");
    }
    fs::write(&wrapper, "#!/bin/sh\necho ran > \"$HOME/ran\"\n").unwrap();
    let discover = || invoke(&home, &["discover", "codex"], true);
    let inventory = discover();
    let candidates = inventory["candidates"].as_array().unwrap();
    let candidate = |path: &Path| {
        candidates
            .iter()
            .find(|c| c["launch"]["executable"] == path.to_str().unwrap())
            .unwrap()
    };
    assert_eq!(candidate(&wrapper)["launch"]["problem"], "broken_launcher");
    assert_eq!(
        candidate(&wrapper)["codex_entrypoints"]["native"],
        payload.to_str().unwrap()
    );
    assert_eq!(
        candidate(&wrapper)["codex_entrypoints"]["recommended"],
        false
    );
    assert!(candidate(&direct)["codex_entrypoints"]["wrapper"].is_null());
    assert!(candidate(&direct).get("application_owner").is_none());
    assert_eq!(candidate(&pnpm)["sources"][0], "pnpm");
    executable(&payload, "codex-cli 1.2.3", "exit 1");
    let second = discover();
    let rows = second["candidates"].as_array().unwrap();
    let index = |path: &Path| {
        rows.iter()
            .position(|c| c["launch"]["executable"] == path.to_str().unwrap())
            .unwrap()
    };
    assert!(index(&wrapper) < index(&payload));
    assert!(index(&direct) < index(&payload));
    let inner = second["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["launch"]["executable"] == payload.to_str().unwrap())
        .unwrap();
    assert_eq!(
        inner["codex_entrypoints"]["wrapper"],
        wrapper.to_str().unwrap()
    );
    assert_eq!(inner["codex_entrypoints"]["recommended"], false);
    assert_eq!(inner["aliases"], serde_json::json!([]));
    assert!(
        second["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["launch"]["executable"] == wrapper.to_str().unwrap()
                && c["launch"]["problem"].is_null())
    );
    assert!(!home.join("ran").exists());
    let default = invoke(&home, &["resolve", "codex"], true);
    assert_ne!(default["executable"], wrapper.to_str().unwrap());
    assert_ne!(default["executable"], direct.to_str().unwrap());
    let alias = home.join(".local/bin/codex");
    fs::create_dir_all(alias.parent().unwrap()).unwrap();
    symlink(&direct, &alias).unwrap();
    let plan = invoke(&home, &["plan", "codex"], true);
    assert_eq!(plan["plan"]["automatic"], false);
    assert_eq!(plan["plan"]["commands"], serde_json::json!([]));
    assert!(plan["target_key"].is_null() && plan.get("application_owner").is_none());
    let saved = direct.to_str().unwrap();
    let changed = || {
        invoke(
            &home,
            &["resolve", "codex", "--remembered-launcher", saved],
            false,
        )
    };
    assert_eq!(changed()["launcher_change"]["reason"], "mismatch");
    fs::remove_file(&wrapper).unwrap();
    symlink(&direct, &wrapper).unwrap();
    let rejected = discover();
    let script = rejected["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["launch"]["executable"] == wrapper.to_str().unwrap())
        .unwrap();
    assert_eq!(script["desktop"]["kind"], "wrapper");
    assert_eq!(
        script["codex_entrypoints"]["native"],
        payload.to_str().unwrap()
    );
    assert_eq!(
        script["codex_entrypoints"]["wrapper"],
        wrapper.to_str().unwrap()
    );
    fs::remove_file(&wrapper).unwrap();
    let same_bundle = resources.join("codex");
    executable(&same_bundle, "codex-cli 1.2.3", "exit 1");
    symlink(&same_bundle, &wrapper).unwrap();
    let allowed = discover();
    let row = allowed["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["launch"]["executable"] == wrapper.to_str().unwrap())
        .unwrap();
    assert_eq!(row["desktop"]["kind"], "native");
    assert_eq!(
        row["codex_entrypoints"]["native"],
        same_bundle.to_str().unwrap()
    );
    assert!(row["codex_entrypoints"]["wrapper"].is_null());
    fs::remove_file(&direct).unwrap();
    assert_eq!(changed()["launcher_change"]["reason"], "missing");
}

#[cfg(target_os = "macos")]
#[test]
fn rejected_wrappers_with_a_shared_destination_keep_distinct_repair_paths() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let outside = home.join("outside/codex");
    executable(&outside, "codex-cli 1.2.3", "exit 1");
    let roots = ["ChatGPT.app", "Codex.app"].map(|name| {
        let root = home
            .join("Applications")
            .join(name)
            .join("Contents/Resources/codex-cli");
        fs::create_dir_all(root.join("bin")).unwrap();
        symlink(&outside, root.join("bin/codex")).unwrap();
        root
    });
    for args in [
        &["discover", "codex"][..],
        &["discover", "codex", "--probe"][..],
    ] {
        let inventory = invoke(&home, args, true);
        for root in &roots {
            let wrapper = root.join("bin/codex");
            let row = inventory["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["launch"]["executable"] == wrapper.to_str().unwrap())
                .unwrap();
            let paths = &row["codex_entrypoints"];
            assert_eq!(paths["wrapper"], wrapper.to_str().unwrap());
            assert_eq!(
                paths["native"],
                root.join("CodexCLI.app/Contents/MacOS/codex")
                    .to_str()
                    .unwrap()
            );
            assert_eq!(paths["recommended"], false);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn desktop_trust_precedes_probes_and_cannot_be_bypassed_by_an_alias() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let cli = home.join("Applications/Codex.app/Contents/Resources/codex");
    let alias = home.join(".local/bin/codex");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    fs::create_dir_all(alias.parent().unwrap()).unwrap();
    discovery_script(
        &cli,
        "#!/bin/sh\necho \"$0\" >> \"$HOME/ran\"\necho 'codex-cli 1.2.3'\n",
    );
    symlink(&cli, &alias).unwrap();
    let inventory = invoke(&home, &["discover", "codex", "--probe"], true);
    let first = &inventory["candidates"][0];
    assert_eq!(first["launch"]["executable"], alias.to_str().unwrap());
    assert_eq!(first["desktop"]["kind"], "native");
    assert!(first["desktop"]["publisher"].is_null());
    assert_eq!(first["probe"]["status"], "unavailable");
    for operation in ["inspect", "auth-status", "login-plan", "check"] {
        let error = invoke(&home, &[operation, "codex"], false);
        if operation == "check" {
            assert_eq!(error["stage"], "verify");
            assert_ne!(error["error"], "target_changed");
            assert!(error["detail"].as_str().unwrap().contains("signature"));
        }
    }
    assert!(!home.join("ran").exists());

    // An escaping link cannot claim its ordinary target as a desktop alias.
    fs::remove_file(&alias).unwrap();
    fs::rename(&cli, &alias).unwrap();
    symlink(&alias, &cli).unwrap();
    let result = invoke(
        &home,
        &[
            "discover",
            "codex",
            "--probe",
            "--search-dir",
            cli.parent().unwrap().to_str().unwrap(),
        ],
        true,
    );
    let entries = result["candidates"].as_array().unwrap();
    assert_eq!(entries[0]["desktop"]["kind"], "native");
    assert!(entries[0]["desktop"]["publisher"].is_null());
    assert!(entries.iter().any(
        |entry| entry["launch"]["executable"] == alias.to_str().unwrap()
            && entry.get("desktop").is_none()
    ));

    // The ordinary copy ran, independently of the rejected desktop alias.
    assert_eq!(
        fs::read_to_string(home.join("ran")).unwrap(),
        format!("{}\n", alias.display())
    );
    fs::remove_file(home.join("ran")).unwrap();
    let bin = home.join("outside");
    fs::create_dir(&bin).unwrap();
    symlink(&cli, bin.join("codex")).unwrap();
    let search = bin.to_str().unwrap();
    for op in ["inspect", "auth-status", "check"] {
        invoke(&home, &[op, "codex", "--search-dir", search], false);
    }
    assert!(!home.join("ran").exists());
    let plan = invoke(&home, &["plan", "codex", "--search-dir", search], true);
    assert!(plan["target_key"].is_null() && plan["plan"]["commands"] == serde_json::json!([]));
    let ordinary = invoke(&home, &["inspect", "codex"], true);
    assert_eq!(ordinary["version"], "1.2.3");
}

#[test]
fn probe_key_rejects_in_place_rewrites_with_restored_mtime() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let cli = home.join(".local/bin/codex");
    let node = home.join(".local/bin/node");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    discovery_script(&cli, "#!/usr/bin/env node\n# A\n");
    discovery_script(
        &node,
        "#!/bin/sh\necho ran > \"$HOME/ran\"\necho codex-cli 1.2.3\n# A\n",
    );
    for path in [&cli, &node] {
        let before = fs::metadata(path).unwrap().modified().unwrap();
        let prepared = invoke(home, &["resolve", "codex", "--bind-probe"], true);
        let body = fs::read_to_string(path).unwrap();
        fs::write(path, body.replace("# A", "# B")).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(before)
            .unwrap();
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), before);
        let failure = invoke(
            home,
            &[
                "inspect",
                "codex",
                "--expect-probe",
                prepared["probe_key"].as_str().unwrap(),
            ],
            false,
        );
        assert_eq!(failure["error"], "target_changed", "{failure}");
        assert!(!home.join("ran").exists());
    }
}

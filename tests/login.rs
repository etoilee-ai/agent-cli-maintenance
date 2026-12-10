//! Exercise the JSON contract used by independent hosts without credentials or a browser.
#![cfg(unix)]
use serde_json::Value;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn invoke(home: &Path, operation: &str, agent: &str, success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home)
        .args([operation, agent])
        .output()
        .expect("run JSON maintenance client");
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON maintenance result");
    assert_eq!(output.status.success(), success, "{report}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-marker"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-marker"));
    report
}

#[test]
fn both_adapters_verify_login_and_reuse_an_authenticated_cli() {
    for (agent, program, version, status, login, missing, ready) in [
        (
            "claude-code",
            "claude",
            "2.1.89 (Claude Code)",
            "auth status",
            "auth login",
            r#"{"loggedIn":false}"#,
            r#"{"loggedIn":true,"email":"private-marker"}"#,
        ),
        (
            "codex",
            "codex",
            "codex-cli 0.174.0",
            "login status",
            "login",
            "Not logged in",
            "Logged in using ChatGPT",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let cli = home.join(program);
        fs::write(
            &cli,
            format!(
                r#"#!/bin/sh
case "$*" in
--version) echo '{version}';;
'{status}') if test -f "$HOME/authorized"; then echo '{ready}'; else echo '{missing}'; exit 1; fi;;
'{login}') echo private-marker >&2; echo attempt >> "$HOME/logins"; : > "$HOME/authorized";;
*) exit 99;;
esac
"#
            ),
        )
        .unwrap();
        fs::set_permissions(cli, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            invoke(home, "auth-status", agent, true)["authentication"],
            "required"
        );
        assert!(!home.join("logins").exists());
        for _ in 0..2 {
            assert_eq!(
                invoke(home, "login", agent, true)["authentication"],
                "authenticated"
            );
        }
        assert_eq!(
            fs::read_to_string(home.join("logins")).unwrap(),
            "attempt\n"
        );
    }
}

#[test]
fn an_unknown_status_never_starts_login_and_a_failed_login_never_returns_provider_output() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let cli = home.join("claude");
    for status in ["echo private-marker", "echo '{\"loggedIn\":false}'; exit 1"] {
        fs::write(&cli, format!("#!/bin/sh\ncase \"$*\" in\n'auth status') {status};;\n'auth login') echo private-marker >&2; echo attempted > \"$HOME/started\"; exit 1;;\nesac")).unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        let error = invoke(home, "login", "claude-code", false);
        assert_eq!(error["error"], "manual_login");
        assert!(error["detail"].as_str().unwrap().contains("/login"));
        assert_eq!(home.join("started").exists(), status.contains("loggedIn"));
    }
}

#[test]
fn same_path_replacement_during_the_final_probe_never_confirms_login() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let cli = home.join("claude");
    fs::write(&cli, r#"#!/bin/sh
case "$*" in
'auth status') if test -f "$HOME/granted"; then /bin/mv "$HOME/new" "$HOME/claude"; echo '{"loggedIn":true}'; else echo '{"loggedIn":false}'; exit 1; fi;;
'auth login') : > "$HOME/granted";;
esac"#).unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    fs::copy(&cli, home.join("new")).unwrap();
    let result = invoke(home, "login", "claude-code", false);
    assert!(
        result["detail"]
            .as_str()
            .unwrap()
            .contains("selection changed")
    );
}

#[test]
fn interrupting_read_only_status_reaps_the_cli_and_its_child() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let cli = home.join("claude");
    fs::write(
        &cli,
        "#!/bin/sh\n/bin/sleep 30 &\necho $! > \"$HOME/child\"\necho $$ > \"$HOME/probe\"\nwait\n",
    )
    .unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o755)).unwrap();
    let client = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home)
        .args(["auth-status", "claude-code"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !home.join("probe").exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "status probe did not start"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        Command::new("/bin/kill")
            .args(["-INT", &client.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    let result = client.wait_with_output().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap()["error"],
        "shutdown"
    );
    for file in ["child", "probe"] {
        let pid = fs::read_to_string(home.join(file)).unwrap();
        assert!(
            !Command::new("/bin/kill")
                .args(["-0", pid.trim()])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
}

#[test]
fn login_checks_npm_payload_even_without_an_updater() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let package = home.join("lib/node_modules/@openai/codex");
    let payload = package.join("vendor/x86_64-unknown-linux-musl/bin/codex");
    fs::create_dir_all(payload.parent().unwrap()).unwrap();
    fs::write(&payload, "before").unwrap();
    fs::write(
        package.join("package.json"),
        r#"{"name":"@openai/codex","bin":{"codex":"codex.js"}}"#,
    )
    .unwrap();
    let entry = package.join("codex.js");
    fs::write(&entry, format!("#!/bin/sh\ncase \"$*\" in\n'login status') /bin/mv \"$HOME/new\" '{}'\necho 'Not logged in'; exit 1;;\nlogin) : > \"$HOME/started\";;\nesac",payload.display())).unwrap();
    fs::set_permissions(&entry, fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(entry, home.join("codex")).unwrap();
    fs::write(home.join("new"), "replacement").unwrap();
    let result = invoke(home, "login", "codex", false);
    assert!(
        result["detail"]
            .as_str()
            .unwrap()
            .contains("selection changed")
    );
    assert!(!home.join("started").exists());
}

#[test]
fn read_only_status_rejects_a_replacement_during_the_probe() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let cli = home.join("claude");
    fs::write(
        &cli,
        r#"#!/bin/sh
case "$*" in
'auth status') /bin/mv "$HOME/new" "$HOME/claude"; echo '{"loggedIn":true}';;
*) : > "$HOME/started";;
esac"#,
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    fs::copy(&cli, home.join("new")).unwrap();
    let result = invoke(home, "auth-status", "claude-code", false);
    assert!(
        result["detail"]
            .as_str()
            .unwrap()
            .contains("selection changed")
    );
    assert!(!home.join("started").exists());
}

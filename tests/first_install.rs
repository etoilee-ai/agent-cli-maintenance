//! First-install planning uses an isolated source home and never downloads in this test.
use std::process::Command;

#[test]
fn first_install_has_a_public_json_plan_without_running_an_installer() {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_agent-cli-maintenance"))
        .env_clear()
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .env("LOCALAPPDATA", home.path().join("AppData/Local"))
        .env("PATH", home.path().join("empty-bin"))
        .args(["install-plan", "codex"])
        .output()
        .unwrap();
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        output.status.success(),
        "first-install planning must answer without installing: {answer}"
    );
    assert!(
        answer["action"].is_string(),
        "a typed install plan is required: {answer}"
    );
    let mut keys: Vec<_> = answer
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["action", "detail", "location", "publisher", "source"]
    );
    assert!(
        !home.path().join(".codex").exists(),
        "planning must remain read only"
    );
}

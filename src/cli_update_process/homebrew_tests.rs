use super::*;
use crate::{CliUpdateCommand, CliUpdateMethod, CliUpdatePlan};
use std::os::unix::fs::PermissionsExt;

fn script(path: &std::path::Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).expect("write fixture script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("make fixture executable");
}

#[test]
fn failed_refresh_only_allows_a_verified_newer_candidate_for_the_selected_cask() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let executable = root.join("selected");
    script(&executable, "cat version");
    let brew = root.join("brew");
    script(
        &brew,
        r#"case "$*" in
        'update --force') echo 'tap refresh failed' >&2; exit 1;;
        'info --json=v2 --cask tool') echo 'tap warning' >&2; cat catalog;;
        'upgrade --cask tool') touch upgraded;;
        *) exit 3;;
    esac"#,
    );
    let host = HostEnv {
        home: root.into(),
        vars: [("PATH".into(), "/usr/bin:/bin".into())].into(),
    };
    let installation = Installation {
        method: None,
        program: Some(brew),
        executable: Some(executable),
        remove_env: vec![],
        args: vec!["upgrade".into(), "--cask".into(), "tool".into()],
        plan: CliUpdatePlan {
            automatic: true,
            reason: None,
            commands: vec![CliUpdateCommand {
                method: CliUpdateMethod::Homebrew,
                command: String::new(),
            }],
        },
    };
    for (token, candidate, installed, allowed) in [
        ("tool", "0.172.0", "0.173.0", false),
        ("tool", "0.173.0", "0.173.0", false),
        ("another", "0.174.0", "0.173.0", false),
        ("tool", "latest", "0.173.0", false),
        ("tool", "0.174.0", "unreadable", false),
        ("tool", "0.174.0", "0.173.0", true),
    ] {
        std::fs::write(root.join("version"), format!("codex-cli {installed}")).unwrap();
        let catalog = serde_json::json!({"casks":[{"token":token, "version":candidate}]});
        std::fs::write(root.join("catalog"), catalog.to_string()).unwrap();
        let (_stop, stopping) = watch::channel(false);
        let adapter = crate::providers::CODEX;
        let outcome = run(
            &installation,
            adapter,
            &host,
            &Arc::new(Shutdown::default()),
            stopping,
            false,
            None,
        )
        .unwrap();
        assert_eq!(
            root.join("upgraded").exists(),
            allowed,
            "{token}, {candidate}, {installed}"
        );
        assert_eq!(outcome.success, allowed);
        if !allowed {
            assert!(outcome.detail.contains("brew update"), "{}", outcome.detail);
            assert!(outcome.detail.contains("tap refresh failed"));
        }
    }
}

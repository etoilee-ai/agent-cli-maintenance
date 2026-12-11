use super::*;
use crate::{HostEnv, shutdown::Shutdown};
use process_wrap::tokio::KillOnDrop;
use std::{process::Stdio, sync::Arc};
use tokio::sync::watch;

#[tokio::test(flavor = "current_thread")]
async fn polling_an_exited_leader_cannot_consume_its_tree_exit_confirmation() {
    let root = std::env::var("SYSTEMROOT").unwrap();
    // Exercise the non-interactive, pipe-backed host used by the real Windows installer.
    let mut command = CommandWrap::with_new(
        std::path::Path::new(&root).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        |command| {
            command
                .args(["-NoProfile", "-NonInteractive", "-Command", "exit 0"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        },
    );
    command.wrap(KillOnDrop).wrap(JobObject);
    let shutdown = Arc::new(Shutdown::default());
    let (mut child, work) =
        crate::process_child::spawn(&mut command, shutdown.admit().unwrap()).unwrap();
    // Cold PowerShell startup is separate from the two-second exit-confirmation assertion.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let observed = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(tokio::time::Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(
        observed.success(),
        "the fixture must exit successfully before cleanup: {observed}"
    );
    // Completion-port wrappers must not lose the last notification during repeated probes.
    for _ in 0..20 {
        assert_eq!(child.try_wait().unwrap(), Some(observed));
    }
    child.start_kill().unwrap();
    let status = tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .expect("tree confirmation remains available after leader probes")
        .unwrap();
    assert_eq!(
        status, observed,
        "tree cleanup must preserve the observed leader exit"
    );
    assert_eq!(
        (&*child as &dyn std::any::Any)
            .downcast_ref::<JobChild>()
            .unwrap()
            .active()
            .unwrap(),
        0
    );
    drop(child);
    work.confirm();
    shutdown.close();
    shutdown.wait(std::time::Instant::now()).unwrap();
}

#[tokio::test(flavor = "current_thread")]
async fn a_windows_installer_timeout_reaps_its_job_before_confirming_shutdown() {
    let temp = tempfile::tempdir().unwrap();
    let root = std::env::var("SYSTEMROOT").unwrap();
    let host = HostEnv {
        home: temp.path().into(),
        vars: [("SYSTEMROOT".into(), root.clone().into())].into(),
    };
    let command = crate::Installation {
        method: None,
        plan: crate::CliUpdatePlan {
            automatic: true,
            reason: None,
            commands: vec![],
        },
        program: Some(
            std::path::Path::new(&root).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        ),
        args: [
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ]
        .map(String::from)
        .into(),
        executable: None,
        remove_env: vec![],
    };
    let shutdown = Arc::new(Shutdown::default());
    let (_cancel, stopping) = watch::channel(false);
    let result = crate::cli_update_process::execute(
        &command,
        &host,
        &shutdown,
        stopping,
        Duration::from_millis(100),
    )
    .await
    .unwrap();
    assert!(result.timed_out);
    shutdown.close();
    shutdown.wait(std::time::Instant::now()).unwrap();
}

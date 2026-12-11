//! Compiled here, against extracted candidate crates, and in a fresh registry consumer.
use agent_cli_maintenance::{
    Error, ExecutionOptions, HostEnv, MaintenanceClient, OperationOptions, PlannedUpdate, Target,
    Version, providers, shutdown::ShutdownError,
};

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // The consumer executable doubles as a controlled native CLI in its isolated host.
    if std::env::var_os("MAINTENANCE_CONSUMER_FIXTURE").is_some() {
        let marker = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join("updated");
        match std::env::args().nth(1).as_deref() {
            Some("--version") => println!(
                "{} (Claude Code)",
                if marker.exists() { "2.1.90" } else { "2.1.89" }
            ),
            Some("update") => std::fs::write(marker, "updated")?,
            _ => return Err("unexpected fixture invocation".into()),
        }
        return Ok(());
    }
    let home = tempfile::tempdir()?;
    let cli = home
        .path()
        .join(if cfg!(windows) { "codex.cmd" } else { "codex" });
    std::fs::write(
        &cli,
        if cfg!(windows) {
            "@echo off\r\necho codex-cli 0.1.0\r\n"
        } else {
            "#!/bin/sh\necho codex-cli 0.1.0\n"
        },
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755))?;
    }
    let mut host = HostEnv {
        home: home.path().into(),
        ..Default::default()
    };
    for key in ["SYSTEMROOT", "WINDIR", "COMSPEC"] {
        if let Some(value) = std::env::var_os(key) {
            host.vars.insert(key.into(), value);
        }
    }
    host.vars
        .insert("AGENT_CLI_CODEX_PATH".into(), cli.into_os_string());
    let host_gate = std::sync::Arc::new(agent_cli_maintenance::shutdown::Shutdown::default());
    let client = MaintenanceClient::with_shutdown(host, host_gate.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(owned_plan_consumer())?;
    runtime.block_on(cleanup_consumer())?;
    runtime.block_on(async {
        let options = OperationOptions {
            requirements: agent_cli_maintenance::Requirements {
                minimum: Some(Version::new(1, 0, 0)),
                ..Default::default()
            },
            ..Default::default()
        };
        let verified = client
            .spawn(options, |client, options| {
                client.verify(providers::CODEX, options)
            })?
            .wait()
            .await?;
        assert_eq!(verified.installation.version, Version::new(0, 1, 0));
        assert!(!verified.satisfies_requirements());
        let options = OperationOptions::default();
        options.cancellation.cancel();
        let operation = client.spawn(options, |client, options| {
            client.inspect(providers::CODEX, options)
        })?;
        assert!(operation.cancellation().is_cancelled());
        let error = operation.wait().await.unwrap_err();
        assert!(matches!(
            error.root(),
            Error::Shutdown(ShutdownError::Stopping)
        ));
        assert!(matches!(
            error.response().category,
            agent_cli_maintenance::ErrorCategory::Cancellation
        ));
        let prepared = client
            .spawn(OperationOptions::default(), |client, options| {
                client.prepare_update(providers::CODEX, options)
            })?
            .wait()
            .await?;
        assert!(prepared.requirements().minimum.is_none());
        drop(prepared);
        client
            .shutdown(std::time::Instant::now() + std::time::Duration::from_secs(1))
            .await?;
        Ok::<_, Error>(())
    })?;
    client.close();
    client.wait_closed(std::time::Instant::now() + std::time::Duration::from_secs(1))?;
    let _: agent_cli_contract::CliAuthentication =
        agent_cli_maintenance::CliAuthentication::Unknown;
    assert_eq!(
        agent_cli_contract::PROTOCOL_VERSION,
        agent_cli_maintenance::PROTOCOL_VERSION
    );
    println!("independent Rust facade consumer passed");
    Ok(())
}

async fn cleanup_consumer() -> Result<(), Error> {
    let gate = std::sync::Arc::new(agent_cli_maintenance::shutdown::Shutdown::default());
    let original = MaintenanceClient::with_shutdown(HostEnv::default(), gate.clone());
    let derived = original.with_environment(HostEnv::default());
    let error = derived
        .spawn(OperationOptions::default(), |_, _| -> Result<(), Error> {
            Err(ShutdownError::Unconfirmed.into())
        })?
        .wait()
        .await
        .unwrap_err();
    assert!(matches!(
        error.stage(),
        Some(agent_cli_maintenance::Stage::Cleanup)
    ));
    assert!(original.status().unconfirmed);
    let replacement = MaintenanceClient::with_shutdown(HostEnv::default(), gate);
    assert_eq!(
        replacement.check_admission(),
        Err(ShutdownError::Unconfirmed)
    );
    assert_eq!(
        replacement.shutdown(std::time::Instant::now()).await,
        Err(ShutdownError::Unconfirmed)
    );
    Ok(())
}

async fn owned_plan_consumer() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    fn assert_send_static<T: Send + 'static>() {}
    assert_send_static::<PlannedUpdate>();
    let home = tempfile::tempdir()?;
    let bin = home.path().join(".local/bin");
    std::fs::create_dir_all(&bin)?;
    let versions = home.path().join(".local/share/claude/versions");
    std::fs::create_dir_all(&versions)?;
    #[cfg(unix)]
    {
        let executable = versions.join("consumer-fixture");
        std::fs::copy(std::env::current_exe()?, &executable)?;
        std::os::unix::fs::symlink(executable, bin.join("claude"))?;
    }
    #[cfg(windows)]
    std::fs::copy(std::env::current_exe()?, bin.join("claude.exe"))?;
    let mut host = HostEnv {
        home: home.path().into(),
        ..Default::default()
    };
    for key in ["SYSTEMROOT", "WINDIR", "COMSPEC"] {
        if let Some(value) = std::env::var_os(key) {
            host.vars.insert(key.into(), value);
        }
    }
    host.vars.insert("PATH".into(), bin.into_os_string());
    host.vars
        .insert("MAINTENANCE_CONSUMER_FIXTURE".into(), "1".into());
    let client = MaintenanceClient::new(host);
    let mut options = OperationOptions::default();
    options.requirements.minimum = Some(Version::new(99, 0, 0));
    let first_request = client.spawn(options.clone(), |client, options| {
        let name = format!("Runtime adapter {}", std::process::id());
        client.prepare_update(
            Target {
                name: &name,
                ..providers::CLAUDE_CODE
            },
            options,
        )
    })?;
    // The original name and preparation task are gone before the host stores the plan.
    let prepared = first_request.wait().await?;
    options.requirements.minimum = None;
    let mut pending = std::collections::HashMap::new();
    pending.insert(42, prepared);
    assert!(!home.path().join("updated").exists());
    let (send, receive) = tokio::sync::oneshot::channel::<PlannedUpdate>();
    assert!(send.send(pending.remove(&42).unwrap()).is_ok());
    // A later request consumes the stored plan only after host authorization.
    let result = tokio::spawn(async move {
        let prepared = receive.await.unwrap();
        assert_eq!(
            prepared.requirements().minimum,
            Some(Version::new(99, 0, 0))
        );
        prepared
            .spawn(ExecutionOptions::default(), |_| {})?
            .wait()
            .await
    })
    .await??;
    assert_eq!(result.before.unwrap().version, Version::new(2, 1, 89));
    assert_eq!(result.after.installation.version, Version::new(2, 1, 90));
    assert!(!result.after.satisfies_requirements());
    assert_eq!(result.after.minimum, Some(Version::new(99, 0, 0)));
    client
        .shutdown(std::time::Instant::now() + std::time::Duration::from_secs(1))
        .await?;
    Ok(())
}

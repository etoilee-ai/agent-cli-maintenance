//! Compiled here, against extracted candidate crates, and in a fresh registry consumer.
use agent_cli_maintenance::{
    Error, HostEnv, MaintenanceClient, OperationOptions, Version, providers,
    shutdown::ShutdownError,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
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

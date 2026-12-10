//! This same source is compiled here and in a fresh crates.io consumer after publication.
fn main() {
    assert_eq!(agent_cli_maintenance::providers::CODEX.cli.program, "codex");
    let _: agent_cli_contract::CliAuthentication =
        agent_cli_maintenance::CliAuthentication::Unknown;
    let _ = agent_cli_maintenance::Requirements::default();
    assert_eq!(agent_cli_contract::PROTOCOL_VERSION, 2);
    assert_eq!(agent_cli_maintenance::PROTOCOL_VERSION, 2);
    let error: agent_cli_maintenance::Error = agent_cli_contract::CliProbeError::MissingCli {
        program: "codex".into(),
        override_variable: "AGENT_CLI_CODEX_PATH".into(),
    }
    .into();
    assert!(matches!(error, agent_cli_maintenance::Error::Probe(_)));
    println!("published Rust consumer passed");
}

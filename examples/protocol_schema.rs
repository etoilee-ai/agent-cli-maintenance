//! Emit the schema used to generate the npm protocol types.
fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(
            &schemars::generate::SchemaSettings::draft2020_12()
                .for_serialize()
                .into_generator()
                .into_root_schema_for::<agent_cli_contract::ProtocolMessage>()
        )
        .unwrap()
    );
}

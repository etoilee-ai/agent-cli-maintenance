//! One JSON response on stdout; update progress on stderr.
use agent_cli_maintenance::{Error, Requirements, Version};
use serde_json::{Value, json};
use std::process::ExitCode;

const USAGE: &str = concat!(
    env!("CARGO_BIN_NAME"),
    " <capabilities|discover|doctor|check|resolve|inspect|plan|update|verify|install-plan|install|auth-status|login-plan|login> <agent-id> [--minimum VERSION] [--channel-version VERSION] [--expect-target KEY] [--remembered-launcher PATH] [--search-dir DIR]... [--probe] [--bind-probe] [--expect-probe KEY] [--<probe|authentication|update|install|download-stall|login|cleanup|total>-timeout-ms MS]..."
);

fn main() -> ExitCode {
    let (response, ok) = match run() {
        Ok(pair) => pair,
        Err(error) => (
            error_response(error.at_stage(agent_cli_maintenance::Stage::Request)),
            false,
        ),
    };
    println!("{response}");
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn encode(value: &impl serde::Serialize) -> Result<Value, Error> {
    serde_json::to_value(value)
        .map_err(|error| Error::Message(format!("cannot encode maintenance response: {error}")))
}

fn error_response(error: Error) -> Value {
    encode(&error.response()).unwrap_or_else(|e| {
        json!({"error":"failed", "category":"environment", "stage":"environment", "detail": e.to_string()})
    })
}

fn run() -> Result<(Value, bool), Error> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let cancel_stdin = args.iter().any(|arg| arg == "--cancel-stdin");
    args.retain(|arg| arg != "--cancel-stdin");
    if args == ["--help"] || args == ["-h"] {
        return Ok((
            json!({"usage": USAGE, "doctor": "doctor [codex|claude-code] [--probe]", "agents": ["codex", "claude-code"]}),
            true,
        ));
    }
    if args == ["--version"] {
        return Ok((
            json!({"name": env!("CARGO_BIN_NAME"), "version": env!("CARGO_PKG_VERSION"), "protocol_version": agent_cli_maintenance::PROTOCOL_VERSION}),
            true,
        ));
    }
    // The provider-less shortcut is CLI-only. Typed transports request one report.
    if !cancel_stdin && (args == ["doctor"] || args == ["doctor", "--probe"]) {
        let host = agent_cli_maintenance::host_env_from_process()
            .map_err(|e| Error::from(e).at_stage(agent_cli_maintenance::Stage::Environment))?;
        let reports = [
            agent_cli_maintenance::providers::CODEX,
            agent_cli_maintenance::providers::CLAUDE_CODE,
        ]
        .into_iter()
        .map(|target| agent_cli_maintenance::doctor_interruptible(&host, target, args.len() == 2))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.at_stage(agent_cli_maintenance::Stage::Discovery))?;
        return Ok((json!({"reports": reports}), true));
    }
    let usage = || Error::Message(USAGE.into());
    let [operation, agent, options @ ..] = &args[..] else {
        return Err(usage());
    };
    let target = agent_cli_maintenance::providers::get(agent)
        .ok_or_else(|| Error::Message(format!("unknown adapter: {agent}")))?;
    if operation == "capabilities" {
        if !options.is_empty() {
            return Err(usage());
        }
        return Ok((encode(&agent_cli_maintenance::capabilities(target))?, true));
    }
    let mut requirements = Requirements::default();
    let mut expected = None;
    let mut remembered = None;
    let mut budgets = None;
    let mut search_dirs = Vec::new();
    let mut probe = false;
    let mut options = options.iter();
    while let Some(option) = options.next() {
        if !probe
            && ((matches!(operation.as_str(), "discover" | "doctor") && option == "--probe")
                || (operation == "resolve" && option == "--bind-probe"))
        {
            probe = true;
            continue;
        }
        let value = options.next().ok_or_else(usage)?;
        if let Some(phase) = option
            .strip_prefix("--")
            .and_then(|s| s.strip_suffix("-timeout-ms"))
        {
            let limits = budgets.get_or_insert_with(agent_cli_maintenance::TimeoutOptions::default);
            let slot = match (operation.as_str(), phase) {
                (
                    "check" | "verify" | "inspect" | "install-plan" | "install" | "update",
                    "probe",
                ) => &mut limits.probe_ms,
                (
                    "check" | "auth-status" | "login-plan" | "login" | "install",
                    "authentication",
                ) => &mut limits.authentication_ms,
                ("discover" | "doctor", "probe") => &mut limits.probe_ms,
                ("install", "download-stall")
                    if agent_cli_maintenance::capabilities(target).download_stall_timeout =>
                {
                    &mut limits.download_stall_ms
                }
                ("install", "install") => &mut limits.install_ms,
                ("update", "update") => &mut limits.update_ms,
                ("login", "login") => &mut limits.login_ms,
                ("resolve" | "plan", _) => return Err(usage()),
                (_, "total") => &mut limits.total_ms,
                (_, "cleanup") => &mut limits.cleanup_ms,
                _ => return Err(usage()),
            };
            if slot.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(usage());
            }
            *slot = Some(value.parse().map_err(|_| usage())?);
            continue;
        }
        if option == "--search-dir" {
            search_dirs.push(std::path::PathBuf::from(value));
            continue;
        }
        if matches!(
            operation.as_str(),
            "check" | "resolve" | "plan" | "login" | "auth-status" | "login-plan"
        ) && option == "--remembered-launcher"
        {
            let path = std::path::Path::new(value);
            if !path.is_absolute() || remembered.replace(path).is_some() {
                return Err(usage());
            }
            continue;
        }
        if (matches!(operation.as_str(), "update" | "auth-status") && option == "--expect-target")
            || (operation == "inspect" && option == "--expect-probe")
        {
            if value.is_empty() || expected.replace(value.as_str()).is_some() {
                return Err(usage());
            }
            continue;
        }
        let slot = match (operation.as_str(), option.as_str()) {
            ("check" | "verify" | "update" | "install" | "install-plan", "--minimum") => {
                &mut requirements.minimum
            }
            ("check" | "verify" | "update" | "install" | "install-plan", "--channel-version") => {
                &mut requirements.channel_version
            }
            _ => return Err(usage()),
        };
        if slot.is_some() {
            return Err(usage());
        }
        *slot = Some(Version::parse(value).map_err(|e| Error::Message(e.to_string()))?);
    }
    if matches!(operation.as_str(), "discover" | "doctor")
        && !probe
        && budgets
            .as_ref()
            .is_some_and(|limits| limits.probe_ms.is_some() || limits.cleanup_ms.is_some())
    {
        return Err(usage());
    }
    let host = agent_cli_maintenance::host_env_from_process()
        .map_err(|e| Error::from(e).at_stage(agent_cli_maintenance::Stage::Environment))?;
    let host = agent_cli_maintenance::cli::with_search_dirs(host, &search_dirs)?;
    let stage = match operation.as_str() {
        "inspect" => agent_cli_maintenance::Stage::Inspect,
        "verify" => agent_cli_maintenance::Stage::Verify,
        "update" => agent_cli_maintenance::Stage::Update,
        "install" => agent_cli_maintenance::Stage::Install,
        "discover" | "doctor" | "check" | "resolve" | "plan" | "install-plan" => {
            agent_cli_maintenance::Stage::Discovery
        }
        "auth-status" | "login-plan" => agent_cli_maintenance::Stage::Authentication,
        "login" => agent_cli_maintenance::Stage::Login,
        _ => agent_cli_maintenance::Stage::Request,
    };
    if matches!(operation.as_str(), "update" | "install" | "login") {
        transport_paths(&host, target)
            .map_err(|error| error.at_stage(agent_cli_maintenance::Stage::Environment))?;
    }
    if cancel_stdin || matches!(operation.as_str(), "plan" | "resolve") {
        let options = agent_cli_maintenance::OperationOptions {
            requirements,
            timeouts: budgets.map(Into::into).unwrap_or_default(),
            expected_target: expected.map(str::to_owned),
            ..Default::default()
        };
        if cancel_stdin {
            let cancel = options.cancellation.clone();
            std::thread::spawn(move || {
                use std::io::BufRead;
                // One bounded control message; EOF alone is not cancellation.
                let mut line = Vec::new();
                use std::io::Read;
                let input = std::io::stdin();
                if input.lock().take(32).read_until(b'\n', &mut line).is_ok() && line == b"cancel\n"
                {
                    cancel.cancel();
                }
            });
        }
        return client_run(
            agent_cli_maintenance::MaintenanceClient::new(host),
            target,
            operation,
            &options,
            remembered,
            probe,
        )
        .map_err(|error| error.at_stage(stage));
    }
    let execute = || match operation.as_str() {
        "doctor" => Ok((
            encode(&agent_cli_maintenance::doctor_interruptible(
                &host, target, probe,
            )?)?,
            true,
        )),
        "discover" => Ok((
            encode(&agent_cli_maintenance::discover_interruptible(
                &host, target, probe,
            )?)?,
            true,
        )),
        "check" => Ok((
            encode(&agent_cli_maintenance::check_interruptible(
                &host,
                target,
                &requirements,
                remembered,
            )?)?,
            true,
        )),
        "login-plan" => Ok((
            encode(&agent_cli_maintenance::login_plan_interruptible(
                &host, target, remembered,
            )?)?,
            true,
        )),
        "auth-status" | "login" => {
            let status = if operation == "login" {
                agent_cli_maintenance::login_interruptible_for(&host, target, remembered)?
            } else {
                agent_cli_maintenance::auth_status_interruptible_for(
                    &host, target, remembered, expected,
                )?
            };
            Ok((
                json!({"authentication": status}),
                operation == "auth-status"
                    || status == agent_cli_maintenance::CliAuthentication::Authenticated,
            ))
        }
        "inspect" => {
            let inspection = match expected {
                Some(key) => {
                    agent_cli_maintenance::inspect_bound_interruptible(&host, target, key)?
                }
                None => agent_cli_maintenance::inspect_interruptible(&host, target)?,
            };
            Ok((encode(&inspection)?, true))
        }
        "install-plan" => Ok((
            encode(
                &(agent_cli_maintenance::install_plan_interruptible(&host, target, &requirements)?),
            )?,
            true,
        )),
        "install" => {
            let installed = agent_cli_maintenance::install_with_progress(
                &host,
                target,
                &requirements,
                true,
                install_progress,
            )?;
            Ok((encode(&(installed))?, true))
        }
        "verify" => {
            let verified =
                agent_cli_maintenance::verify_interruptible(&host, target, &requirements)?;
            Ok((encode(&(verified))?, verified.satisfies_requirements()))
        }
        "update" => {
            let updated = agent_cli_maintenance::update_with_expected_target(
                &host,
                target,
                &requirements,
                expected,
                true,
                |phase| {
                    eprintln!("{}", json!({"phase": phase}));
                },
            )?;
            Ok((encode(&(updated))?, updated.after.satisfies_requirements()))
        }
        _ => Err(usage()),
    };
    match budgets {
        Some(overrides) => agent_cli_maintenance::with_timeouts(overrides, execute),
        None => execute(),
    }
    .map_err(|error: Error| error.at_stage(stage))
}

fn install_progress(
    event: agent_cli_maintenance::ProgressEvent<agent_cli_maintenance::CliInstallPhase>,
) {
    eprintln!("{}", json!(event));
}

// The JSON adapter requires representable result paths before permitting side effects.
// Rust callers retain native paths and can perform the same operation without this constraint.
fn transport_paths(
    host: &agent_cli_maintenance::HostEnv,
    target: agent_cli_maintenance::Target<'_>,
) -> Result<(), Error> {
    encode(&host.home)?;
    encode(&agent_cli_maintenance::config_path(
        host,
        target.config_variable,
        target.default_config_directory,
    ))?;
    encode(&agent_cli_maintenance::plan_update(host, target))?;
    if let Some(recipe) = target.recipe.and_then(|recipe| recipe.standalone) {
        encode(&recipe.launcher_path(host))?;
    }
    Ok(())
}

fn client_run(
    client: agent_cli_maintenance::MaintenanceClient,
    target: agent_cli_maintenance::Target<'_>,
    operation: &str,
    options: &agent_cli_maintenance::OperationOptions,
    remembered: Option<&std::path::Path>,
    probe: bool,
) -> Result<(Value, bool), Error> {
    match operation {
        "doctor" => Ok((encode(&client.doctor(target, options, probe)?)?, true)),
        "discover" => Ok((encode(&client.discover(target, options, probe)?)?, true)),
        "check" => Ok((encode(&client.check(target, options, remembered)?)?, true)),
        "resolve" if probe => {
            let (launch, key) = client.prepare_probe(target, options, remembered)?;
            let mut response = encode(&launch)?;
            response["probe_key"] = Value::String(key);
            Ok((response, true))
        }
        "resolve" => Ok((encode(&client.resolve(target, options, remembered)?)?, true)),
        "inspect" => {
            let inspection = match &options.expected_target {
                Some(key) => client.inspect_bound(target, options, key)?,
                None => client.inspect(target, options)?,
            };
            Ok((encode(&inspection)?, true))
        }
        "plan" => Ok((
            encode(
                client
                    .prepare_update_for(target, options, remembered)?
                    .plan(),
            )?,
            true,
        )),
        "install-plan" => Ok((encode(&(client.plan_install(target, options)?))?, true)),
        "verify" => {
            let result = client.verify(target, options)?;
            Ok((encode(&(result))?, result.satisfies_requirements()))
        }
        "update" => {
            let result = client.update(target, options, |phase| {
                eprintln!("{}", json!({"phase": phase}))
            })?;
            Ok((encode(&(result))?, result.after.satisfies_requirements()))
        }
        "install" => Ok((
            encode(&(client.install_with_progress(target, options, install_progress)?))?,
            true,
        )),
        "login-plan" => Ok((
            encode(&client.login_plan(target, options, remembered)?)?,
            true,
        )),
        "auth-status" | "login" => {
            let result = if operation == "login" {
                client.login_for(target, options, remembered)?
            } else {
                client.auth_status_for(target, options, remembered)?
            };
            Ok((
                json!({"authentication": result}),
                operation == "auth-status"
                    || result == agent_cli_maintenance::CliAuthentication::Authenticated,
            ))
        }
        _ => Err(Error::Message(USAGE.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_cli_maintenance::shutdown::ShutdownError;

    #[cfg(unix)]
    #[test]
    fn native_paths_that_json_cannot_represent_return_errors() {
        use std::os::unix::ffi::OsStringExt;
        let path = std::path::PathBuf::from(std::ffi::OsString::from_vec(vec![255]));
        assert!(encode(&path).is_err());
    }

    #[test]
    fn shutdown_recovery_does_not_require_parsing_diagnostics() {
        for (reason, expected) in [
            (ShutdownError::Stopping, "stopping"),
            (ShutdownError::Unconfirmed, "unconfirmed"),
        ] {
            let response = error_response(reason.into());
            assert_eq!(response["error"], "shutdown");
            assert_eq!(response["reason"], expected);
            assert!(response["detail"].is_string());
        }
        assert!(error_response(Error::Busy).get("reason").is_none());
    }
}

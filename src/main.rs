//! One JSON response on stdout; update progress on stderr.
use agent_cli_maintenance::{Error, Requirements, Version};
use serde_json::{Value, json};
use std::process::ExitCode;

const USAGE: &str = concat!(
    env!("CARGO_BIN_NAME"),
    " <inspect|plan|update|verify|install-plan|install|auth-status|login> <agent-id> [--minimum VERSION] [--channel-version VERSION] [--expect-target KEY]"
);

fn main() -> ExitCode {
    let (response, ok) = match run() {
        Ok(pair) => pair,
        Err(error) => (error_response(error), false),
    };
    println!("{response}");
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn error_response(error: Error) -> Value {
    let code = match &error {
        Error::Manual(_) => "manual_required",
        Error::TargetChanged => "target_changed",
        Error::ManualLogin(_) => "manual_login",
        Error::Busy => "busy",
        Error::Shutdown(_) => "shutdown",
        Error::TimedOut | Error::HomebrewConfirmationTimedOut(_) => "timed_out",
        Error::Installer(_) => "installer_failed",
        Error::InstallPlan(_) => "plan_changed",
        Error::Integrity => "integrity_failed",
        Error::Verification(_) => "verification_failed",
        _ => "failed",
    };
    let mut response = json!({"error": code, "detail": error.to_string()});
    if let Error::Shutdown(reason) = &error {
        response["reason"] = json!(reason);
    }
    if let Error::Manual(policy) = error {
        response["plan"] = json!(policy);
    } else if let Error::InstallPlan(policy) = error {
        response["plan"] = json!(policy);
    }
    response
}

fn run() -> Result<(Value, bool), Error> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] || args == ["-h"] {
        return Ok((
            json!({"usage": USAGE, "agents": ["codex", "claude-code"]}),
            true,
        ));
    }
    if args == ["--version"] {
        return Ok((
            json!({"name": env!("CARGO_BIN_NAME"), "version": env!("CARGO_PKG_VERSION"), "protocol_version": agent_cli_maintenance::PROTOCOL_VERSION}),
            true,
        ));
    }
    let usage = || Error::Message(USAGE.into());
    let [operation, agent, options @ ..] = &args[..] else {
        return Err(usage());
    };
    let mut requirements = Requirements::default();
    let mut expected = None;
    for pair in options.chunks(2) {
        let [option, value] = pair else {
            return Err(usage());
        };
        if operation == "update" && option == "--expect-target" {
            if value.is_empty() || expected.replace(value.as_str()).is_some() {
                return Err(usage());
            }
            continue;
        }
        let slot = match (operation.as_str(), option.as_str()) {
            ("verify" | "update" | "install" | "install-plan", "--minimum") => {
                &mut requirements.minimum
            }
            ("verify" | "update" | "install" | "install-plan", "--channel-version") => {
                &mut requirements.channel_version
            }
            _ => return Err(usage()),
        };
        if slot.is_some() {
            return Err(usage());
        }
        *slot = Some(Version::parse(value).map_err(|e| Error::Message(e.to_string()))?);
    }
    let host = agent_cli_maintenance::host_env_from_process()?;
    let target = agent_cli_maintenance::providers::get(agent)
        .ok_or_else(|| Error::Message(format!("unknown adapter: {agent}")))?;
    match operation.as_str() {
        "auth-status" | "login" => {
            let status = if operation == "login" {
                agent_cli_maintenance::login_interruptible(&host, target)?
            } else {
                agent_cli_maintenance::auth_status_interruptible(&host, target)?
            };
            Ok((
                json!({"authentication": status}),
                operation == "auth-status"
                    || status == agent_cli_maintenance::CliAuthentication::Authenticated,
            ))
        }
        "inspect" => Ok((
            json!(agent_cli_maintenance::inspect_interruptible(&host, target)?),
            true,
        )),
        "plan" => Ok((
            json!(agent_cli_maintenance::plan_update(&host, target)),
            true,
        )),
        "install-plan" => Ok((
            json!(agent_cli_maintenance::install_plan_interruptible(
                &host,
                target,
                &requirements
            )?),
            true,
        )),
        "install" => {
            let installed =
                agent_cli_maintenance::install(&host, target, &requirements, true, |phase| {
                    eprintln!("{}", json!({"phase": phase}));
                })?;
            Ok((json!(installed), true))
        }
        "verify" => {
            let verified =
                agent_cli_maintenance::verify_interruptible(&host, target, &requirements)?;
            Ok((json!(verified), verified.satisfies_requirements()))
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
            Ok((json!(updated), updated.after.satisfies_requirements()))
        }
        _ => Err(usage()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_cli_maintenance::shutdown::ShutdownError;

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

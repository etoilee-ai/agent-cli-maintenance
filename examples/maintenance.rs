//! A small caller: policy, signals and presentation live here, not in the library.
use agent_cli_maintenance::{
    Error, MaintenanceClient, OperationOptions, Target, Version, providers,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{future::Future, time::Duration};

const HELP: &str = "maintenance demo [--agent codex|claude-code] [--action ACTION]
  ACTION: inspect (default), verify, plan, install-plan, update, install, auth-status, login
  --minimum VERSION          Caller-owned minimum; no default
  --channel-version VERSION  Caller-known channel version; no default
  --cancel-after-ms N         Request cancellation after N milliseconds
  --cancel-stdin              First stdin line must be exactly cancel followed by LF
Update/install/login explicitly authorize those operations. Ctrl-C (and Unix SIGTERM)
requests cancellation and waits for cleanup. See docs/examples.md.";

struct Arguments {
    target: Target<'static>,
    action: String,
    options: OperationOptions,
    cancel_after: Option<Duration>,
    cancel_stdin: bool,
}

fn arguments() -> Result<Arguments, String> {
    let mut result = Arguments {
        target: providers::CODEX,
        action: "inspect".into(),
        options: OperationOptions::default(),
        cancel_after: None,
        cancel_stdin: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--cancel-stdin" {
            result.cancel_stdin = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--agent" => {
                result.target = match value.as_str() {
                    "codex" => providers::CODEX,
                    "claude-code" => providers::CLAUDE_CODE,
                    _ => return Err(format!("unknown agent: {value}")),
                }
            }
            "--action" => result.action = value,
            "--minimum" => {
                result.options.requirements.minimum =
                    Some(Version::parse(&value).map_err(|e| e.to_string())?)
            }
            "--channel-version" => {
                result.options.requirements.channel_version =
                    Some(Version::parse(&value).map_err(|e| e.to_string())?)
            }
            "--cancel-after-ms" => {
                let milliseconds: u32 = value.parse().map_err(|_| "invalid cancellation delay")?;
                if milliseconds > i32::MAX as u32 {
                    return Err("cancellation delay exceeds 2147483647 ms".into());
                }
                result.cancel_after = Some(Duration::from_millis(milliseconds.into()));
            }
            _ => return Err(format!("unknown option: {flag}")),
        }
    }
    if ![
        "inspect",
        "verify",
        "plan",
        "install-plan",
        "update",
        "install",
        "auth-status",
        "login",
    ]
    .contains(&result.action.as_str())
    {
        return Err(format!("unknown action: {}", result.action));
    }
    if (result.options.requirements.minimum.is_some()
        || result.options.requirements.channel_version.is_some())
        && !["verify", "update", "install", "install-plan"].contains(&result.action.as_str())
    {
        return Err(
            "version requirements apply to verify, update, install and install-plan".into(),
        );
    }
    Ok(result)
}

fn response(value: impl Serialize, ok: bool) -> Result<Value, Error> {
    // This demo chooses JSON presentation. Native callers can retain native path values.
    let value = serde_json::to_value(value).map_err(|e| Error::Message(e.to_string()))?;
    Ok(json!({ "kind": "response", "ok": ok, "value": value }))
}

fn perform(
    client: &MaintenanceClient,
    args: &Arguments,
    options: &OperationOptions,
) -> Result<Value, Error> {
    let target = args.target;
    match args.action.as_str() {
        "inspect" => response(client.inspect(target, options)?, true),
        "verify" => {
            let value = client.verify(target, options)?;
            let ok = value.satisfies_requirements();
            response(value, ok)
        }
        "plan" => response(client.plan_update(target, options)?, true),
        "install-plan" => response(client.plan_install(target, options)?, true),
        "update" => {
            let plan = client.plan_update(target, options)?;
            eprintln!(
                "plan: {}",
                serde_json::to_string(&plan).map_err(|e| Error::Message(e.to_string()))?
            );
            if !plan.installation.plan.automatic {
                return Err(Error::Manual(Box::new(plan.installation.plan)));
            }
            let mut bound = options.clone();
            bound.expected_target = Some(plan.target_key.ok_or(Error::TargetChanged)?);
            // Execute the exact planned target. Never run the plan's display commands.
            let value = client.update(target, &bound, |phase| eprintln!("progress: {phase:?}"))?;
            let ok = value.after.satisfies_requirements();
            response(value, ok)
        }
        "install" => {
            let plan = client.plan_install(target, options)?;
            eprintln!("install plan: {plan:?}");
            let value =
                client.install(target, options, |phase| eprintln!("progress: {phase:?}"))?;
            let ok = value.after.satisfies_requirements();
            response(value, ok)
        }
        "auth-status" => response(
            json!({ "authentication": client.auth_status(target, options)? }),
            true,
        ),
        "login" => response(
            json!({ "authentication": client.login(target, options)? }),
            true,
        ),
        _ => unreachable!("validated action"),
    }
}

// Register before starting work. Only this executable owns process-wide signal policy.
fn interrupt() -> std::io::Result<impl Future<Output = ()>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut ctrl_c = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        Ok(async move {
            tokio::select! { _ = ctrl_c.recv() => {}, _ = terminate.recv() => {} }
        })
    }
    #[cfg(windows)]
    {
        let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
        let mut ctrl_break = tokio::signal::windows::ctrl_break()?;
        Ok(async move {
            tokio::select! { _ = ctrl_c.recv() => {}, _ = ctrl_break.recv() => {} }
        })
    }
}

async fn execute(args: Arguments) -> Result<Value, Error> {
    let signal = interrupt()?;
    let stdin = stdin_cancellation(args.cancel_stdin);
    let client = MaintenanceClient::from_process()?;
    let delay = args.cancel_after;
    let cleanup = args.options.timeouts.cleanup;
    let handle = client.spawn(args.options.clone(), move |client, options| {
        perform(client, &args, options)
    })?;
    let cancellation = handle.cancellation();
    let completion = handle.wait();
    tokio::pin!(completion);
    let timer = async {
        match delay {
            Some(delay) => tokio::time::sleep(delay).await,
            None => std::future::pending::<()>().await,
        }
    };
    let result = tokio::select! {
        biased;
        result = &mut completion => result,
        _ = async { tokio::select! { _ = signal => {}, _ = timer => {}, _ = stdin => {} } } => {
            client.close(); // Refuse admission before cancelling in-flight work.
            cancellation.cancel();
            completion.await // Keep the worker alive until it confirms cleanup.
        }
    };
    client.close();
    tokio::task::spawn_blocking(move || client.wait_closed(std::time::Instant::now() + cleanup))
        .await
        .map_err(|e| Error::Message(e.to_string()))??;
    result
}

async fn stdin_cancellation(enabled: bool) {
    if enabled {
        let (send, receive) = tokio::sync::oneshot::channel();
        // A plain thread avoids an idle stdin read blocking Tokio runtime shutdown.
        std::thread::spawn(move || {
            use std::io::{BufRead, Read};
            let mut line = Vec::new();
            if std::io::stdin()
                .lock()
                .take(32)
                .read_until(b'\n', &mut line)
                .is_ok()
                && line == b"cancel\n"
            {
                let _ = send.send(());
            }
        });
        if receive.await.is_ok() {
            return;
        }
    }
    // EOF, an invalid message and a disabled input are not cancellation requests.
    std::future::pending::<()>().await;
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    if std::env::args().skip(1).any(|arg| arg == "--help") {
        println!("{HELP}");
        return std::process::ExitCode::SUCCESS;
    }
    let args = match arguments() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}\n{HELP}");
            return std::process::ExitCode::from(2);
        }
    };
    let result = match execute(args).await {
        Ok(value) => value,
        Err(error) => json!({ "kind": "error", "ok": false, "error": error.response() }),
    };
    println!("{result}");
    std::process::ExitCode::from(u8::from(result["ok"] != true))
}

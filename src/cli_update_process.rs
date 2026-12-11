//! Owned package-manager work shares maintenance cancellation and shutdown tracking.

use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{HostEnv, shutdown::Shutdown};
use process_wrap::tokio::{CommandWrap, KillOnDrop};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::watch;

mod homebrew;

use crate::{Error, Target, cli_update_plan::Installation};

const TIMEOUT: Duration = Duration::from_secs(180);
const TAIL_LIMIT: usize = 16 * 1024;

type Tail = Arc<Mutex<VecDeque<u8>>>;

pub struct Outcome {
    pub success: bool,
    pub timed_out: bool,
    pub detail: String,
}

pub(super) fn run(
    installation: &Installation,
    target: Target<'_>,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    interruptible: bool,
    expected: Option<&str>,
) -> Result<Outcome, Error> {
    let runtime = crate::runtime::blocking()?;
    runtime.block_on(async {
        if interruptible {
            let mut interrupt = crate::interrupt::Interrupt::new(true)?;
            let (cancel, receiver) = watch::channel(false);
            let work = run_steps(installation, target, host, shutdown, receiver, expected);
            tokio::pin!(work);
            return tokio::select! {
                outcome = &mut work => outcome,
                _ = interrupt.cancelled() => {
                    shutdown.close();
                    cancel.send_replace(true);
                    work.await
                }
            };
        }
        run_steps(installation, target, host, shutdown, stopping, expected).await
    })
}

async fn run_steps(
    installation: &Installation,
    target: Target<'_>,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    expected: Option<&str>,
) -> Result<Outcome, Error> {
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    let mut refresh_diagnostic = None;
    if installation
        .plan
        .commands
        .first()
        .is_some_and(|command| command.method == crate::CliUpdateMethod::Homebrew)
    {
        // Explicit refresh avoids an old cached catalog repeatedly reporting an incompatible
        // installed version as current. All steps share one deadline and shutdown ownership.
        if let Some(key) = expected {
            crate::planned_update::matching(host, target, key)?;
        }
        let mut refresh = installation.clone();
        refresh.args = vec!["update".into(), "--force".into()];
        let outcome = execute(&refresh, host, shutdown, stopping.clone(), TIMEOUT).await?;
        if outcome.timed_out {
            return Ok(outcome);
        }
        if !outcome.success {
            match homebrew::confirm_upgrade(
                installation,
                target,
                host,
                shutdown,
                stopping.clone(),
                deadline,
            )
            .await
            {
                Ok(()) => refresh_diagnostic = Some(outcome.detail),
                Err(error @ Error::Shutdown(_)) => return Err(error),
                Err(error) => {
                    let detail = format!(
                        "Homebrew refresh failed. Fix the reported tap or catalog error, run `brew update`, then retry. The selected CLI was kept.\n{}",
                        outcome.detail
                    );
                    if matches!(error, Error::TimedOut) {
                        return Err(Error::HomebrewConfirmationTimedOut(format!(
                            "Homebrew version check timed out.\n{detail}"
                        )));
                    }
                    return Ok(Outcome {
                        success: false,
                        timed_out: false,
                        detail: format!("{error}\n{detail}"),
                    });
                }
            }
        }
    }
    let validated;
    let installation = if let Some(key) = expected {
        validated = crate::planned_update::matching(host, target, key)?;
        &validated
    } else {
        installation
    };
    let mut outcome = execute(
        installation,
        host,
        shutdown,
        stopping,
        deadline.saturating_duration_since(tokio::time::Instant::now()),
    )
    .await?;
    if let Some(detail) = refresh_diagnostic {
        outcome.detail = format!("{detail}\n{}", outcome.detail);
    }
    Ok(outcome)
}

pub(super) async fn execute(
    installation: &Installation,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    timeout: Duration,
) -> Result<Outcome, Error> {
    execute_with_output(installation, host, shutdown, stopping, timeout, None).await
}

async fn execute_with_output(
    installation: &Installation,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    timeout: Duration,
    stdout: Option<&mut Vec<u8>>,
) -> Result<Outcome, Error> {
    execute_command(
        installation,
        host,
        shutdown,
        stopping,
        timeout,
        stdout,
        CommandMode::Installer,
    )
    .await
}

// Login must inherit the host browser environment without forcing installer/CI conventions.
pub(crate) async fn execute_auth(
    installation: &Installation,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    timeout: Duration,
    stdout: Option<&mut Vec<u8>>,
) -> Result<Outcome, Error> {
    execute_command(
        installation,
        host,
        shutdown,
        stopping,
        timeout,
        stdout,
        CommandMode::Auth,
    )
    .await
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommandMode {
    Installer,
    Auth,
    TerminalLogin,
}

pub(crate) async fn execute_login(
    installation: &Installation,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    terminal: bool,
) -> Result<Outcome, Error> {
    execute_command(
        installation,
        host,
        shutdown,
        stopping,
        Duration::from_secs(300),
        None,
        if terminal {
            CommandMode::TerminalLogin
        } else {
            CommandMode::Auth
        },
    )
    .await
}

async fn execute_command(
    installation: &Installation,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    mut stopping: watch::Receiver<bool>,
    timeout: Duration,
    stdout: Option<&mut Vec<u8>>,
    mode: CommandMode,
) -> Result<Outcome, Error> {
    let deadline = tokio::time::Instant::now() + timeout;
    if *stopping.borrow() {
        return Err(crate::shutdown::ShutdownError::Stopping.into());
    }
    if tokio::time::Instant::now() >= deadline {
        return Ok(deadline_reached());
    }
    let program = installation
        .program
        .as_ref()
        .expect("automatic installation");
    let mut paths = crate::cli::search_dirs(host);
    if let Some(parent) = program.parent() {
        paths.insert(0, parent.to_path_buf());
    }
    if let Some(parent) = installation
        .executable
        .as_ref()
        .and_then(|path| path.parent())
    {
        paths.insert(0, parent.to_path_buf());
    }
    let path = std::env::join_paths(paths)?;
    let mut command = CommandWrap::with_new(program, |command| {
        #[cfg(unix)]
        if installation
            .plan
            .commands
            .first()
            .is_some_and(|c| c.method == crate::CliUpdateMethod::Native)
            && let Some(launcher) = &installation.executable
        {
            command.arg0(launcher);
        }
        command.args(&installation.args);
        crate::host::command_environment(
            command,
            host.vars
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str())),
            &path,
            Some(&host.home),
        );
        for key in &installation.remove_env {
            command.env_remove(key);
        }
        if mode == CommandMode::Installer {
            command.env("CI", "1").env("npm_config_yes", "true");
            command
                .env("HOMEBREW_NO_AUTO_UPDATE", "1")
                .env("HOMEBREW_NO_INSTALL_CLEANUP", "1");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    });
    contain(&mut command);
    if tokio::time::Instant::now() >= deadline {
        return Ok(deadline_reached());
    }
    let (mut child, work) = crate::process_child::spawn(&mut command, shutdown.admit()?)?;
    #[cfg(unix)]
    let group = nix::unistd::Pid::from_raw(
        i32::try_from(child.id().expect("child PID")).expect("PID fits"),
    );
    let tail = Tail::default();
    let terminal = mode == CommandMode::TerminalLogin;
    let out = tokio::spawn(drain(
        child.stdout().take().expect("piped stdout"),
        tail.clone(),
        stdout.is_some(),
        terminal,
    ));
    let err = tokio::spawn(drain(
        child.stderr().take().expect("piped stderr"),
        tail.clone(),
        false,
        terminal,
    ));
    // Probe only until deciding to stop. Then wait once, without cancelling a partially completed
    // group wait; cached leader exit alone cannot establish that descendants have exited.
    let result = tokio::select! {
        result = probe(&mut *child) => result.map(Some),
        () = tokio::time::sleep_until(deadline) => Ok(None),
        _ = crate::operation::cancelled(&mut stopping) => Ok(None),
    };
    let _ = child.start_kill();
    let exited = child.wait().await;
    #[cfg(unix)]
    let group_exited = tokio::time::timeout(
        Duration::from_secs(5),
        crate::process_child::wait_for_group_exit(|| nix::sys::signal::killpg(group, None), |_| {}),
    )
    .await;
    // Read EOF after tree cleanup so a fast exit does not drop diagnostics before the drains run.
    // A detached process can retain a pipe; it cannot hold maintenance open indefinitely.
    let (captured, _) = tokio::join!(finish_drain(out), finish_drain(err));
    if let (Some(destination), Some(bytes)) = (stdout, captured) {
        *destination = bytes;
    }
    let exited = exited?;
    #[cfg(unix)]
    group_exited.map_err(|_| crate::shutdown::ShutdownError::Unconfirmed)??;
    drop(child);
    work.confirm();
    if *stopping.borrow() {
        return Err(crate::shutdown::ShutdownError::Stopping.into());
    }
    let status = result?.map(|()| exited);
    #[cfg(unix)]
    if mode != CommandMode::Installer {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.and_then(|status| status.signal()) {
            // A child signal alone does not mean that the host is shutting down. Honor an
            // actual operation cancellation, otherwise report the failed authentication read.
            crate::interrupt::check()?;
            return Err(Error::Message(format!(
                "authentication command terminated by signal {signal}"
            )));
        }
    }
    let bytes: Vec<_> = tail
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .copied()
        .collect();
    let diagnostic = String::from_utf8_lossy(&bytes);
    Ok(Outcome {
        success: status.is_some_and(|status| {
            update_succeeded(
                installation
                    .plan
                    .commands
                    .first()
                    .map(|command| command.method),
                status.code(),
            )
        }),
        timed_out: status.is_none(),
        detail: format!(
            "{}\n{diagnostic}",
            status.map_or_else(|| "update timed out".into(), |status| status.to_string())
        ),
    })
}

fn update_succeeded(method: Option<crate::CliUpdateMethod>, code: Option<i32>) -> bool {
    // WinGet reports "no applicable update" with a nonzero HRESULT even when already current.
    // The selected CLI must still pass normal verification before the update succeeds.
    code == Some(0)
        || (method == Some(crate::CliUpdateMethod::Winget)
            && code.is_some_and(|code| u32::from_ne_bytes(code.to_ne_bytes()) == 0x8A15_002B))
}

fn deadline_reached() -> Outcome {
    Outcome {
        success: false,
        timed_out: true,
        detail: "update deadline reached before starting command".into(),
    }
}

pub(crate) fn contain(command: &mut CommandWrap) {
    command.wrap(KillOnDrop);
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
    #[cfg(windows)]
    command.wrap(crate::windows_job::JobObject);
}

pub(crate) async fn probe(
    child: &mut dyn process_wrap::tokio::ChildWrapper,
) -> std::io::Result<()> {
    // Observe without reaping on Unix. The zombie leader reserves the group ID until
    // the owner has signalled the group and can consume the real status with wait().
    #[cfg(unix)]
    let pid = rustix::process::Pid::from_raw(
        i32::try_from(child.id().expect("child PID")).expect("PID fits"),
    )
    .expect("positive PID");
    loop {
        #[cfg(unix)]
        let exited = {
            use rustix::process::{WaitId, WaitIdOptions, waitid};
            let flags = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
            match waitid(WaitId::Pid(pid), flags) {
                Ok(status) => status.is_some(),
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
        };
        #[cfg(windows)]
        let exited = child.try_wait()?.is_some();
        if exited {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn finish_drain(mut task: tokio::task::JoinHandle<Option<Vec<u8>>>) -> Option<Vec<u8>> {
    match tokio::time::timeout(Duration::from_secs(1), &mut task).await {
        Ok(result) => result.ok().flatten(),
        Err(_) => {
            task.abort();
            let _ = task.await;
            None
        }
    }
}

async fn drain(
    mut reader: impl AsyncRead + Unpin,
    tail: Tail,
    capture: bool,
    terminal: bool,
) -> Option<Vec<u8>> {
    // Only complete stdout is suitable for structured metadata. Continue draining oversized
    // output for process ownership and keep stderr in diagnostics only.
    let mut captured = capture.then(Vec::new);
    let mut buffer = [0; 4096];
    while let Ok(read) = reader.read(&mut buffer).await {
        if read == 0 {
            return captured;
        }
        if terminal {
            use std::io::Write;
            let _ = std::io::stderr().write_all(&buffer[..read]);
            continue;
        }
        if let Some(bytes) = &mut captured {
            if bytes.len() + read <= 64 * 1024 {
                bytes.extend_from_slice(&buffer[..read]);
            } else {
                captured = None;
            }
        }
        let mut tail = tail
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tail.extend(&buffer[..read]);
        let excess = tail.len().saturating_sub(TAIL_LIMIT);
        tail.drain(..excess);
    }
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_wingets_no_applicable_upgrade_code_can_continue_to_verification() {
        use crate::CliUpdateMethod;
        let current = i32::from_ne_bytes(0x8A15_002Bu32.to_ne_bytes());
        assert!(update_succeeded(
            Some(CliUpdateMethod::Winget),
            Some(current)
        ));
        assert!(!update_succeeded(
            Some(CliUpdateMethod::Native),
            Some(current)
        ));
        assert!(!update_succeeded(Some(CliUpdateMethod::Winget), Some(1)));
        assert!(!update_succeeded(Some(CliUpdateMethod::Winget), None));
    }
    use crate::{CliUpdatePlan, shutdown::ShutdownError};

    fn installation() -> Installation {
        Installation {
            plan: CliUpdatePlan {
                automatic: true,
                reason: None,
                commands: vec![],
            },
            program: Some("/bin/sh".into()),
            args: vec!["-c".into(), "sleep 30 & wait".into()],
            executable: None,
            remove_env: vec![],
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn an_exhausted_deadline_does_not_start_another_command() {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            vars: Default::default(),
        };
        let mut next = installation();
        next.program = Some(temp.path().join("must-not-be-started"));
        let shutdown = Arc::new(Shutdown::default());
        let (_stop, stopping) = watch::channel(false);
        let outcome = execute(&next, &host, &shutdown, stopping, Duration::ZERO)
            .await
            .expect(
                "an exhausted deadline must be reported before attempting to start the command",
            );
        assert!(outcome.timed_out);
        assert!(!outcome.success);
        shutdown.close();
        shutdown.wait(std::time::Instant::now()).unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_timeout_terminates_owned_descendants_and_confirms_shutdown() {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            vars: [("PATH".into(), "/usr/bin:/bin".into())].into(),
        };
        let shutdown = Arc::new(Shutdown::default());
        let (_stop, stopping) = watch::channel(false);
        let result = execute(
            &installation(),
            &host,
            &shutdown,
            stopping,
            Duration::from_millis(100),
        )
        .await
        .unwrap();
        assert!(result.timed_out);
        assert!(!result.success);
        shutdown.close();
        shutdown.wait(std::time::Instant::now()).unwrap();
    }

    #[tokio::test(flavor = "current_thread")]
    async fn quitting_cancels_the_installer_without_leaving_a_shutdown_registration() {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            vars: [("PATH".into(), "/usr/bin:/bin".into())].into(),
        };
        let shutdown = Arc::new(Shutdown::default());
        let (stop, stopping) = watch::channel(false);
        let installation = installation();
        let update = execute(
            &installation,
            &host,
            &shutdown,
            stopping,
            Duration::from_secs(30),
        );
        let stop_update = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            shutdown.close();
            stop.send_replace(true);
        };
        let (result, ()) = tokio::join!(update, stop_update);
        assert!(matches!(
            result,
            Err(Error::Shutdown(ShutdownError::Stopping))
        ));
        shutdown.wait(std::time::Instant::now()).unwrap();
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use crate::CliUpdatePlan;

    #[tokio::test(flavor = "current_thread")]
    async fn an_npm_cmd_shim_runs_with_literal_prefix_arguments_in_a_job() {
        let temp = tempfile::tempdir().unwrap();
        let manager = temp.path().join("npm.cmd");
        std::fs::write(&manager, "@echo off\r\necho %~1\r\nexit /b 0\r\n").unwrap();
        let prefix = temp.path().join("prefix with spaces");
        let installation = Installation {
            plan: CliUpdatePlan {
                automatic: true,
                reason: None,
                commands: vec![],
            },
            program: Some(manager),
            args: vec![prefix.to_string_lossy().into_owned()],
            executable: None,
            remove_env: vec![],
        };
        let host = HostEnv {
            home: temp.path().into(),
            vars: Default::default(),
        };
        let shutdown = Arc::new(Shutdown::default());
        let (_stop, stopping) = watch::channel(false);
        let result = execute(
            &installation,
            &host,
            &shutdown,
            stopping,
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert!(result.success, "{}", result.detail);
        assert!(result.detail.contains("prefix with spaces"));
        shutdown.close();
        shutdown.wait(std::time::Instant::now()).unwrap();
    }
}

#[cfg(all(test, unix))]
mod homebrew_tests;

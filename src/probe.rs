use crate::Error;
use crate::{CliProbeError, shutdown::ShutdownError};
use std::{ffi::OsStr, path::Path, process::Stdio, time::Duration};
const MAX_VERSION_BYTES: u64 = 64 * 1024;
pub(crate) const VERSION_TIMEOUT: Duration = Duration::from_secs(3);

/// Run a bounded, blocking version probe using only the supplied environment and PATH.
/// No process-wide signal handlers are installed. Async hosts must use `spawn_blocking`.
pub fn version_output<'a>(
    name: &str,
    executable: &Path,
    path: &OsStr,
    environment: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<u8>, Error> {
    output(name, executable, path, environment, None, false, None)
}

pub(crate) fn for_host(
    name: &str,
    executable: &Path,
    path: &OsStr,
    host: &crate::HostEnv,
    interruptible: bool,
    control: Option<&crate::operation::Control>,
) -> Result<Vec<u8>, Error> {
    output(
        name,
        executable,
        path,
        host.vars
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
        Some(&host.home),
        interruptible,
        control,
    )
}

fn output<'a>(
    name: &str,
    executable: &Path,
    path: &OsStr,
    environment: impl IntoIterator<Item = (&'a str, &'a str)>,
    home: Option<&Path>,
    interruptible: bool,
    control: Option<&crate::operation::Control>,
) -> Result<Vec<u8>, Error> {
    let mut control = control
        .cloned()
        .unwrap_or_else(crate::operation::Control::detached);
    control.check()?;
    let runtime = crate::runtime::blocking()?;
    runtime.block_on(async {
        use tokio::io::AsyncReadExt;
        let mut interrupt = crate::interrupt::Interrupt::new(interruptible)?;
        let gate = &control.shutdown;
        let mut command = process_wrap::tokio::CommandWrap::with_new(executable, |command| {
            crate::host::command_environment(command, environment, path, home);
            command
                .arg("--version")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
        });
        crate::cli_update_process::contain(&mut command);
        control.check()?;
        let mut admission = gate.admit()?;
        let completion = admission.completion();
        let (mut child, work) =
            crate::process_child::spawn(&mut command, admission).map_err(|error| {
                if matches!(error, Error::Shutdown(_)) {
                    return error;
                }
                if !completion.is_confirmed() {
                    Error::Shutdown(ShutdownError::Unconfirmed)
                } else {
                    CliProbeError::VersionCheck {
                        agent: name.into(),
                        detail: crate::SystemText::of(&error),
                    }
                    .into()
                }
            })?;
        #[cfg(unix)]
        let group = nix::unistd::Pid::from_raw(
            i32::try_from(child.id().expect("child PID")).expect("PID fits"),
        );
        let mut stdout = child
            .stdout()
            .take()
            .expect("piped stdout")
            .take(MAX_VERSION_BYTES + 1);
        // A cold Windows npm command shim starts cmd, Node and the platform binary.
        let timeout = if cfg!(windows)
            && executable
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd"))
        {
            Duration::from_secs(10)
        } else {
            VERSION_TIMEOUT
        };
        let read = tokio::time::timeout(timeout, async {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).await?;
            if bytes.len() as u64 > MAX_VERSION_BYTES {
                return Err(Error::Message(format!(
                    "{name} returned oversized version output"
                )));
            }
            crate::cli_update_process::probe(&mut *child).await?;
            Ok(bytes)
        });
        let result = tokio::select! {
            result = read => result.unwrap_or_else(|_| Err(
                CliProbeError::VersionTimeout { agent: name.into() }.into()
            )),
            _ = interrupt.cancelled() => Err(Error::Shutdown(ShutdownError::Stopping)),
            _ = crate::operation::cancelled(&mut control.stopping) => Err(Error::Shutdown(ShutdownError::Stopping)),
        };
        // A launcher can exit while a helper still owns the installation or a pipe.
        // Terminate the owned group/job on every outcome and confirm its exit before returning.
        let _ = child.start_kill();
        let status = child.wait().await.map_err(|_| ShutdownError::Unconfirmed)?;
        #[cfg(unix)]
        tokio::time::timeout(
            Duration::from_secs(5),
            crate::process_child::wait_for_group_exit(
                || nix::sys::signal::killpg(group, None),
                |_| {},
            ),
        )
        .await
        .map_err(|_| ShutdownError::Unconfirmed)?
        .map_err(|_| ShutdownError::Unconfirmed)?;
        drop(child);
        work.confirm();
        match result {
            Ok(bytes) if status.success() => Ok(bytes),
            Ok(_) => Err(CliProbeError::VersionExited {
                agent: name.into(),
                status: status.to_string(),
            }
            .into()),
            Err(error) => Err(error),
        }
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn a_successful_version_probe_reaps_a_lingering_helper() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("cli");
        let pid = temp.path().join("helper");
        std::fs::write(&script, "#!/bin/sh\n/bin/sleep 30 </dev/null >/dev/null 2>&1 &\necho $! > \"$HELPER_FILE\"\necho 1.0.0\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            version_output(
                "test",
                &script,
                OsStr::new("/bin"),
                [("HELPER_FILE", pid.to_str().unwrap())]
            )
            .unwrap(),
            b"1.0.0\n"
        );
        let pid = std::fs::read_to_string(pid)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(
            nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
            Err(nix::errno::Errno::ESRCH)
        );
    }
}

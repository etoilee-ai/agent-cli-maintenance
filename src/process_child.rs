//! Keep the OS spawn result separate from async pipe and process-wrapper setup.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::process::{Child, ExitStatus};
use std::time::Duration;

use process_wrap::tokio::{ChildWrapper, CommandWrap};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};

use super::Error;
use crate::shutdown::Work;

pub fn spawn(
    command: &mut CommandWrap,
    work: Work,
) -> Result<(Box<dyn ChildWrapper>, Work), Error> {
    if let Err(error) = crate::interrupt::check() {
        // No OS child was created, so cancellation must not leave admission unconfirmed.
        work.confirm();
        return Err(error);
    }
    let mut created = false;
    let result = command.spawn_with_child(|command| {
        // Tokio's spawn can fail after OS creation while registering pipes or signals. Observe
        // std's result directly, before either async conversion or group/job wrapper setup.
        let child = command.as_std_mut().spawn()?;
        created = true;
        Ok(Box::new(ManagedChild::new(child)?))
    });
    match result {
        Ok(child) => Ok((child, work)),
        Err(error) => {
            if !created {
                work.confirm();
            }
            Err(Error::Message(format!(
                "Could not start the agent: {error}"
            )))
        }
    }
}

#[derive(Debug)]
struct ManagedChild {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
    wait_started: bool,
    reaped: bool,
}

impl ManagedChild {
    fn new(child: Child) -> io::Result<Self> {
        // Own the child before conversion: a pipe registration error still terminates it on drop,
        // but cannot confirm exit to the updater because no wait has completed.
        let mut child = Self {
            child,
            stdin: None,
            stdout: None,
            stderr: None,
            wait_started: false,
            reaped: false,
        };
        child.stdin = child
            .child
            .stdin
            .take()
            .map(ChildStdin::from_std)
            .transpose()?;
        child.stdout = child
            .child
            .stdout
            .take()
            .map(ChildStdout::from_std)
            .transpose()?;
        child.stderr = child
            .child
            .stderr
            .take()
            .map(ChildStderr::from_std)
            .transpose()?;
        Ok(child)
    }
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        // The owner requests termination before waiting. Never signal a potentially reused PID
        // after a wait attempt; a failed wait remains unconfirmed in the shutdown gate.
        if !self.wait_started && !self.reaped {
            let _ = self.child.kill();
        }
    }
}

impl ChildWrapper for ManagedChild {
    fn inner(&self) -> &dyn ChildWrapper {
        self
    }
    fn inner_mut(&mut self) -> &mut dyn ChildWrapper {
        self
    }
    fn into_inner(self: Box<Self>) -> Box<dyn ChildWrapper> {
        self
    }
    fn stdin(&mut self) -> &mut Option<ChildStdin> {
        &mut self.stdin
    }
    fn stdout(&mut self) -> &mut Option<ChildStdout> {
        &mut self.stdout
    }
    fn stderr(&mut self) -> &mut Option<ChildStderr> {
        &mut self.stderr
    }
    fn id(&self) -> Option<u32> {
        Some(self.child.id())
    }
    fn start_kill(&mut self) -> io::Result<()> {
        self.child.kill()
    }
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        self.reaped |= status.is_some();
        Ok(status)
    }
    fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<ExitStatus>> + Send + '_>> {
        self.wait_started = true;
        Box::pin(async {
            loop {
                if let Some(status) = self.try_wait()? {
                    return Ok(status);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
    }
    #[cfg(windows)]
    fn process_handle(&self) -> Option<std::os::windows::io::BorrowedHandle<'_>> {
        use std::os::windows::io::AsHandle;
        Some(self.child.as_handle())
    }
}

#[cfg(unix)]
pub async fn wait_for_group_exit(
    mut probe: impl FnMut() -> Result<(), nix::errno::Errno>,
    mut denied: impl FnMut(nix::errno::Errno),
) -> Result<(), crate::Error> {
    let mut denied_since = None;
    let mut reported = false;
    loop {
        // wait() reaps our direct child; a descendant may still be exiting in its process group.
        // Only an absent group certifies completion. Detached sessions are outside this owned group.
        match probe() {
            Err(nix::errno::Errno::ESRCH) => return Ok(()),
            Err(nix::errno::Errno::EPERM) => {
                // Brief denial can accompany macOS teardown; persistent denial can also mean
                // a privileged descendant. Report it without releasing the exit registration.
                let since = denied_since.get_or_insert_with(tokio::time::Instant::now);
                if !reported && since.elapsed() >= Duration::from_secs(1) {
                    denied(nix::errno::Errno::EPERM);
                    reported = true;
                }
            }
            Ok(()) => denied_since = None,
            Err(error) => {
                return Err(crate::Error::Message(format!(
                    "Could not confirm the agent group stopped: {error}"
                )));
            }
        }
        // A reported denial needs only a slow cleanup watch, not the transient teardown cadence.
        tokio::time::sleep(if reported {
            Duration::from_secs(1)
        } else {
            Duration::from_millis(20)
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shutdown::{Shutdown, ShutdownError};
    use process_wrap::tokio::CommandWrapper;
    use std::sync::Arc;
    use std::time::Instant;

    #[derive(Debug)]
    struct FailingSetup;

    impl CommandWrapper for FailingSetup {
        fn wrap_child(
            &mut self,
            mut child: Box<dyn ChildWrapper>,
            _core: &CommandWrap,
        ) -> io::Result<Box<dyn ChildWrapper>> {
            let _ = child.start_kill();
            let deadline = Instant::now() + Duration::from_secs(5);
            while child.try_wait()?.is_none() {
                assert!(Instant::now() < deadline, "test child exited");
                std::thread::sleep(Duration::from_millis(10));
            }
            // The production caller only receives this error, without the wrapper's exit evidence.
            Err(io::Error::other("process wrapper setup failed"))
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn setup_failure_after_os_creation_still_refuses_installation() {
        #[cfg(unix)]
        let mut command = CommandWrap::with_new("/bin/sh", |command| {
            command.args(["-c", "exit 0"]);
        });
        #[cfg(windows)]
        let mut command = CommandWrap::with_new("cmd.exe", |command| {
            command.args(["/C", "exit", "0"]);
        });
        command.wrap(FailingSetup);
        let shutdown = Arc::new(Shutdown::default());
        let result = spawn(&mut command, shutdown.admit().unwrap());
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("process wrapper setup failed")
        );
        shutdown.close();
        assert_eq!(
            shutdown.wait(Instant::now()),
            Err(ShutdownError::Unconfirmed)
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn native_child_keeps_async_pipes_and_an_observable_exit() {
        use std::process::Stdio;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        #[cfg(unix)]
        let mut command = CommandWrap::with_new("/bin/sh", |command| {
            command.args([
                "-c",
                "read line; printf '%s' \"$line\"; printf diagnostic >&2",
            ]);
        });
        #[cfg(windows)]
        let mut command = CommandWrap::with_new("powershell.exe", |command| {
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::Out.Write([Console]::ReadLine()); [Console]::Error.Write('diagnostic')",
            ]);
        });
        command
            .command_mut()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let shutdown = Arc::new(Shutdown::default());
        let (mut child, work) = spawn(&mut command, shutdown.admit().unwrap()).unwrap();
        let mut input = child.stdin().take().unwrap();
        input.write_all(b"native transport\n").await.unwrap();
        drop(input);
        let mut output = String::new();
        child
            .stdout()
            .take()
            .unwrap()
            .read_to_string(&mut output)
            .await
            .unwrap();
        let mut errors = String::new();
        child
            .stderr()
            .take()
            .unwrap()
            .read_to_string(&mut errors)
            .await
            .unwrap();
        assert!(child.wait().await.unwrap().success());
        assert_eq!(output, "native transport");
        assert_eq!(errors, "diagnostic");
        drop(child);
        work.confirm();
        shutdown.close();
        shutdown.wait(Instant::now()).unwrap();
    }
}

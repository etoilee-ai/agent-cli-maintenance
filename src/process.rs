//! Shared containment, exit observation and confirmed cleanup for every owned command.
use crate::{
    Error,
    shutdown::{ShutdownError, Work},
};
use process_wrap::tokio::{CommandWrap, KillOnDrop};
use std::time::Duration;

pub(crate) async fn finish(
    mut child: Box<dyn process_wrap::tokio::ChildWrapper>,
    work: Work,
) -> Result<std::process::ExitStatus, Error> {
    #[cfg(unix)]
    let group = nix::unistd::Pid::from_raw(
        i32::try_from(child.id().expect("child PID")).expect("PID fits"),
    );
    let _ = child.start_kill();
    let deadline = tokio::time::Instant::now() + crate::options::cleanup();
    let status = tokio::time::timeout_at(deadline, child.wait())
        .await
        .map_err(|_| ShutdownError::Unconfirmed)?
        .map_err(|_| ShutdownError::Unconfirmed)?;
    #[cfg(unix)]
    tokio::time::timeout_at(
        deadline,
        crate::process_child::wait_for_group_exit(|| nix::sys::signal::killpg(group, None), |_| {}),
    )
    .await
    .map_err(|_| ShutdownError::Unconfirmed)?
    .map_err(|_| ShutdownError::Unconfirmed)?;
    drop(child);
    work.confirm();
    Ok(status)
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

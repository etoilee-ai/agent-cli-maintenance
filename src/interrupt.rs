//! Keep an opt-in signal consumer alive across synchronous phases and progress callbacks.
use std::cell::RefCell;
use tokio::sync::watch;

thread_local! {
    static CURRENT: RefCell<Option<watch::Receiver<bool>>> = const { RefCell::new(None) };
}

/// Nested phases share the outer operation's sticky cancellation state. The dedicated runtime
/// keeps consuming signals even while the calling thread runs a synchronous progress callback.
pub(crate) fn scope<T>(
    enabled: bool,
    work: impl FnOnce() -> Result<T, crate::Error>,
) -> Result<T, crate::Error> {
    if !enabled || CURRENT.with(|current| current.borrow().is_some()) {
        return work();
    }
    let _scope = SignalScope::new()?;
    check()?;
    // Admission and in-flight phases honor cancellation. Once work has produced its verified
    // result, a late signal must not erase that result or hide an already completed mutation.
    work()
}

pub(crate) fn check() -> Result<(), crate::Error> {
    if CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .is_some_and(|state| *state.borrow())
    }) {
        return Err(crate::shutdown::ShutdownError::Stopping.into());
    }
    Ok(())
}

struct SignalScope {
    // Dropping the runtime stops the watcher after all owned work and callbacks have returned.
    _runtime: tokio::runtime::Runtime,
}

impl SignalScope {
    fn new() -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("maintenance-signals")
            .enable_all()
            .build()?;
        let mut signals = {
            let _entered = runtime.enter();
            Signals::new()?
        };
        let (cancel, state) = watch::channel(false);
        runtime.spawn(async move {
            loop {
                signals.cancelled().await;
                cancel.send_replace(true);
            }
        });
        CURRENT.with(|current| *current.borrow_mut() = Some(state));
        Ok(Self { _runtime: runtime })
    }
}

impl Drop for SignalScope {
    fn drop(&mut self) {
        CURRENT.with(|current| *current.borrow_mut() = None);
        // Tokio's process-wide signal disposition remains installed after the watcher ends.
        // Public interruptible entry points document this; embedded hosts use explicit shutdown.
    }
}

struct Signals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(windows)]
    interrupt: tokio::signal::windows::CtrlC,
}

impl Signals {
    fn new() -> std::io::Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            interrupt: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?,
            #[cfg(unix)]
            terminate: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?,
            #[cfg(windows)]
            interrupt: tokio::signal::windows::ctrl_c()?,
        })
    }

    async fn cancelled(&mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = self.interrupt.recv() => {},
            _ = self.terminate.recv() => {},
        }
        #[cfg(windows)]
        self.interrupt.recv().await;
    }
}

pub(crate) struct Interrupt {
    state: Option<watch::Receiver<bool>>,
}
impl Interrupt {
    pub(crate) fn new(enabled: bool) -> std::io::Result<Self> {
        let state = if enabled {
            Some(
                CURRENT
                    .with(|current| current.borrow().clone())
                    .ok_or_else(|| {
                        std::io::Error::other("interruptible phase needs an operation signal scope")
                    })?,
            )
        } else {
            None
        };
        Ok(Self { state })
    }
    pub(crate) async fn cancelled(&mut self) -> std::io::Result<()> {
        let Some(state) = &mut self.state else {
            return std::future::pending().await;
        };
        while !*state.borrow_and_update() {
            state.changed().await.map_err(std::io::Error::other)?;
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn completed_result_survives_a_late_signal() {
        // Isolate process-wide signal disposition from every other test in this executable.
        const CHILD: &str = "MAINTENANCE_COMPLETED_SIGNAL_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let result = scope(true, || {
                let completed = Ok("verified installation result");
                nix::sys::signal::kill(nix::unistd::Pid::this(), nix::sys::signal::Signal::SIGTERM)
                    .unwrap();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while check().is_ok() {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "signal was not consumed"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                // The operation finished before cancellation was consumed; retain its result.
                completed
            });
            assert_eq!(result.unwrap(), "verified installation result");
            return;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "interrupt::tests::completed_result_survives_a_late_signal",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

//! Local CLI maintenance using the host application's adapter metadata and executable search.
//!
//! Process-running APIs are blocking. Async hosts must call them through `spawn_blocking`;
//! calling them directly from an async task can panic when entering a nested Tokio runtime.
//! Embedded operations should not opt into process-wide signal handlers.
#![doc = include_str!("../docs/rust.md")]

// Compile the shared quick start without adding a second introduction to the API docs.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
mod readme {}

mod app_bundle;
mod authentication;
pub use authentication::{
    auth_status, auth_status_interruptible, auth_status_with_shutdown, login, login_interruptible,
    login_interruptible_for,
};
mod check;
mod discovery;
mod doctor;
pub use check::{capabilities, check_interruptible};
pub use discovery::discover_interruptible;
pub use doctor::doctor_interruptible;
mod client;
mod error_response;
mod host;
mod identity;
mod interrupt;
mod launch;
mod login_plan;
pub use login_plan::{auth_status_interruptible_for, login_plan_interruptible};
mod operation;
mod options;
mod process;
pub use client::{
    Cancellation, ExecutionOptions, MaintenanceClient, OperationHandle, OperationOptions,
    PlannedUpdate,
};
pub use options::{Timeouts, with_timeouts};
mod runtime;
mod selection;
pub use agent_cli_contract::*;
pub use host::{config_path, host_env_from_process};
pub mod cli;
mod cli_update_plan;
mod cli_update_process;
mod first_install;
mod install_plan;
mod planned_update;
mod probe;
pub mod process_child;
pub mod providers;
pub mod recipe;
mod target;
mod verification;
#[cfg(windows)]
mod windows_job;
pub use target::Target;

use std::{fs::File, path::PathBuf, sync::Arc};

use crate::shutdown::{Shutdown, ShutdownError};
use tokio::sync::watch;

pub use cli_update_plan::plan;
pub use cli_update_process::Outcome;
pub use first_install::{install, install_with_progress};
pub use install_plan::{install_plan, install_plan_interruptible};
pub use planned_update::plan_update;
pub use probe::version_output;
pub use semver::Version;
pub use verification::{
    inspect, inspect_bound_interruptible, inspect_interruptible, parse_version, verify,
    verify_interruptible,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{source}")]
    InstallContext {
        diagnostic: InstallDiagnostic,
        #[source]
        source: Box<Error>,
    },
    #[error("{source}")]
    Context {
        stage: Stage,
        #[source]
        source: Box<Error>,
    },
    #[error(transparent)]
    Shutdown(#[from] ShutdownError),
    #[error(transparent)]
    Probe(#[from] crate::CliProbeError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    JoinPaths(#[from] std::env::JoinPathsError),
    #[error("{0}")]
    Message(String),
    #[error("desktop CLI signature or location could not be verified")]
    DesktopVerification(DesktopDiagnostic),
    #[error("CLI selection changed; request a new plan or verification")]
    TargetChanged,
    #[error("normal discovery no longer selects the remembered launcher")]
    LauncherChanged(LauncherChange),
    #[error("launcher {launcher} refers to an inaccessible package entry {entry} ({source})")]
    BrokenLauncher {
        launcher: PathBuf,
        entry: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("another CLI update is in progress")]
    Busy,
    #[error("this installation requires a manual update")]
    Manual(Box<CliUpdatePlan>),
    #[error("{0}")]
    ManualLogin(&'static str),
    #[error("installer timed out")]
    TimedOut,
    #[error("{0}")]
    HomebrewConfirmationTimedOut(String),
    #[error("installer failed: {0}")]
    Installer(String),
    #[error("the first-install plan changed")]
    InstallPlan(Box<crate::CliInstallPlan>),
    #[error("the installer failed its SHA-256 integrity check")]
    Integrity,
    #[error("the installed CLI could not pass host verification: {0}")]
    Verification(String),
}

/// Held from rediscovery through verification. OS locks are released on process exit.
/// Keep the file in place so another caller cannot lock a different inode during handoff.
pub struct Maintenance<'a> {
    _lock: File,
    host: &'a HostEnv,
}

fn state_directory(host: &HostEnv) -> PathBuf {
    #[cfg(windows)]
    let state = host
        .var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| host.home.join("AppData/Local"));
    #[cfg(target_os = "macos")]
    let state = host.home.join("Library/Application Support");
    #[cfg(not(any(windows, target_os = "macos")))]
    let state = host
        .var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| host.home.join(".local/state"));
    state.join("agent-cli-maintenance")
}

// Explicit unlock also releases a lock if a concurrently forked child briefly inherited the
// descriptor before exec closes it. All owned maintenance work is already finished at this point.
impl Drop for Maintenance<'_> {
    fn drop(&mut self) {
        let _ = self._lock.unlock();
    }
}

const LOCK_FILE: &str = "update.lock";

fn open_lock(path: &std::path::Path, create: bool) -> std::io::Result<File> {
    let mut options = File::options();
    options
        .read(true)
        .write(create)
        .create(create)
        .truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NONBLOCK.bits());
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "maintenance lock is not a regular file",
        ));
    }
    Ok(file)
}

impl<'a> Maintenance<'a> {
    /// Advisory only: inspect an existing lock without creating state. Execution still takes
    /// the exclusive lock and rediscovers the installation.
    pub fn is_busy(host: &HostEnv) -> Result<bool, Error> {
        let directory = state_directory(host);
        let file = match open_lock(&directory.join(LOCK_FILE), false) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // Windows also reports a missing path when an ancestor is a regular file.
                // Only an absent lock in a usable directory tree means "not busy".
                for parent in directory.ancestors() {
                    match parent.metadata() {
                        Ok(metadata) if metadata.is_dir() => break,
                        Ok(_) => {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::NotADirectory,
                                format!(
                                    "maintenance state parent is not a directory: {}",
                                    parent.display()
                                ),
                            )
                            .into());
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                        Err(error) => return Err(error.into()),
                    }
                }
                return Ok(false);
            }
            Err(error) => return Err(error.into()),
        };
        match file.try_lock_shared() {
            Ok(()) => {
                file.unlock()?;
                Ok(false)
            }
            Err(std::fs::TryLockError::WouldBlock) => Ok(true),
            Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub fn acquire(host: &'a HostEnv) -> Result<Self, Error> {
        let directory = state_directory(host);
        std::fs::create_dir_all(&directory)?;
        let lock = open_lock(&directory.join(LOCK_FILE), true)?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { _lock: lock, host }),
            Err(std::fs::TryLockError::WouldBlock) => Err(Error::Busy),
            Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
        }
    }

    /// Callers coordinate conflicting CLI work, shutdown and their own capability recheck.
    pub fn run(
        &mut self,
        target: Target<'_>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
    ) -> Result<Outcome, Error> {
        let installation = plan(self.host, target);
        if !installation.plan.automatic {
            return Err(Error::Manual(Box::new(installation.plan)));
        }
        match cli_update_process::run(
            &installation,
            target,
            self.host,
            shutdown,
            stopping,
            false,
            None,
        ) {
            Err(Error::HomebrewConfirmationTimedOut(detail)) => Ok(Outcome {
                exit_code: None,
                success: false,
                timed_out: true,
                detail,
            }),
            result => result,
        }
    }
}

/// Update on explicit request, then probe through the host's normal resolver.
/// Terminal callers can opt into Ctrl-C and Unix SIGTERM cancellation of the owned tree.
/// With `interruptible: true`, Tokio changes signal dispositions permanently, even on error;
/// see the crate-level Signal ownership documentation.
pub fn update(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    interruptible: bool,
    progress: impl FnMut(Phase),
) -> Result<Update, Error> {
    update_with_expected_target(host, target, requirements, None, interruptible, progress)
}

/// An expected key from `plan_update` must still match under the per-user maintenance lock.
/// With `interruptible: true`, Tokio signal dispositions are not restored on return;
/// see the crate-level Signal ownership documentation.
pub fn update_with_expected_target(
    host: &HostEnv,
    target: Target<'_>,
    requirements: &Requirements,
    expected: Option<&str>,
    interruptible: bool,
    progress: impl FnMut(Phase),
) -> Result<Update, Error> {
    crate::interrupt::scope(interruptible, || {
        Maintenance::acquire(host)?.update_inner(
            target,
            requirements,
            expected,
            interruptible,
            &operation::Control::detached(),
            progress,
        )
    })
}

impl Maintenance<'_> {
    /// Update and verify under this guard, with optional target binding and caller-owned
    /// cancellation. No signal handlers are installed. Keep the guard until this returns.
    /// Send `true` to cancel; close the shutdown gate to refuse further work.
    pub fn update(
        &mut self,
        target: Target<'_>,
        requirements: &Requirements,
        expected: Option<&str>,
        shutdown: &Arc<Shutdown>,
        stopping: watch::Receiver<bool>,
        progress: impl FnMut(Phase),
    ) -> Result<Update, Error> {
        self.update_inner(
            target,
            requirements,
            expected,
            false,
            &operation::Control {
                shutdown: shutdown.clone(),
                stopping,
            },
            progress,
        )
    }

    fn update_inner(
        &mut self,
        target: Target<'_>,
        requirements: &Requirements,
        expected: Option<&str>,
        interruptible: bool,
        control: &operation::Control,
        mut progress: impl FnMut(Phase),
    ) -> Result<Update, Error> {
        control.check()?;
        // Track the entire operation, including callbacks and the intervals between children.
        let work = control.shutdown.admit()?;
        let result = (|| {
            let host = self.host;
            progress(Phase::Inspect);
            control.check()?;
            let installation = match expected {
                Some(key) => planned_update::matching(host, target, key)?,
                None => plan(host, target),
            };
            if !installation.plan.automatic {
                return Err(Error::Manual(Box::new(installation.plan)));
            }
            let (before, before_error) = match verification::inspect_selected_controlled(
                host,
                target,
                &installation,
                interruptible,
                Some(control),
            ) {
                Ok(snapshot) => (Some(snapshot), None),
                Err(error @ (Error::Shutdown(_) | Error::TargetChanged)) => return Err(error),
                Err(error) => (None, Some(error.to_string())),
            };
            progress(Phase::Update);
            control.check()?;
            let outcome = cli_update_process::run(
                &installation,
                target,
                host,
                &control.shutdown,
                control.stopping.clone(),
                interruptible,
                expected,
            )?;
            if outcome.timed_out {
                return Err(Error::TimedOut);
            }
            if !outcome.success {
                return Err(Error::Installer(outcome.detail));
            }
            progress(Phase::Verify);
            control
                .check()
                .map_err(|error| error.at_stage(Stage::Verify))?;
            // A bound updater may replace the release, but losing the launcher must
            // never cause verification to execute the next copy on PATH.
            let after = (|| {
                let current = plan(host, target);
                if expected.is_some() && current.executable != installation.executable {
                    return Err(Error::TargetChanged);
                }
                let observed = verification::inspect_selected_controlled(
                    host,
                    target,
                    &current,
                    interruptible,
                    Some(control),
                )?;
                Ok(verification::assess(observed, requirements))
            })()
            .map_err(|e: Error| e.at_stage(Stage::Verify))?;
            Ok(Update {
                before,
                before_error,
                after,
            })
        })();
        if !matches!(&result, Err(error) if matches!(error.root(), Error::Shutdown(ShutdownError::Unconfirmed)))
        {
            work.confirm();
        }
        result
    }
}

#[cfg(all(test, unix))]
mod lock_tests {
    use super::*;
    #[test]
    fn guard_drop_unlocks_even_with_an_inherited_file_description() {
        let temp = tempfile::tempdir().unwrap();
        let host = HostEnv {
            home: temp.path().into(),
            vars: Default::default(),
        };
        let guard = Maintenance::acquire(&host).unwrap();
        // A concurrent fork has this same open-file-description relationship until exec.
        let inherited = guard._lock.try_clone().unwrap();
        drop(guard);
        assert!(!Maintenance::is_busy(&host).unwrap());
        let next = Maintenance::acquire(&host).unwrap();
        drop(inherited);
        assert!(Maintenance::is_busy(&host).unwrap());
        drop(next);
    }
}

//! Recommended embedding facade. Business policy stays in caller-supplied options.
use crate::{
    operation::Control,
    shutdown::{Shutdown, ShutdownError},
    *,
};
use std::sync::Arc;
use tokio::sync::watch;

mod lifecycle;
mod planned;
use crate::shutdown::CloseRegistration;
use lifecycle::Lifecycle;
pub use planned::{ExecutionOptions, PlannedUpdate};

/// A one-way cancellation request. Dropping a handle does not request cancellation.
#[derive(Clone)]
pub struct Cancellation {
    gate: Arc<Shutdown>,
    signal: watch::Sender<bool>,
}
impl std::fmt::Debug for Cancellation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancellation")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}
impl Default for Cancellation {
    fn default() -> Self {
        Self {
            gate: Arc::default(),
            signal: watch::channel(false).0,
        }
    }
}
impl Cancellation {
    pub fn cancel(&self) {
        self.signal.send_replace(true);
        self.gate.close();
    }
    pub fn is_cancelled(&self) -> bool {
        *self.signal.borrow()
    }
    fn link(&self, child: Cancellation) -> CloseRegistration {
        self.gate.on_close(move || child.cancel())
    }
}
#[derive(Clone, Default)]
pub struct OperationOptions {
    pub requirements: Requirements,
    pub expected_target: Option<String>,
    pub cancellation: Cancellation,
    pub timeouts: Timeouts,
}

/// Reusable host snapshot and admission gate. Operations are blocking; use `spawn` in Tokio.
#[derive(Clone)]
pub struct MaintenanceClient {
    host: HostEnv,
    lifecycle: Arc<Lifecycle>,
}
impl MaintenanceClient {
    /// Derive an immutable environment snapshot while sharing admission, cancellation
    /// and cleanup evidence. Closing either client closes this shared scope.
    pub fn with_environment(&self, host: HostEnv) -> Self {
        Self {
            host,
            lifecycle: self.lifecycle.clone(),
        }
    }

    /// Local pending work and combined local/parent closure and cleanup evidence.
    /// Other work admitted directly by the parent is not included in `pending`.
    pub fn status(&self) -> crate::shutdown::ShutdownStatus {
        self.lifecycle.status()
    }

    pub fn check_admission(&self) -> Result<(), ShutdownError> {
        self.status().check_admission()
    }
    pub fn new(host: HostEnv) -> Self {
        Self {
            host,
            lifecycle: Lifecycle::new(None),
        }
    }
    /// Register work with the host gate. Host closure also cancels this client's
    /// operations; closing this client never closes the host gate.
    pub fn with_shutdown(host: HostEnv, shutdown: Arc<Shutdown>) -> Self {
        Self {
            host,
            lifecycle: Lifecycle::new(Some(shutdown)),
        }
    }
    pub fn from_process() -> Result<Self, Error> {
        Ok(Self::new(host_env_from_process()?))
    }
    /// Refuse new operations without cancelling work already in flight.
    pub fn close(&self) {
        self.lifecycle.gate.close();
    }
    /// Refuse new operations and request cancellation, including queued workers.
    pub fn request_shutdown(&self) {
        self.lifecycle.close_and_cancel();
    }
    pub fn wait_closed(&self, deadline: std::time::Instant) -> Result<(), ShutdownError> {
        self.lifecycle.wait(deadline)
    }
    /// Close and cancel immediately, then asynchronously wait for confirmed cleanup.
    /// Requires Tokio when polled. Dropping the future does not undo cancellation.
    pub fn shutdown(
        &self,
        deadline: std::time::Instant,
    ) -> impl std::future::Future<Output = Result<(), ShutdownError>> + Send + 'static {
        self.request_shutdown();
        let lifecycle = self.lifecycle.clone();
        async move {
            if lifecycle.wait(std::time::Instant::now()).is_ok() {
                return Ok(());
            }
            let task = tokio::task::spawn_blocking(move || lifecycle.wait(deadline));
            tokio::time::timeout_at(deadline.into(), task)
                .await
                .map_err(|_| ShutdownError::Unconfirmed)?
                .map_err(|_| ShutdownError::Unconfirmed)?
        }
    }
    fn run<T>(
        &self,
        options: &OperationOptions,
        stage: Stage,
        action: impl FnOnce(&Control) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let result = (|| {
            let admission = self.lifecycle.admit(&options.cancellation)?;
            let control = Control {
                shutdown: self.lifecycle.gate.clone(),
                stopping: admission.cancellation.signal.subscribe(),
            };
            let result = options::scope(&options.timeouts, || {
                control.check()?;
                action(&control)
            });
            admission.finish(&result);
            result
        })();
        result.map_err(|error: Error| error.at_stage(stage))
    }
    /// Enumerate alternatives without changing selection. Only `probe` executes version commands.
    pub fn discover(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        probe: bool,
    ) -> Result<Discovery, Error> {
        self.run(options, Stage::Discovery, |control| {
            discovery::collect(&self.host, target, probe, false, control)
        })
    }

    /// Diagnose the selected launcher and alternatives. Only probe trusted executables.
    pub fn doctor(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        probe: bool,
    ) -> Result<DoctorReport, Error> {
        self.run(options, Stage::Discovery, |control| {
            doctor::collect(&self.host, target, probe, false, control)
        })
    }

    /// Collect version, authentication and available actions against one selection.
    pub fn check(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<Check, Error> {
        self.run(options, Stage::Discovery, |control| {
            check::collect(
                &self.host,
                target,
                &options.requirements,
                remembered,
                false,
                control,
            )
        })
    }

    /// Resolve launch facts without executing a provider or reading a shell profile.
    pub fn resolve(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<LaunchInfo, Error> {
        self.run(options, Stage::Discovery, |_| {
            launch::resolve(&self.host, target, remembered)
        })
    }

    /// Prepare a version check without running the launcher. Review the returned
    /// path before passing the key to inspect_bound in the same environment.
    pub fn prepare_probe(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<(LaunchInfo, String), Error> {
        self.run(options, Stage::Discovery, |control| {
            let launch = launch::resolve(&self.host, target, remembered)?;
            if launch.problem.is_some() {
                return Err(Error::TargetChanged);
            }
            let selection = selection::Selection::discover_for(
                &self.host,
                target,
                launch.executable.as_deref(),
            )?;
            let key = selection.probe_binding(&self.host, target)?;
            selection.recheck(&self.host, target)?;
            control.check()?;
            if launch::resolve(&self.host, target, remembered)? != launch
                || launch.resolved.as_deref() != Some(selection.resolved())
            {
                return Err(Error::TargetChanged);
            }
            Ok((launch, key))
        })
    }

    /// Probe only the reviewed execution identity. Never fall back to an unbound probe.
    pub fn inspect_bound(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        key: &str,
    ) -> Result<Inspection, Error> {
        self.run(options, Stage::Inspect, |control| {
            verification::inspect_bound_controlled(&self.host, target, key, false, Some(control))
        })
    }

    pub fn inspect(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<Inspection, Error> {
        self.run(options, Stage::Inspect, |c| {
            verification::inspect_selected_controlled(
                &self.host,
                target,
                &plan(&self.host, target),
                false,
                Some(c),
            )
        })
    }
    pub fn verify(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<Verification, Error> {
        self.run(options, Stage::Verify, |c| {
            verification::verify_controlled(
                &self.host,
                target,
                &options.requirements,
                false,
                Some(c),
            )
        })
    }
    pub fn plan_update(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<UpdatePlan, Error> {
        self.run(options, Stage::Discovery, |_| {
            Ok(plan_update(&self.host, target))
        })
    }
    pub fn plan_install(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<CliInstallPlan, Error> {
        self.run(options, Stage::Discovery, |c| {
            install_plan::plan_with_probe(&self.host, target, || {
                verification::verify_controlled(
                    &self.host,
                    target,
                    &options.requirements,
                    false,
                    Some(c),
                )
            })
        })
    }
    pub fn update(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        progress: impl FnMut(Phase),
    ) -> Result<Update, Error> {
        self.run(options, Stage::Update, |c| {
            Maintenance::acquire(&self.host)?.update(
                target,
                &options.requirements,
                options.expected_target.as_deref(),
                &c.shutdown,
                c.stopping.clone(),
                progress,
            )
        })
    }
    pub fn install(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        progress: impl FnMut(CliInstallPhase),
    ) -> Result<Install, Error> {
        self.install_with_progress(target, options, crate::first_install::phases(progress))
    }
    /// Install with phase and step events, verified bootstrap length and optional payload observations.
    pub fn install_with_progress(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        progress: impl FnMut(ProgressEvent<CliInstallPhase>),
    ) -> Result<Install, Error> {
        self.run(options, Stage::Install, |c| {
            Maintenance::acquire(&self.host)?.install_inner(
                target,
                &options.requirements,
                &c.shutdown,
                c.stopping.clone(),
                false,
                progress,
            )
        })
    }
    pub fn auth_status(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<CliAuthentication, Error> {
        self.auth_status_for(target, options, None)
    }
    /// Check the saved launcher and optional login target key before probing authentication.
    pub fn auth_status_for(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<CliAuthentication, Error> {
        self.run(options, Stage::Authentication, |c| {
            login_plan::status(
                &self.host,
                target,
                remembered,
                options.expected_target.as_deref(),
                false,
                c,
            )
        })
    }

    /// Read current status and prepare an optional command for a host-owned login.
    pub fn login_plan(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<LoginPlan, Error> {
        self.run(options, Stage::Authentication, |c| {
            login_plan::prepare(&self.host, target, remembered, false, c)
        })
    }
    pub fn login(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<CliAuthentication, Error> {
        self.login_for(target, options, None)
    }
    /// Sign in only if discovery still selects the remembered launcher.
    pub fn login_for(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<CliAuthentication, Error> {
        self.run(options, Stage::Login, |c| {
            Maintenance::acquire(&self.host)?.sign_in_for(
                target,
                &c.shutdown,
                c.stopping.clone(),
                remembered,
            )
        })
    }
    /// Start on Tokio's blocking pool. Keep and await the handle through cancellation and cleanup.
    pub fn spawn<T: Send + 'static>(
        &self,
        options: OperationOptions,
        action: impl FnOnce(&Self, &OperationOptions) -> Result<T, Error> + Send + 'static,
    ) -> Result<OperationHandle<T>, Error> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            Error::Message("MaintenanceClient::spawn requires a Tokio runtime".into())
        })?;
        // Admission precedes scheduling, so shutdown accounts for queued workers too.
        let admission = self.lifecycle.admit(&options.cancellation)?;
        let client = self.clone();
        let cancellation = admission.cancellation.clone();
        let options = OperationOptions {
            cancellation: cancellation.clone(),
            ..options
        };
        let task = runtime.spawn_blocking(move || {
            let result = client
                .check_admission()
                .map_err(Error::from)
                .and_then(|()| {
                    if options.cancellation.is_cancelled() {
                        Err(ShutdownError::Stopping.into())
                    } else {
                        action(&client, &options)
                    }
                });
            admission.finish(&result);
            result
        });
        Ok(OperationHandle { task, cancellation })
    }
}
/// Cancellation does not report completion until the blocking worker has cleaned up.
#[must_use = "await wait() to observe completion and confirmed cleanup"]
pub struct OperationHandle<T> {
    task: tokio::task::JoinHandle<Result<T, Error>>,
    cancellation: Cancellation,
}
impl<T> OperationHandle<T> {
    pub fn cancel(&self) {
        self.cancellation.cancel();
    }
    pub fn cancellation(&self) -> Cancellation {
        self.cancellation.clone()
    }
    pub async fn wait(self) -> Result<T, Error> {
        self.task
            .await
            .map_err(|_| Error::Shutdown(ShutdownError::Unconfirmed).at_stage(Stage::Cleanup))?
    }
}

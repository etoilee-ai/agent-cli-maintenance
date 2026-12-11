//! Recommended embedding facade. Business policy stays in caller-supplied options.
use crate::{
    operation::Control,
    shutdown::{Shutdown, ShutdownError},
    *,
};
use std::sync::Arc;
use tokio::sync::watch;

/// A one-way cancellation request. Dropping a handle does not request cancellation.
#[derive(Clone, Debug)]
pub struct Cancellation(watch::Sender<bool>);
impl Default for Cancellation {
    fn default() -> Self {
        Self(watch::channel(false).0)
    }
}
impl Cancellation {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }
    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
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
    shutdown: Arc<Shutdown>,
}
impl MaintenanceClient {
    pub fn new(host: HostEnv) -> Self {
        Self {
            host,
            shutdown: Arc::default(),
        }
    }
    pub fn from_process() -> Result<Self, Error> {
        Ok(Self::new(host_env_from_process()?))
    }
    /// Refuse new operations. Existing operations retain their own cancellation handles.
    pub fn close(&self) {
        self.shutdown.close();
    }
    pub fn wait_closed(&self, deadline: std::time::Instant) -> Result<(), ShutdownError> {
        self.shutdown.wait(deadline)
    }
    fn run<T>(
        &self,
        options: &OperationOptions,
        stage: Stage,
        action: impl FnOnce(&Control) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let control = Control {
            shutdown: self.shutdown.clone(),
            stopping: options.cancellation.0.subscribe(),
        };
        options::scope(&options.timeouts, || {
            control.check()?;
            let work = self.shutdown.admit()?;
            let result = action(&control);
            if !matches!(&result, Err(Error::Shutdown(ShutdownError::Unconfirmed))) {
                work.confirm();
            }
            result
        })
        .map_err(|error| error.at_stage(stage))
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
        self.run(options, Stage::Install, |c| {
            Maintenance::acquire(&self.host)?.install(
                target,
                &options.requirements,
                &c.shutdown,
                c.stopping.clone(),
                progress,
            )
        })
    }
    pub fn auth_status(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<CliAuthentication, Error> {
        self.run(options, Stage::Authentication, |c| {
            selection::Selection::discover(&self.host, target)?.status_blocking(
                &self.host,
                target,
                &c.shutdown,
                c.stopping.clone(),
                false,
            )
        })
    }
    pub fn login(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<CliAuthentication, Error> {
        self.run(options, Stage::Login, |c| {
            Maintenance::acquire(&self.host)?.sign_in(target, &c.shutdown, c.stopping.clone())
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
        let client = self.clone();
        let cancellation = options.cancellation.clone();
        let task = runtime.spawn_blocking(move || action(&client, &options));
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
            .map_err(|error| Error::Message(format!("maintenance worker failed: {error}")))?
    }
}

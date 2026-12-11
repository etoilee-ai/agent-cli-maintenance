//! An owned plan fixes selection and caller policy without holding a maintenance lock.
use super::{Cancellation, MaintenanceClient, OperationHandle, OperationOptions};
use crate::{Error, Phase, Requirements, Target, Timeouts, Update, UpdatePlan};

/// Execution controls cannot replace the environment, requirements or target of a plan.
#[derive(Clone, Default)]
pub struct ExecutionOptions {
    pub cancellation: Cancellation,
    pub timeouts: Timeouts,
}

/// A single-use update prepared by one client. Review `plan()` before authorizing execution.
/// No lock is held while the host displays or stores this object. Execution rechecks identity.
#[must_use = "review the plan, then explicitly execute it or discard it"]
pub struct PlannedUpdate<'a> {
    client: MaintenanceClient,
    target: Target<'a>,
    requirements: Requirements,
    plan: UpdatePlan,
}
impl MaintenanceClient {
    pub fn prepare_update<'a>(
        &self,
        target: Target<'a>,
        options: &OperationOptions,
    ) -> Result<PlannedUpdate<'a>, Error> {
        Ok(PlannedUpdate {
            client: self.clone(),
            target,
            requirements: options.requirements.clone(),
            plan: self.plan_update(target, options)?,
        })
    }
}
impl PlannedUpdate<'_> {
    pub fn plan(&self) -> &UpdatePlan {
        &self.plan
    }
    pub fn requirements(&self) -> &Requirements {
        &self.requirements
    }
    fn options(&self, execution: ExecutionOptions) -> Result<OperationOptions, Error> {
        if !self.plan.installation.plan.automatic {
            return Err(Error::Manual(Box::new(self.plan.installation.plan.clone())));
        }
        Ok(OperationOptions {
            requirements: self.requirements.clone(),
            expected_target: Some(self.plan.target_key.clone().ok_or(Error::TargetChanged)?),
            cancellation: execution.cancellation,
            timeouts: execution.timeouts,
        })
    }
    /// Blocking execution. The plan is consumed even if execution fails; replan before retrying.
    pub fn execute(
        self,
        execution: ExecutionOptions,
        progress: impl FnMut(Phase),
    ) -> Result<Update, Error> {
        let options = self.options(execution)?;
        self.client.update(self.target, &options, progress)
    }
}
impl PlannedUpdate<'static> {
    /// Execute on Tokio's blocking pool, with the same submission/cleanup lifecycle as `client.spawn`.
    pub fn spawn(
        self,
        execution: ExecutionOptions,
        progress: impl FnMut(Phase) + Send + 'static,
    ) -> Result<OperationHandle<Update>, Error> {
        let options = self.options(execution)?;
        let target = self.target;
        self.client.spawn(options, move |client, options| {
            client.update(target, options, progress)
        })
    }
}

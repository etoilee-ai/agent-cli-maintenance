//! An owned plan fixes selection and caller policy without holding a maintenance lock.
use super::{Cancellation, MaintenanceClient, OperationHandle, OperationOptions};
use crate::{Error, Phase, Requirements, Target, Timeouts, Update, UpdatePlan};

/// Only the display name can borrow caller data; the remaining metadata is static or Copy.
struct OwnedTarget {
    name: String,
    cli: crate::cli::AgentCli,
    config_variable: &'static str,
    default_config_directory: &'static str,
    recipe: Option<crate::recipe::CliUpdate>,
}
impl From<Target<'_>> for OwnedTarget {
    fn from(target: Target<'_>) -> Self {
        Self {
            name: target.name.to_owned(),
            cli: target.cli,
            config_variable: target.config_variable,
            default_config_directory: target.default_config_directory,
            recipe: target.recipe,
        }
    }
}
impl OwnedTarget {
    fn as_target(&self) -> Target<'_> {
        Target {
            name: &self.name,
            cli: self.cli,
            config_variable: self.config_variable,
            default_config_directory: self.default_config_directory,
            recipe: self.recipe,
        }
    }
}

/// Execution controls cannot replace the environment, requirements or target of a plan.
#[derive(Clone, Default)]
pub struct ExecutionOptions {
    pub cancellation: Cancellation,
    pub timeouts: Timeouts,
}

/// A single-use update prepared by one client. Review `plan()` before authorizing execution.
/// No lock is held while the host displays or stores this object. Execution rechecks identity.
/// Owns the target name and metadata, so it can outlive the input and move between tasks.
#[must_use = "review the plan, then explicitly execute it or discard it"]
pub struct PlannedUpdate {
    client: MaintenanceClient,
    target: OwnedTarget,
    requirements: Requirements,
    plan: UpdatePlan,
}
impl MaintenanceClient {
    pub fn prepare_update(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
    ) -> Result<PlannedUpdate, Error> {
        self.prepare_update_for(target, options, None)
    }

    /// The remembered launcher only constrains discovery. Always review the new plan.
    pub fn prepare_update_for(
        &self,
        target: Target<'_>,
        options: &OperationOptions,
        remembered: Option<&std::path::Path>,
    ) -> Result<PlannedUpdate, Error> {
        let plan = self.plan_update(target, options)?;
        crate::selection::require_launcher(remembered, plan.installation.executable.as_deref())
            .map_err(|e| e.at_stage(crate::Stage::Discovery))?;
        Ok(PlannedUpdate {
            client: self.clone(),
            target: target.into(),
            requirements: options.requirements.clone(),
            plan,
        })
    }
}
impl PlannedUpdate {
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
        self.client
            .update(self.target.as_target(), &options, progress)
    }
    /// Execute on Tokio's blocking pool, with the same submission/cleanup lifecycle as `client.spawn`.
    pub fn spawn(
        self,
        execution: ExecutionOptions,
        progress: impl FnMut(Phase) + Send + 'static,
    ) -> Result<OperationHandle<Update>, Error> {
        let options = self.options(execution)?;
        let target = self.target;
        self.client.spawn(options, move |client, options| {
            client.update(target.as_target(), options, progress)
        })
    }
}

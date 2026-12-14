//! Stable transport diagnostics without parsing human-readable messages.
use crate::*;
impl Error {
    /// The innermost operation stage. Unconfirmed cleanup always takes precedence.
    pub fn stage(&self) -> Option<Stage> {
        if matches!(
            self.root(),
            Self::Shutdown(shutdown::ShutdownError::Unconfirmed)
        ) {
            return Some(Stage::Cleanup);
        }
        match self {
            Self::InstallContext { source, .. } => source.stage().or(Some(Stage::Install)),
            Self::Context { stage, source } => source.stage().or(Some(*stage)),
            _ => None,
        }
    }
    pub fn at_stage(self, stage: Stage) -> Self {
        if matches!(self, Self::Context { .. }) {
            self
        } else {
            Self::Context {
                stage,
                source: Box::new(self),
            }
        }
    }
    pub fn root(&self) -> &Self {
        match self {
            Self::Context { source, .. } | Self::InstallContext { source, .. } => source.root(),
            other => other,
        }
    }
    pub fn install_diagnostic(&self) -> Option<InstallDiagnostic> {
        match self {
            Self::Context { source, .. } => source.install_diagnostic(),
            Self::InstallContext { diagnostic, .. } => Some(*diagnostic),
            _ => None,
        }
    }

    pub fn response(&self) -> ErrorResponse {
        let stage = self.stage();
        let error = self.root();
        let code = match error {
            Self::Manual(_) => ErrorCode::ManualRequired,
            Self::TargetChanged | Self::LauncherChanged(_) => ErrorCode::TargetChanged,
            Self::ManualLogin(_) => ErrorCode::ManualLogin,
            Self::Busy => ErrorCode::Busy,
            Self::Shutdown(_) => ErrorCode::Shutdown,
            Self::TimedOut | Self::HomebrewConfirmationTimedOut(_) => ErrorCode::TimedOut,
            Self::Installer(_) => ErrorCode::InstallerFailed,
            Self::InstallPlan(_) => ErrorCode::PlanChanged,
            Self::Integrity => ErrorCode::IntegrityFailed,
            Self::Verification(_) => ErrorCode::VerificationFailed,
            _ => ErrorCode::Failed,
        };
        let category = match error {
            Self::Shutdown(_) => ErrorCategory::Cancellation,
            Self::TimedOut
            | Self::HomebrewConfirmationTimedOut(_)
            | Self::Probe(CliProbeError::VersionTimeout { .. }) => ErrorCategory::Timeout,
            Self::Probe(_) | Self::BrokenLauncher { .. } => ErrorCategory::Probe,
            Self::Io(_) => ErrorCategory::Io,
            Self::JoinPaths(_) => ErrorCategory::Environment,
            Self::Verification(_) => ErrorCategory::Verification,
            Self::Busy | Self::TargetChanged | Self::LauncherChanged(_) | Self::InstallPlan(_) => {
                ErrorCategory::State
            }
            _ => match stage {
                Some(Stage::Request) => ErrorCategory::InvalidInput,
                Some(Stage::Environment) => ErrorCategory::Environment,
                _ => ErrorCategory::Execution,
            },
        };
        ErrorResponse {
            error: code,
            desktop_diagnostic: match error {
                Self::DesktopVerification(diagnostic) => Some(*diagnostic),
                _ => None,
            },
            install_diagnostic: self.install_diagnostic(),
            launch_problem: matches!(error, Self::BrokenLauncher { .. })
                .then_some(LaunchProblem::BrokenLauncher),
            launcher_change: match error {
                Self::LauncherChanged(change) => Some(change.clone()),
                _ => None,
            },
            category,
            stage,
            detail: self.to_string(),
            reason: match error {
                Self::Shutdown(reason) => Some(*reason),
                _ => None,
            },
            plan: match error {
                Self::Manual(plan) => Some(RecoveryPlan::Update(*plan.clone())),
                Self::InstallPlan(plan) => Some(RecoveryPlan::Install(*plan.clone())),
                _ => None,
            },
            probe: match error {
                Self::Probe(probe) => Some(probe.clone()),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_failure_keeps_status_and_preserves_legacy_error_fields() {
        let error = Error::DesktopVerification(DesktopDiagnostic {
            target: DesktopVerificationTarget::Native,
            stage: DesktopVerificationStage::SignatureValidation,
            os_status: Some(-67061),
        })
        .at_stage(Stage::Verify);
        let response = serde_json::to_value(error.response()).unwrap();
        assert_eq!(response["stage"], "verify");
        assert_eq!(response["error"], "failed");
        assert_eq!(
            response["desktop_diagnostic"],
            serde_json::json!({
                "target":"native", "stage":"signature_validation", "os_status":-67061
            })
        );
        assert!(Error::Busy.response().desktop_diagnostic.is_none());
    }

    #[test]
    fn cleanup_overrides_operation_context_without_losing_the_cause() {
        let error = Error::Shutdown(shutdown::ShutdownError::Unconfirmed)
            .at_stage(Stage::Verify)
            .at_stage(Stage::Update);
        assert!(matches!(error.stage(), Some(Stage::Cleanup)));
        let response = serde_json::to_value(error.response()).unwrap();
        assert_eq!(response["stage"], "cleanup");
        assert_eq!(response["reason"], "unconfirmed");
        assert!(!response.as_object().unwrap().contains_key("probe"));
    }
}

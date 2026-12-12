//! First-install facts are independent from installer output and recovery policy.
use super::*;

impl Error {
    pub(super) fn install_step(self, step: InstallStep) -> Self {
        self.with_install_diagnostic(InstallDiagnostic {
            step,
            tool: None,
            exit_code: None,
            transfer_id: None,
            installer_exit_code: None,
        })
    }

    pub(super) fn with_install_diagnostic(self, diagnostic: InstallDiagnostic) -> Self {
        if matches!(self.root(), Self::Shutdown(_)) {
            return self;
        }
        Self::InstallContext {
            diagnostic,
            source: Box::new(self),
        }
    }
}

pub(super) fn command(step: InstallStep, command: &Installation) -> InstallDiagnostic {
    let tool = match command
        .program
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
    {
        Some("curl") => Some(InstallTool::Curl),
        Some("sh") => Some(InstallTool::Sh),
        Some("bash") => Some(InstallTool::Bash),
        Some("powershell.exe") => Some(InstallTool::Powershell),
        _ => None,
    };
    InstallDiagnostic {
        step,
        tool,
        exit_code: None,
        transfer_id: None,
        installer_exit_code: None,
    }
}

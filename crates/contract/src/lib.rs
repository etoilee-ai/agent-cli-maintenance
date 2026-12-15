//! Shared maintenance request, result and shutdown types for embedded hosts.
mod doctor;
pub use doctor::*;
pub mod protocol;
pub mod shutdown;
pub use protocol::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// JSON protocol exposed by the standalone maintenance executable.
pub const PROTOCOL_VERSION: u32 = 2;

/// The home directory and environment the app runs in, passed down instead of read globally so
/// tests and adapters see the same values.
#[derive(Debug, Clone, Default)]
pub struct HostEnv {
    pub home: PathBuf,
    /// On Windows, which ignores the case of environment names, the names are uppercase, so
    /// callers ask for them in uppercase.
    pub vars: BTreeMap<std::ffi::OsString, std::ffi::OsString>,
}

impl HostEnv {
    /// Read a native environment value without Unicode conversion.
    pub fn var_os(&self, name: &str) -> Option<&std::ffi::OsStr> {
        self.vars
            .get(std::ffi::OsStr::new(name))
            .map(|value| value.as_os_str())
            .filter(|value| !value.is_empty())
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars
            .get(std::ffi::OsStr::new(name))
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
#[error("{0}")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SystemText(String);

impl SystemText {
    /// What a failed operation said.
    pub fn of(error: &(impl std::error::Error + ?Sized)) -> Self {
        Self(error.to_string())
    }

    /// Text another program wrote, such as its standard error or an agent's message, or a
    /// diagnostic read back from storage.
    pub fn verbatim(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&std::io::Error> for SystemText {
    fn from(error: &std::io::Error) -> Self {
        Self::of(error)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CliInstallPlan {
    pub action: CliInstallAction,
    pub publisher: Option<String>,
    pub source: Option<String>,
    pub location: Option<String>,
    pub detail: Option<crate::SystemText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CliInstallAction {
    Install,
    Ready,
    Update,
    Repair,
    Unsupported,
    Busy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CliInstallPhase {
    Downloading,
    Installing,
    Verifying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CliAuthentication {
    Authenticated,
    Required,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CliUpdatePlan {
    pub automatic: bool,
    pub reason: Option<CliUpdateReason>,
    pub commands: Vec<CliUpdateCommand>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CliUpdateCommand {
    pub method: CliUpdateMethod,
    /// A shell-quoted command for Terminal on Unix or PowerShell on Windows.
    pub command: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CliUpdateMethod {
    Npm,
    Homebrew,
    Native,
    Winget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CliUpdateReason {
    UnknownInstallation,
    CustomPath,
    MissingManager,
    Unsupported,
    RequiresElevation,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum CliProbeError {
    #[error("{agent} returned an unrecognized version")]
    VersionInvalid { agent: String },
    #[error("{agent} returned version output exceeding {limit} bytes")]
    VersionOutputTooLarge { agent: String, limit: u64 },
    #[error(
        "{program} was not found. Install the CLI or set {override_variable} to its executable."
    )]
    MissingCli {
        program: String,
        override_variable: String,
    },
    #[error("Could not check the {agent} CLI version: {detail}")]
    VersionCheck { agent: String, detail: SystemText },
    #[error(
        "{agent} CLI did not report its version in time. Check the installation and try again."
    )]
    VersionTimeout { agent: String },
    #[error("{agent} CLI --version exited with {status}. Check the installation.")]
    VersionExited { agent: String, status: String },
}

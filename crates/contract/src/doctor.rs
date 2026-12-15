//! A display-only inventory. No executable update commands, target keys or raw probe output.
use crate::{CliUpdateMethod, CliUpdateReason, DesktopEntry, LaunchProblem};
use semver::Version;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DoctorReport {
    pub provider: String,
    pub os: String,
    pub arch: String,
    pub probed: bool,
    pub launchers: Vec<DoctorLauncher>,
    pub selection_problem: Option<LaunchProblem>,
    /// Advisory only. Obtain a fresh plan before offering an update.
    pub automatic_update: bool,
    pub manual_reason: Option<CliUpdateReason>,
    pub findings: Vec<DoctorFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DoctorLauncher {
    /// Home-relative when possible. Never pass this display string back to a command.
    pub path: String,
    pub selected: bool,
    pub method: Option<CliUpdateMethod>,
    pub owner: Option<String>,
    /// Only populated after a successful probe.
    pub version: Option<Version>,
    /// Hint from a recognized native installation's resolved release path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inferred_version: Option<Version>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<DesktopEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Exact directory match for the launcher or an alias in the supplied PATH.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_path: Option<bool>,
    pub problem: Option<LaunchProblem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DoctorFinding {
    pub code: FindingCode,
    pub severity: FindingSeverity,
    /// Zero-based index in launchers, or null for an inventory-wide observation.
    pub launcher: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum FindingSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum FindingCode {
    NoLaunchers,
    NoSelection,
    MultipleLaunchers,
    DifferentVersions,
    OlderSelectedVersion,
    LaunchProblem,
    ProbeFailed,
    ProbeUnavailable,
    AppManaged,
    DesktopUnverified,
    RequiresPin,
}

//! Transport types, independent of process execution and host admission.
use crate::{CliAuthentication, CliUpdateMethod, CliUpdatePlan};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Path-free observations. An OSStatus does not establish the underlying cause.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DesktopDiagnostic {
    pub target: DesktopVerificationTarget,
    pub stage: DesktopVerificationStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os_status: Option<i32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DesktopVerificationTarget {
    Native,
    ParentApplication,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DesktopVerificationStage {
    PathValidation,
    Metadata,
    Identity,
    CodeCreation,
    RequirementCreation,
    SignatureValidation,
}

/// Evidence about the selected entry. A verified executable can outlive its managing app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DesktopEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<DesktopDiagnostic>,
    pub kind: DesktopEntryKind,
    /// Set only after verifying the native code and, for a wrapper, its sealed resources.
    pub publisher: Option<DesktopPublisher>,
    pub maintenance: Option<ApplicationMaintenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_desktop: Option<ClaudeDesktop>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ClaudeDesktop {
    pub layout: ClaudeLayout,
    /// Separate from the closed protocol 2 DesktopPublisher field.
    pub publisher: Option<ClaudePublisher>,
    /// From Info.plist. Only a successful version probe measures the running CLI.
    pub declared_version: Version,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ClaudeLayout {
    Fixed,
    Download,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DesktopEntryKind {
    Native,
    Wrapper,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DesktopPublisher {
    Openai,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ClaudePublisher {
    Anthropic,
}

#[derive(Debug, Serialize, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ApplicationMaintenance {
    ParentApplication,
}

#[derive(Debug, Serialize, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ApplicationOwner {
    pub name: String,
    pub bundle_id: String,
    pub bundle_path: PathBuf,
    pub maintenance: ApplicationMaintenance,
}

#[derive(Debug, Serialize, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CandidateSource {
    Override,
    Path,
    LocalBin,
    ClaudeLocal,
    Volta,
    Bun,
    WindowsNpm,
    System,
    Nvm,
    Pnpm,
    NpmGlobal,
    NpmPrefix,
    Npmrc,
    Standalone,
}

#[derive(Debug, Serialize, Clone, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LaunchInfo {
    pub executable: Option<PathBuf>,
    pub resolved: Option<PathBuf>,
    pub method: Option<CliUpdateMethod>,
    pub path_prepend: Vec<PathBuf>,
    pub node: Option<PathBuf>,
    pub problem: Option<LaunchProblem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LaunchProblem {
    MissingCli,
    InvalidOverride,
    NotExecutable,
    BrokenLauncher,
    MissingRuntime,
}

#[derive(Debug, Serialize, Clone, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Inspection {
    pub executable: PathBuf,
    pub resolved: PathBuf,
    pub version: Version,
    pub method: Option<CliUpdateMethod>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Requirements {
    /// Optional caller-supplied floor. `None` imposes no minimum version.
    pub minimum: Option<Version>,
    /// Authoritative version for the selected release channel, when known to the host.
    pub channel_version: Option<Version>,
}

#[derive(Debug, Serialize, Clone, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Verification {
    pub installation: Inspection,
    pub minimum: Option<Version>,
    pub meets_minimum: Option<bool>,
    pub channel_version: Option<Version>,
    pub channel_status: ChannelStatus,
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ChannelStatus {
    Unknown,
    Current,
    Behind,
    Ahead,
}

impl Verification {
    pub fn satisfies_requirements(&self) -> bool {
        self.meets_minimum != Some(false) && self.channel_status != ChannelStatus::Behind
    }
}

#[derive(Debug, Serialize, Clone, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Update {
    pub before: Option<Inspection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_error: Option<String>,
    pub after: Verification,
}

#[derive(Clone, Copy, Serialize, Debug, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Inspect,
    Update,
    Verify,
}

#[derive(Debug, Serialize, Clone, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Install {
    pub after: Verification,
    pub authentication: CliAuthentication,
}

#[derive(Clone, Serialize, Debug, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Installation {
    /// Execution metadata is independent of optional human-readable recovery commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<CliUpdateMethod>,
    pub plan: CliUpdatePlan,
    pub program: Option<PathBuf>,
    pub args: Vec<String>,
    pub executable: Option<PathBuf>,
    pub remove_env: Vec<String>,
}

impl Installation {
    /// Legacy hand-built plans can still derive their method from a display command.
    pub fn execution_method(&self) -> Option<CliUpdateMethod> {
        self.method
            .or_else(|| self.plan.commands.first().map(|command| command.method))
    }
}

#[derive(Serialize, Debug, Clone, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UpdatePlan {
    /// Verified application responsible for updating this copy, independent of search source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_owner: Option<ApplicationOwner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<DesktopEntry>,
    #[serde(flatten)]
    pub installation: Installation,
    /// Opaque equality precondition. Only an identifiable automatic target has a key.
    pub target_key: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Operation {
    Capabilities,
    Discover,
    Doctor,
    Check,
    Resolve,
    Inspect,
    Plan,
    Update,
    Verify,
    InstallPlan,
    Install,
    AuthStatus,
    LoginPlan,
    Login,
}

/// A provider-owned login command. Never contains interactive input or authentication output.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LoginCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub path_prepend: Vec<PathBuf>,
    pub path_append: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum LoginAction {
    Login,
    Authenticated,
    Manual,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LoginPlan {
    pub provider: String,
    pub action: LoginAction,
    pub launch: LaunchInfo,
    pub authentication: Option<CliAuthentication>,
    /// Only present for an actionable login.
    pub command: Option<LoginCommand>,
    /// Temporary equality check for auth-status. Never authorizes an update.
    pub target_key: Option<String>,
}

/// Result of an optional, version-only probe. A failure belongs to one candidate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CandidateProbe {
    NotRequested,
    Unavailable,
    Ok { version: Version },
    Failed { error: crate::CliProbeError },
}

/// Two related paths can have different launch and probe results.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CodexEntrypoints {
    pub native: PathBuf,
    /// Expected path for nested distributions. Its presence and usability are independent.
    pub wrapper: Option<PathBuf>,
    /// A preference for this native candidate within this layout, never a selection.
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Candidate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_entrypoints: Option<CodexEntrypoints>,
    /// Verified application responsible for updating this copy, independent of search source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_owner: Option<ApplicationOwner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<DesktopEntry>,
    pub launch: LaunchInfo,
    pub search_dir: Option<PathBuf>,
    pub sources: Vec<CandidateSource>,
    /// Same resolved entry, runtime and owner. Only the primary launcher was probed.
    pub aliases: Vec<PathBuf>,
    /// A shadowed launcher in the same directory needs a manual override to reproduce.
    pub requires_pin: bool,
    pub probe: CandidateProbe,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Discovery {
    pub candidates: Vec<Candidate>,
}

/// Static support for this adapter and build. The local check determines availability.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Capabilities {
    pub protocol_version: u32,
    pub provider: String,
    pub os: String,
    pub arch: String,
    pub bundled: bool,
    pub operations: Vec<Operation>,
    /// Kept separate because older protocol 2 clients reject unknown operation names.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub doctor: bool,
    pub interactive_login: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub native_timeouts: bool,
    /// The adapter can observe some first-install payload transfers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub payload_progress: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub download_stall_timeout: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Check {
    /// Verified application responsible for updating this copy, independent of search source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_owner: Option<ApplicationOwner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<DesktopEntry>,
    pub launch: LaunchInfo,
    pub verification: Option<Verification>,
    pub authentication: Option<CliAuthentication>,
    pub action: crate::CliInstallAction,
    pub can_update: bool,
    pub manual_reason: Option<crate::CliUpdateReason>,
    pub probe: Option<crate::CliProbeError>,
}

/// Overrides in positive whole milliseconds. Omitted phases keep their defaults.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TimeoutOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authentication_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_stall_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup_ms: Option<std::num::NonZeroU32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_ms: Option<std::num::NonZeroU32>,
}

/// Caller policy is explicit; missing requirements impose no version floor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CommandRequest {
    pub operation: Operation,
    pub agent: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub probe: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeouts: Option<TimeoutOptions>,
    #[serde(default)]
    pub minimum: Option<Version>,
    #[serde(default)]
    pub channel_version: Option<Version>,
    #[serde(default)]
    pub expected_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remembered_launcher: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search_dirs: Vec<PathBuf>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Authentication {
    pub authentication: CliAuthentication,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ErrorCode {
    ManualRequired,
    TargetChanged,
    ManualLogin,
    Busy,
    Shutdown,
    TimedOut,
    InstallerFailed,
    PlanChanged,
    IntegrityFailed,
    VerificationFailed,
    Failed,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ErrorCategory {
    InvalidInput,
    Environment,
    Io,
    Probe,
    Execution,
    State,
    Cancellation,
    Timeout,
    Verification,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Stage {
    Request,
    Environment,
    Discovery,
    Inspect,
    Update,
    Install,
    Verify,
    Authentication,
    Login,
    Cleanup,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum RecoveryPlan {
    Update(CliUpdatePlan),
    Install(crate::CliInstallPlan),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LauncherChange {
    pub remembered: PathBuf,
    pub selected: Option<PathBuf>,
    pub reason: LauncherChangeReason,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum LauncherChangeReason {
    Missing,
    Mismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ErrorResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_diagnostic: Option<DesktopDiagnostic>,
    /// Facts from first installation. Never infer a cause by parsing detail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_diagnostic: Option<InstallDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch_problem: Option<LaunchProblem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launcher_change: Option<LauncherChange>,
    pub error: ErrorCode,
    pub detail: String,
    pub category: ErrorCategory,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<crate::shutdown::ShutdownError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<RecoveryPlan>,
    /// Machine-readable probe cause, independent of the operation's failure stage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe: Option<crate::CliProbeError>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ProgressPhase {
    Update(Phase),
    Install(crate::CliInstallPhase),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "ProgressEvent"))]
pub struct ProgressEvent<P = ProgressPhase> {
    pub phase: P,
    /// Observed installer activity within an existing coarse phase.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<InstallStep>,
    /// Verified bootstrap script length at the transition to installing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap_bytes: Option<u64>,
    /// Measured separately for each observed payload download.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer: Option<PayloadTransfer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Active,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PayloadTransfer {
    /// One-based, scoped to this installation. Never sum attempts.
    pub id: u32,
    pub state: TransferState,
    /// System curl's status for this attempt, when known. A retry may succeed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Observed output size while writing, or curl's final body byte count.
    pub received_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum InstallStep {
    DownloadBootstrap,
    VerifyBootstrap,
    RunInstaller,
    DownloadPayload,
    VerifyInstallation,
    CheckAuthentication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum InstallTool {
    Curl,
    Sh,
    Bash,
    Powershell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InstallDiagnostic {
    pub step: InstallStep,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<InstallTool>,
    /// Exit status of the named tool, absent on cancellation or timeout.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transfer_id: Option<u32>,
    /// Outer script status when reporting a nested downloader failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installer_exit_code: Option<i32>,
}

/// Schema inventory; CLI responses retain their existing untagged wire shapes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ProtocolMessage {
    Request(CommandRequest),
    Launch(LaunchInfo),
    Discovery(Discovery),
    Doctor(crate::DoctorReport),
    Capabilities(Capabilities),
    Check(Check),
    Inspection(Inspection),
    Verification(Verification),
    Update(Update),
    Install(Install),
    UpdatePlan(UpdatePlan),
    InstallPlan(crate::CliInstallPlan),
    LoginPlan(LoginPlan),
    Authentication(Authentication),
    Error(ErrorResponse),
    Progress(ProgressEvent),
}

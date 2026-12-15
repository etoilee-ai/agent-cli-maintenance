// Generated from the Rust schema by scripts/generate-swift.mjs. Do not edit.

public struct ApplicationMaintenance: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let parentApplication = Self(rawValue: "parent_application")
}

public struct ApplicationOwner: Decodable, Sendable {
    public let bundleId: String
    public let bundlePath: String
    public let maintenance: ApplicationMaintenance
    public let name: String
}

public struct Authentication: Decodable, Sendable {
    public let authentication: CliAuthentication
}

public struct Candidate: Decodable, Sendable {
    public let aliases: [String]
    public let applicationOwner: ApplicationOwner?
    public let codexEntrypoints: CodexEntrypoints?
    public let desktop: DesktopEntry?
    public let launch: LaunchInfo
    public let probe: CandidateProbe
    public let requiresPin: Bool
    public let searchDir: String?
    public let sources: [CandidateSource]
}

public struct CandidateProbeTag: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let notRequested = Self(rawValue: "not_requested")
    public static let unavailable = Self(rawValue: "unavailable")
    public static let ok = Self(rawValue: "ok")
    public static let failed = Self(rawValue: "failed")
}

public struct CandidateProbe: Decodable, Sendable {
    public let status: CandidateProbeTag
    public let version: SemVer?
    public let error: CliProbeError?
}

public struct CandidateSource: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let override = Self(rawValue: "override")
    public static let path = Self(rawValue: "path")
    public static let localBin = Self(rawValue: "local_bin")
    public static let claudeLocal = Self(rawValue: "claude_local")
    public static let volta = Self(rawValue: "volta")
    public static let bun = Self(rawValue: "bun")
    public static let windowsNpm = Self(rawValue: "windows_npm")
    public static let system = Self(rawValue: "system")
    public static let nvm = Self(rawValue: "nvm")
    public static let pnpm = Self(rawValue: "pnpm")
    public static let npmGlobal = Self(rawValue: "npm_global")
    public static let npmPrefix = Self(rawValue: "npm_prefix")
    public static let npmrc = Self(rawValue: "npmrc")
    public static let standalone = Self(rawValue: "standalone")
}

public struct Capabilities: Decodable, Sendable {
    public let arch: String
    public let bundled: Bool
    public let doctor: Bool?
    public let downloadStallTimeout: Bool?
    public let interactiveLogin: Bool
    public let nativeTimeouts: Bool?
    public let operations: [MaintenanceOperation]
    public let os: String
    public let payloadProgress: Bool?
    public let protocolVersion: UInt32
    public let provider: String
}

public struct ChannelStatus: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let unknown = Self(rawValue: "unknown")
    public static let current = Self(rawValue: "current")
    public static let behind = Self(rawValue: "behind")
    public static let ahead = Self(rawValue: "ahead")
}

public struct Check: Decodable, Sendable {
    public let action: CliInstallAction
    public let applicationOwner: ApplicationOwner?
    public let authentication: CliAuthentication?
    public let canUpdate: Bool
    public let desktop: DesktopEntry?
    public let launch: LaunchInfo
    public let manualReason: CliUpdateReason?
    public let probe: CliProbeError?
    public let verification: Verification?
}

public struct ClaudeDesktop: Decodable, Sendable {
    public let declaredVersion: SemVer
    public let layout: ClaudeLayout
    public let publisher: ClaudePublisher?
}

public struct ClaudeLayout: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let fixed = Self(rawValue: "fixed")
    public static let download = Self(rawValue: "download")
}

public struct ClaudePublisher: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let anthropic = Self(rawValue: "anthropic")
}

public struct CliAuthentication: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let authenticated = Self(rawValue: "authenticated")
    public static let required = Self(rawValue: "required")
    public static let unknown = Self(rawValue: "unknown")
}

public struct CliInstallAction: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let install = Self(rawValue: "install")
    public static let ready = Self(rawValue: "ready")
    public static let update = Self(rawValue: "update")
    public static let repair = Self(rawValue: "repair")
    public static let unsupported = Self(rawValue: "unsupported")
    public static let busy = Self(rawValue: "busy")
}

public struct CliInstallPhase: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let downloading = Self(rawValue: "downloading")
    public static let installing = Self(rawValue: "installing")
    public static let verifying = Self(rawValue: "verifying")
}

public struct CliInstallPlan: Decodable, Sendable {
    public let action: CliInstallAction
    public let detail: String?
    public let location: String?
    public let publisher: String?
    public let source: String?
}

public struct CliProbeErrorTag: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let versionInvalid = Self(rawValue: "version_invalid")
    public static let versionOutputTooLarge = Self(rawValue: "version_output_too_large")
    public static let missingCli = Self(rawValue: "missing_cli")
    public static let versionCheck = Self(rawValue: "version_check")
    public static let versionTimeout = Self(rawValue: "version_timeout")
    public static let versionExited = Self(rawValue: "version_exited")
}

public struct CliProbeError: Decodable, Sendable {
    public let agent: String?
    public let kind: CliProbeErrorTag
    public let limit: UInt64?
    public let overrideVariable: String?
    public let program: String?
    public let detail: String?
    public let status: String?
}

public struct CliUpdateCommand: Decodable, Sendable {
    public let command: String
    public let method: CliUpdateMethod
}

public struct CliUpdateMethod: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let npm = Self(rawValue: "npm")
    public static let homebrew = Self(rawValue: "homebrew")
    public static let native = Self(rawValue: "native")
    public static let winget = Self(rawValue: "winget")
}

public struct CliUpdatePlan: Decodable, Sendable {
    public let automatic: Bool
    public let commands: [CliUpdateCommand]
    public let reason: CliUpdateReason?
}

public struct CliUpdateReason: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let unknownInstallation = Self(rawValue: "unknown_installation")
    public static let customPath = Self(rawValue: "custom_path")
    public static let missingManager = Self(rawValue: "missing_manager")
    public static let unsupported = Self(rawValue: "unsupported")
    public static let requiresElevation = Self(rawValue: "requires_elevation")
}

public struct CodexEntrypoints: Decodable, Sendable {
    public let native: String
    public let recommended: Bool
    public let wrapper: String?
}

public struct DesktopDiagnostic: Decodable, Sendable {
    public let osStatus: Int32?
    public let stage: DesktopVerificationStage
    public let target: DesktopVerificationTarget
}

public struct DesktopEntry: Decodable, Sendable {
    public let claudeDesktop: ClaudeDesktop?
    public let diagnostic: DesktopDiagnostic?
    public let kind: DesktopEntryKind
    public let maintenance: ApplicationMaintenance?
    public let publisher: DesktopPublisher?
}

public struct DesktopEntryKind: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let native = Self(rawValue: "native")
    public static let wrapper = Self(rawValue: "wrapper")
}

public struct DesktopPublisher: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let openai = Self(rawValue: "openai")
}

public struct DesktopVerificationStage: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let pathValidation = Self(rawValue: "path_validation")
    public static let metadata = Self(rawValue: "metadata")
    public static let identity = Self(rawValue: "identity")
    public static let codeCreation = Self(rawValue: "code_creation")
    public static let requirementCreation = Self(rawValue: "requirement_creation")
    public static let signatureValidation = Self(rawValue: "signature_validation")
}

public struct DesktopVerificationTarget: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let native = Self(rawValue: "native")
    public static let parentApplication = Self(rawValue: "parent_application")
}

public struct Discovery: Decodable, Sendable {
    public let candidates: [Candidate]
}

public struct DoctorFinding: Decodable, Sendable {
    public let code: FindingCode
    public let launcher: UInt32?
    public let severity: FindingSeverity
}

public struct DoctorLauncher: Decodable, Sendable {
    public let aliases: [String]?
    public let desktop: DesktopEntry?
    public let inferredVersion: SemVer?
    public let method: CliUpdateMethod?
    public let onPath: Bool?
    public let owner: String?
    public let ownerPath: String?
    public let path: String
    public let problem: LaunchProblem?
    public let selected: Bool
    public let version: SemVer?
}

public struct DoctorReport: Decodable, Sendable {
    public let arch: String
    public let automaticUpdate: Bool
    public let findings: [DoctorFinding]
    public let launchers: [DoctorLauncher]
    public let manualReason: CliUpdateReason?
    public let os: String
    public let probed: Bool
    public let provider: String
    public let selectionProblem: LaunchProblem?
}

public struct ErrorCategory: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let invalidInput = Self(rawValue: "invalid_input")
    public static let environment = Self(rawValue: "environment")
    public static let io = Self(rawValue: "io")
    public static let probe = Self(rawValue: "probe")
    public static let execution = Self(rawValue: "execution")
    public static let state = Self(rawValue: "state")
    public static let cancellation = Self(rawValue: "cancellation")
    public static let timeout = Self(rawValue: "timeout")
    public static let verification = Self(rawValue: "verification")
}

public struct ErrorCode: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let manualRequired = Self(rawValue: "manual_required")
    public static let targetChanged = Self(rawValue: "target_changed")
    public static let manualLogin = Self(rawValue: "manual_login")
    public static let busy = Self(rawValue: "busy")
    public static let shutdown = Self(rawValue: "shutdown")
    public static let timedOut = Self(rawValue: "timed_out")
    public static let installerFailed = Self(rawValue: "installer_failed")
    public static let planChanged = Self(rawValue: "plan_changed")
    public static let integrityFailed = Self(rawValue: "integrity_failed")
    public static let verificationFailed = Self(rawValue: "verification_failed")
    public static let failed = Self(rawValue: "failed")
}

public struct ErrorResponse: Decodable, Sendable {
    public let category: ErrorCategory
    public let desktopDiagnostic: DesktopDiagnostic?
    public let detail: String
    public let error: ErrorCode
    public let installDiagnostic: InstallDiagnostic?
    public let launchProblem: LaunchProblem?
    public let launcherChange: LauncherChange?
    public let plan: RecoveryPlan?
    public let probe: CliProbeError?
    public let reason: ShutdownError?
    public let stage: Stage?
}

public struct FindingCode: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let noLaunchers = Self(rawValue: "no_launchers")
    public static let noSelection = Self(rawValue: "no_selection")
    public static let multipleLaunchers = Self(rawValue: "multiple_launchers")
    public static let differentVersions = Self(rawValue: "different_versions")
    public static let olderSelectedVersion = Self(rawValue: "older_selected_version")
    public static let launchProblem = Self(rawValue: "launch_problem")
    public static let probeFailed = Self(rawValue: "probe_failed")
    public static let probeUnavailable = Self(rawValue: "probe_unavailable")
    public static let appManaged = Self(rawValue: "app_managed")
    public static let desktopUnverified = Self(rawValue: "desktop_unverified")
    public static let requiresPin = Self(rawValue: "requires_pin")
}

public struct FindingSeverity: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let info = Self(rawValue: "info")
    public static let warning = Self(rawValue: "warning")
    public static let error = Self(rawValue: "error")
}

public struct Inspection: Decodable, Sendable {
    public let executable: String
    public let method: CliUpdateMethod?
    public let resolved: String
    public let version: SemVer
}

public struct Install: Decodable, Sendable {
    public let after: Verification
    public let authentication: CliAuthentication
}

public struct InstallDiagnostic: Decodable, Sendable {
    public let exitCode: Int32?
    public let installerExitCode: Int32?
    public let step: InstallStep
    public let tool: InstallTool?
    public let transferId: UInt32?
}

public struct InstallStep: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let downloadBootstrap = Self(rawValue: "download_bootstrap")
    public static let verifyBootstrap = Self(rawValue: "verify_bootstrap")
    public static let runInstaller = Self(rawValue: "run_installer")
    public static let downloadPayload = Self(rawValue: "download_payload")
    public static let verifyInstallation = Self(rawValue: "verify_installation")
    public static let checkAuthentication = Self(rawValue: "check_authentication")
}

public struct InstallTool: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let curl = Self(rawValue: "curl")
    public static let sh = Self(rawValue: "sh")
    public static let bash = Self(rawValue: "bash")
    public static let powershell = Self(rawValue: "powershell")
}

public struct LaunchInfo: Decodable, Sendable {
    public let executable: String?
    public let method: CliUpdateMethod?
    public let node: String?
    public let pathPrepend: [String]
    public let problem: LaunchProblem?
    public let resolved: String?
}

public struct LaunchProblem: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let missingCli = Self(rawValue: "missing_cli")
    public static let invalidOverride = Self(rawValue: "invalid_override")
    public static let notExecutable = Self(rawValue: "not_executable")
    public static let brokenLauncher = Self(rawValue: "broken_launcher")
    public static let missingRuntime = Self(rawValue: "missing_runtime")
}

public struct LauncherChange: Decodable, Sendable {
    public let reason: LauncherChangeReason
    public let remembered: String
    public let selected: String?
}

public struct LauncherChangeReason: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let missing = Self(rawValue: "missing")
    public static let mismatch = Self(rawValue: "mismatch")
}

public struct LoginAction: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let login = Self(rawValue: "login")
    public static let authenticated = Self(rawValue: "authenticated")
    public static let manual = Self(rawValue: "manual")
    public static let unavailable = Self(rawValue: "unavailable")
}

public struct LoginCommand: Decodable, Sendable {
    public let args: [String]
    public let cwd: String
    public let pathAppend: [String]
    public let pathPrepend: [String]
    public let program: String
}

public struct LoginPlan: Decodable, Sendable {
    public let action: LoginAction
    public let authentication: CliAuthentication?
    public let command: LoginCommand?
    public let launch: LaunchInfo
    public let provider: String
    public let targetKey: String?
}

public struct MaintenanceOperation: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let capabilities = Self(rawValue: "capabilities")
    public static let discover = Self(rawValue: "discover")
    public static let doctor = Self(rawValue: "doctor")
    public static let check = Self(rawValue: "check")
    public static let resolve = Self(rawValue: "resolve")
    public static let inspect = Self(rawValue: "inspect")
    public static let plan = Self(rawValue: "plan")
    public static let update = Self(rawValue: "update")
    public static let verify = Self(rawValue: "verify")
    public static let installPlan = Self(rawValue: "install-plan")
    public static let install = Self(rawValue: "install")
    public static let authStatus = Self(rawValue: "auth-status")
    public static let loginPlan = Self(rawValue: "login-plan")
    public static let login = Self(rawValue: "login")
}

public struct PayloadTransfer: Decodable, Sendable {
    public let exitCode: Int32?
    public let id: UInt32
    public let receivedBytes: UInt64
    public let state: TransferState
    public let totalBytes: UInt64?
}

public struct Phase: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let inspect = Self(rawValue: "inspect")
    public static let update = Self(rawValue: "update")
    public static let verify = Self(rawValue: "verify")
}

public struct ProgressEvent: Decodable, Sendable {
    public let bootstrapBytes: UInt64?
    public let phase: ProgressPhase
    public let step: InstallStep?
    public let transfer: PayloadTransfer?
}

public struct ProgressPhase: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let inspect = Self(rawValue: "inspect")
    public static let update = Self(rawValue: "update")
    public static let verify = Self(rawValue: "verify")
    public static let downloading = Self(rawValue: "downloading")
    public static let installing = Self(rawValue: "installing")
    public static let verifying = Self(rawValue: "verifying")
}

public typealias SemVer = String

public struct ShutdownError: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let stopping = Self(rawValue: "stopping")
    public static let unconfirmed = Self(rawValue: "unconfirmed")
}

public struct Stage: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let request = Self(rawValue: "request")
    public static let environment = Self(rawValue: "environment")
    public static let discovery = Self(rawValue: "discovery")
    public static let inspect = Self(rawValue: "inspect")
    public static let update = Self(rawValue: "update")
    public static let install = Self(rawValue: "install")
    public static let verify = Self(rawValue: "verify")
    public static let authentication = Self(rawValue: "authentication")
    public static let login = Self(rawValue: "login")
    public static let cleanup = Self(rawValue: "cleanup")
}

public struct TransferState: RawRepresentable, Decodable, Hashable, Sendable {
    public let rawValue: String
    public init(rawValue: String) { self.rawValue = rawValue }
    public static let active = Self(rawValue: "active")
    public static let completed = Self(rawValue: "completed")
    public static let failed = Self(rawValue: "failed")
}

public struct Update: Decodable, Sendable {
    public let after: Verification
    public let before: Inspection?
    public let beforeError: String?
}

public struct UpdatePlan: Decodable, Sendable {
    public let applicationOwner: ApplicationOwner?
    public let args: [String]
    public let desktop: DesktopEntry?
    public let executable: String?
    public let method: CliUpdateMethod?
    public let plan: CliUpdatePlan
    public let program: String?
    public let removeEnv: [String]
    public let targetKey: String?
}

public struct Verification: Decodable, Sendable {
    public let channelStatus: ChannelStatus
    public let channelVersion: SemVer?
    public let installation: Inspection
    public let meetsMinimum: Bool?
    public let minimum: SemVer?
}

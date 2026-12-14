import Foundation
#if canImport(Security)
import Security
import Darwin
#else
import Glibc
#endif

struct FileIdentity: Equatable, Sendable {
    let device: dev_t
    let inode: ino_t
    let changed: Int
    let nanos: Int

    init?(_ url: URL, executable: Bool = true) {
        var info = stat()
        guard url.isFileURL, url.resolvingSymlinksInPath().path == url.path,
              lstat(url.path, &info) == 0, info.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG),
              !executable || access(url.path, X_OK) == 0 else { return nil }
        self.init(info)
    }

    init?(descriptor: Int32) {
        var info = stat()
        guard fstat(descriptor, &info) == 0, info.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG) else { return nil }
        self.init(info)
    }

    private init(_ info: stat) {
        device = info.st_dev
        inode = info.st_ino
        #if canImport(Darwin)
        changed = info.st_ctimespec.tv_sec
        nanos = info.st_ctimespec.tv_nsec
        #else
        changed = info.st_ctim.tv_sec
        nanos = info.st_ctim.tv_nsec
        #endif
    }
}

extension DesktopDiscovery {
    struct Metadata: Equatable, Sendable {
        let url: URL
        let identity: FileIdentity

        init?(_ bundle: URL) {
            url = bundle.appendingPathComponent("Contents/Info.plist")
            guard let file = FileIdentity(url, executable: false) else { return nil }
            identity = file
        }

        var isCurrent: Bool { FileIdentity(url, executable: false) == identity }
    }

    /// Evidence at verification time. Recheck at use and apply OS launch constraints in the host.
    public struct Verified: Sendable {
        public let executable: URL
        public let teamIdentifier: String
        public let signingIdentifier: String
        public let managedBy: Application?
        let identity: FileIdentity
        let metadata: Metadata?
        /// Snapshot of the native file and its main plist only. Never a current seal assertion.
        public var isCurrent: Bool { FileIdentity(executable) == identity && metadata?.isCurrent != false }
    }

    // Security can synchronously scan an entire app. Bound concurrent scans and
    // keep them off the Swift cooperative executor.
    private static let signatureQueue: OperationQueue = {
        let queue = OperationQueue()
        queue.name = "AgentCLIDiscovery.signatures"
        queue.maxConcurrentOperationCount = 2
        return queue
    }()

    static func signatureQoS(_ priority: TaskPriority) -> QualityOfService {
        if priority.rawValue > TaskPriority.high.rawValue { return .userInteractive }
        if priority.rawValue >= TaskPriority.high.rawValue { return .userInitiated }
        if priority.rawValue >= TaskPriority.medium.rawValue { return .default }
        if priority.rawValue >= TaskPriority.low.rawValue { return .utility }
        return .background
    }

    /// The failed verification step. No user paths or localized Security messages.
    public struct Diagnostic: Equatable, Sendable {
        public enum Target: String, Sendable {
            case native
            case parentApplication = "parent_application"
        }
        public enum Stage: String, Sendable {
            case pathValidation = "path_validation"
            case metadata, identity
            case codeCreation = "code_creation"
            case requirementCreation = "requirement_creation"
            case signatureValidation = "signature_validation"
        }
        public let target: Target
        public let stage: Stage
        public let osStatus: Int32?

        init(_ stage: Stage, _ target: Target = .native, _ status: Int32? = nil) {
            self.target = target
            self.stage = stage
            self.osStatus = status
        }
    }

    /// A verified native Codex program can have a separate parent seal failure.
    public struct VerificationResult: Sendable {
        public let verified: Verified?
        public let diagnostic: Diagnostic?

        static func failure(_ reason: Diagnostic) -> Self {
            Self(verified: nil, diagnostic: reason)
        }
    }

    /// Only the requested native executable is validated. Wrapper scripts are inventory only.
    public static func verifyNative(_ candidate: Candidate, reusing previous: Verified? = nil) async throws -> Verified? {
        try await verifyNativeDetailed(candidate, reusing: previous).verified
    }

    /// Returns the same evidence plus a diagnostic when available. Cancellation still throws.
    public static func verifyNativeDetailed(_ candidate: Candidate,
                                            reusing previous: Verified? = nil) async throws -> VerificationResult {
        try await verifyOnQueue(candidate, reusing: previous)
    }

    typealias Validator = @Sendable (URL, String, Diagnostic.Target) -> Diagnostic?
    typealias Sample = (result: VerificationResult, timing: VerificationTiming?)

    static func verifyOnQueue(_ candidate: Candidate, reusing previous: Verified? = nil,
                              queue: OperationQueue = signatureQueue,
                              validate: Validator? = nil) async throws -> VerificationResult {
        try await runVerification(candidate, reusing: previous, queue: queue, validate: validate).result
    }

    static func runVerification(_ candidate: Candidate, reusing previous: Verified? = nil,
                                queue: OperationQueue = signatureQueue, timed: Bool = false,
                                validate: Validator? = nil) async throws -> Sample {
        try Task.checkCancellation()
        guard candidate.layout != .wrapper else { return (VerificationResult(verified: nil, diagnostic: nil), nil) }
        let (results, output) = AsyncStream<Sample>.makeStream()
        let operation = BlockOperation()
        operation.qualityOfService = signatureQoS(Task.currentPriority)
        let submitted = timed ? DispatchTime.now().uptimeNanoseconds : nil
        operation.addExecutionBlock { [weak operation] in
            guard let operation, !operation.isCancelled else { return }
            let recorder = submitted.map(VerificationTiming.Recorder.init)
            let value = verifyDetailed(candidate, reusing: previous, recorder: recorder,
                                       cancelled: { operation.isCancelled }) { path, rule, target in
                if let validate { return validate(path, rule, target) }
                return validateSignature(path, rule, target, recorder: recorder)
            }
            if let value { output.yield((value, recorder?.snapshot)) }
        }
        operation.completionBlock = { output.finish() }
        // An in-flight Security call cannot be interrupted. Stop waiting on
        // cancellation and skip any remaining signature phases on the worker.
        return try await withTaskCancellationHandler {
            queue.addOperation(operation)
            var iterator = results.makeAsyncIterator()
            let value = await iterator.next()
            try Task.checkCancellation()
            guard let value else { throw CancellationError() }
            return value
        } onCancel: {
            operation.cancel()
            output.finish()
        }
    }

    static func verifyDetailed(_ candidate: Candidate, reusing previous: Verified? = nil,
                       recorder: VerificationTiming.Recorder? = nil,
                       cancelled: () -> Bool = { false },
                       validate: (URL, String, Diagnostic.Target) -> Diagnostic?) -> VerificationResult? {
        let path = candidate.executable
        guard candidate.layout != .wrapper else { return VerificationResult(verified: nil, diagnostic: nil) }
        recorder?.start()
        guard let before = FileIdentity(path) else { return .failure(Diagnostic(.pathValidation)) }
        // Pin the actual file across Security's lookup. A path-only before/after
        // comparison cannot detect an ancestor renamed away and restored.
        let fd = open(path.path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK)
        guard fd >= 0 else { return .failure(Diagnostic(.pathValidation)) }
        defer { _ = close(fd) }
        guard FileIdentity(descriptor: fd) == before else { return .failure(Diagnostic(.identity)) }
        recorder?.mark(.identity)
        #if canImport(Darwin)
        recorder?.start()
        guard let guardPath = PathGuard(path, expected: before) else { return .failure(Diagnostic(.pathValidation)) }
        recorder?.mark(.pathGuard)
        let pinned = path
        #else
        // Non-macOS test hosts have no Security framework or bundle verification.
        let pinned = URL(fileURLWithPath: "/dev/fd/\(fd)", isDirectory: false)
        #endif
        recorder?.start()
        let claude = candidate.application == .claude
        let bundled = claude || candidate.wrapper != nil
        let nativeBundle = path.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let metadata = bundled ? Metadata(nativeBundle) : nil
        if bundled && metadata == nil { return .failure(Diagnostic(.metadata)) }
        recorder?.mark(.metadata)
        #if canImport(Darwin)
        // Main executables in both CLI bundles can seal external plists.
        recorder?.start()
        let plistGuard = metadata.flatMap { PathGuard($0.url, expected: $0.identity, executable: false) }
        if bundled && plistGuard == nil { return .failure(Diagnostic(.pathValidation)) }
        recorder?.mark(.plistGuard)
        #endif
        let team = claude ? "Q6L2SF6YDW" : "2DC432GLL2"
        let identifier = claude ? "com.anthropic.claude-code" : "codex"
        let developer = "anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists"
            + " and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
            + " and certificate leaf[subject.OU] = \"\(team)\""
        // A nested bundle can seal resources beyond its plist. Reuse only for a
        // standalone Mach-O, never a CLI bundle signature or outer application seal.
        let unchanged = !bundled && previous?.executable == path && previous?.identity == before
            && previous?.metadata == metadata
            && previous?.teamIdentifier == team && previous?.signingIdentifier == identifier
        guard !cancelled() else { return nil }
        if !unchanged, let reason = validate(pinned, developer + " and identifier \"\(identifier)\"", .native) {
            return .failure(reason)
        }
        guard !cancelled() else { return nil }
        let owner: Application?
        var diagnostic: Diagnostic?
        if claude {
            recorder?.start()
            guard version(candidate.bundle) == candidate.declaredVersion else { return .failure(Diagnostic(.metadata)) }
            recorder?.mark(.version)
            owner = .claude
        } else {
            let seal = developer + " and identifier \"com.openai.codex\""
                + " and info[CFBundleIdentifier] = \"com.openai.codex\""
                + " and info[CFBundleName] = \"\(candidate.application.rawValue)\""
            guard !cancelled() else { return nil }
            diagnostic = validate(candidate.bundle, seal, .parentApplication)
            owner = diagnostic == nil ? candidate.application : nil
        }
        recorder?.start()
        guard metadata?.isCurrent != false, FileIdentity(descriptor: fd) == before, FileIdentity(path) == before else { return .failure(Diagnostic(.identity)) }
        #if canImport(Darwin)
        guard guardPath.unchanged, plistGuard?.unchanged != false else { return .failure(Diagnostic(.identity)) }
        #endif
        recorder?.mark(.finalChecks)
        let verified = Verified(executable: path, teamIdentifier: team, signingIdentifier: identifier,
                        managedBy: owner, identity: before, metadata: metadata)
        return VerificationResult(verified: verified, diagnostic: diagnostic)
    }

    private static func validateSignature(_ path: URL, _ requirement: String,
                                          _ target: Diagnostic.Target, recorder: VerificationTiming.Recorder?) -> Diagnostic? {
        #if canImport(Security)
        var code: SecStaticCode?
        var rule: SecRequirement?
        recorder?.start()
        let creation = SecStaticCodeCreateWithPath(path as CFURL, [], &code)
        recorder?.mark(.codeCreation)
        guard creation == errSecSuccess, let code else {
            return Diagnostic(.codeCreation, target, creation == errSecSuccess ? nil : creation)
        }
        recorder?.start()
        let compilation = SecRequirementCreateWithString(requirement as CFString, [], &rule)
        recorder?.mark(.requirementCreation)
        guard compilation == errSecSuccess, let rule else {
            return Diagnostic(.requirementCreation, target, compilation == errSecSuccess ? nil : compilation)
        }
        // Match security-framework-sys's kSecCSNoNetworkAccess. Some macOS SDKs
        // omit the symbolic constant from the Swift overlay.
        let offline: UInt32 = 1 << 29
        let flags = SecCSFlags(rawValue: UInt32(kSecCSCheckAllArchitectures) | offline)
        recorder?.start()
        let status = SecStaticCodeCheckValidity(code, flags, rule)
        recorder?.mark(.validity)
        return status == errSecSuccess ? nil : Diagnostic(.signatureValidation, target, status)
        #else
        return Diagnostic(.codeCreation, target)
        #endif
    }
}

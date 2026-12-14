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

    /// Only the requested native executable is validated. Wrapper scripts are inventory only.
    public static func verifyNative(_ candidate: Candidate, reusing previous: Verified? = nil) async throws -> Verified? {
        try await verifyOnQueue(candidate, reusing: previous, signed: validateSignature)
    }

    static func verifyOnQueue(_ candidate: Candidate, reusing previous: Verified? = nil,
                              queue: OperationQueue = signatureQueue,
                              signed: @escaping @Sendable (URL, String) -> Bool) async throws -> Verified? {
        try Task.checkCancellation()
        guard candidate.layout != .wrapper else { return nil }
        let (results, output) = AsyncStream<Verified>.makeStream()
        let operation = BlockOperation()
        operation.qualityOfService = signatureQoS(Task.currentPriority)
        operation.addExecutionBlock { [weak operation] in
            guard let operation, !operation.isCancelled else { return }
            if let value = verify(candidate, reusing: previous, cancelled: { operation.isCancelled }, signed: signed) {
                output.yield(value)
            }
        }
        operation.completionBlock = { output.finish() }
        // An in-flight Security call cannot be interrupted. Stop waiting on
        // cancellation and skip any remaining signature phases on the worker.
        return try await withTaskCancellationHandler {
            queue.addOperation(operation)
            var iterator = results.makeAsyncIterator()
            let value = await iterator.next()
            try Task.checkCancellation()
            return value
        } onCancel: {
            operation.cancel()
            output.finish()
        }
    }

    static func verify(_ candidate: Candidate, reusing previous: Verified? = nil,
                       cancelled: () -> Bool = { false },
                       signed: (URL, String) -> Bool) -> Verified? {
        let path = candidate.executable
        guard candidate.layout != .wrapper, let before = FileIdentity(path) else { return nil }
        // Pin the actual file across Security's lookup. A path-only before/after
        // comparison cannot detect an ancestor renamed away and restored.
        let fd = open(path.path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK)
        guard fd >= 0 else { return nil }
        defer { _ = close(fd) }
        guard FileIdentity(descriptor: fd) == before else { return nil }
        #if canImport(Darwin)
        guard let guardPath = PathGuard(path, expected: before) else { return nil }
        let pinned = path
        #else
        // Non-macOS test hosts have no Security framework or bundle verification.
        let pinned = URL(fileURLWithPath: "/dev/fd/\(fd)", isDirectory: false)
        #endif
        let claude = candidate.application == .claude
        let bundled = claude || candidate.wrapper != nil
        let nativeBundle = path.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let metadata = bundled ? Metadata(nativeBundle) : nil
        if bundled && metadata == nil { return nil }
        #if canImport(Darwin)
        // Main executables in both CLI bundles can seal external plists.
        let plistGuard = metadata.flatMap { PathGuard($0.url, expected: $0.identity, executable: false) }
        if bundled && plistGuard == nil { return nil }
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
        guard unchanged || signed(pinned, developer + " and identifier \"\(identifier)\"") else { return nil }
        guard !cancelled() else { return nil }
        let owner: Application?
        if claude {
            guard version(candidate.bundle) == candidate.declaredVersion else { return nil }
            owner = .claude
        } else {
            let seal = developer + " and identifier \"com.openai.codex\""
                + " and info[CFBundleIdentifier] = \"com.openai.codex\""
                + " and info[CFBundleName] = \"\(candidate.application.rawValue)\""
            guard !cancelled() else { return nil }
            owner = signed(candidate.bundle, seal) ? candidate.application : nil
        }
        guard metadata?.isCurrent != false, FileIdentity(descriptor: fd) == before, FileIdentity(path) == before else { return nil }
        #if canImport(Darwin)
        guard guardPath.unchanged, plistGuard?.unchanged != false else { return nil }
        #endif
        return Verified(executable: path, teamIdentifier: team, signingIdentifier: identifier,
                        managedBy: owner, identity: before, metadata: metadata)
    }

    private static func validateSignature(_ path: URL, _ requirement: String) -> Bool {
        #if canImport(Security)
        var code: SecStaticCode?
        var rule: SecRequirement?
        guard SecStaticCodeCreateWithPath(path as CFURL, [], &code) == errSecSuccess, let code,
              SecRequirementCreateWithString(requirement as CFString, [], &rule) == errSecSuccess, let rule
        else { return false }
        // Match security-framework-sys's kSecCSNoNetworkAccess. Some macOS SDKs
        // omit the symbolic constant from the Swift overlay.
        let offline: UInt32 = 1 << 29
        let flags = SecCSFlags(rawValue: UInt32(kSecCSCheckAllArchitectures) | offline)
        return SecStaticCodeCheckValidity(code, flags, rule) == errSecSuccess
        #else
        return false
        #endif
    }
}

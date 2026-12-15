import Foundation
#if canImport(Darwin)
import Darwin
#else
import Glibc
#endif

/// Experimental, local inventory only. No PATH search, process creation or provider probes.
public struct DesktopDiscovery: Sendable {
    public enum Provider: Sendable { case codex, claudeCode }
    public enum Layout: String, Sendable { case native, wrapper, fixed, download }
    public enum Application: String, Sendable { case chatGPT = "ChatGPT", codex = "Codex", claude = "Claude" }

    /// Paths and metadata are hints. Call verifyNative before considering a native candidate.
    public struct Candidate: Sendable {
        public let executable: URL
        public let layout: Layout
        public let declaredVersion: String?
        /// An expected path, even if its counterpart is missing.
        public let native: URL
        public let wrapper: URL?
        /// Inferred from the layout. Use Verified.managedBy for verified management information.
        public let application: Application
        /// Outer ChatGPT.app or Codex.app, or the slot's claude.app for Claude Code.
        public let bundle: URL
    }

    public struct SkippedEntry: Sendable {
        public enum Reason: String, Sendable {
            case redirectedEntry, unreadableDirectory
            case invalidExecutable, invalidMetadata, unexpectedBundleIdentifier, unsupportedVersion
        }

        /// Local entry that failed inventory. May contain private user paths.
        public let url: URL
        public let reason: Reason
    }

    public struct DiscoveryResult: Sendable {
        public let candidates: [Candidate]
        public let skipped: [SkippedEntry]
    }

    typealias SkipHandler = (URL, SkippedEntry.Reason) -> Void

    private let home: URL
    private let applications: [URL]

    public init(home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        self.init(home: home, applications: [home.appendingPathComponent("Applications"),
                                            URL(fileURLWithPath: "/Applications")])
    }

    /// Replace the default Codex application roots, in search order. An empty list disables them.
    /// Claude Desktop slots are always relative to home.
    public init(home: URL, applications: [URL]) {
        self.home = home
        self.applications = applications
    }

    public func discover(_ provider: Provider) async throws -> [Candidate] {
        try await background { try self.inventory(provider, onSkip: nil) }
    }

    /// Also explain rejected entries. Missing optional layouts and unrelated files are normal.
    public func discoverDetailed(_ provider: Provider) async throws -> DiscoveryResult {
        try await background {
            var skipped: [SkippedEntry] = []
            let candidates = try self.inventory(provider) { url, reason in
                skipped.append(SkippedEntry(url: url, reason: reason))
            }
            return DiscoveryResult(candidates: candidates, skipped: skipped)
        }
    }

    private func inventory(_ provider: Provider, onSkip: SkipHandler?) throws -> [Candidate] {
        switch provider {
        case .codex: return try codex(onSkip: onSkip)
        case .claudeCode: return try claude(onSkip: onSkip)
        }
    }

    private func codex(onSkip: SkipHandler?) throws -> [Candidate] {
        var result: [Candidate] = []
        var payloads: [Candidate] = []
        var visited = Set<String>()
        for location in applications {
            try Task.checkCancellation()
            guard location.isFileURL else { continue }
            let base = location.resolvingSymlinksInPath()
            guard visited.insert(base.path).inserted else { continue }
            for app in [Application.chatGPT, .codex] {
                try Task.checkCancellation()
                let bundle = base.appendingPathComponent(app.rawValue + ".app")
                let resources = bundle.appendingPathComponent("Contents/Resources")
                let nested = resources.appendingPathComponent("codex-cli/CodexCLI.app/Contents/MacOS/codex")
                let script = resources.appendingPathComponent("codex-cli/bin/codex")
                let direct = resources.appendingPathComponent("codex")
                for path in [nested, script, direct] {
                    guard FileIdentity(path) != nil else {
                        if let onSkip, !Self.isMissing(path) { onSkip(path, .invalidExecutable) }
                        continue
                    }
                    let candidate = Candidate(executable: path, layout: path == script ? .wrapper : .native,
                        declaredVersion: nil, native: path == direct ? direct : nested,
                        wrapper: path == direct ? nil : script, application: app, bundle: bundle)
                    if path == nested { payloads.append(candidate) } else { result.append(candidate) }
                }
            }
        }
        return result + payloads
    }

    private static func isMissing(_ url: URL) -> Bool {
        var info = stat()
        return lstat(url.path, &info) != 0 && errno == ENOENT
    }

    private func claude(onSkip: SkipHandler?) throws -> [Candidate] {
        let base = home.resolvingSymlinksInPath()
        let root = base.appendingPathComponent("Library/Application Support/Claude")
        var result: [Candidate] = []
        for (layout, group) in [(Layout.fixed, "claude-code-fixed"), (.download, "claude-code")] {
            let children = try slotDirectories(root.appendingPathComponent(group), onSkip: onSkip)
            let slots = layout == .fixed ? children : try children.flatMap { try slotDirectories($0, onSkip: onSkip) }
            var candidates: [Candidate] = []
            for slot in slots {
                try Task.checkCancellation()
                let bundle = slot.appendingPathComponent("claude.app")
                let path = bundle.appendingPathComponent("Contents/MacOS/claude")
                guard FileIdentity(path) != nil else {
                    onSkip?(path, .invalidExecutable)
                    continue
                }
                guard let version = Self.version(bundle, onSkip: onSkip) else { continue }
                candidates.append(Candidate(executable: path, layout: layout, declaredVersion: version,
                    native: path, wrapper: nil, application: .claude, bundle: bundle))
            }
            result += candidates.sorted {
                let order = ($0.declaredVersion ?? "").compare($1.declaredVersion ?? "", options: .numeric)
                // Rust Path sorts component by component, including prefix ties like a and a-1.
                if order == .orderedSame {
                    return $0.executable.pathComponents.lexicographicallyPrecedes($1.executable.pathComponents) {
                        $0.utf8.lexicographicallyPrecedes($1.utf8)
                    }
                }
                return order == .orderedDescending
            }
        }
        return result
    }

    func slotDirectories(_ parent: URL, onSkip: SkipHandler? = nil) throws -> [URL] {
        try Task.checkCancellation()
        guard parent.resolvingSymlinksInPath().path == parent.path else {
            onSkip?(parent, .redirectedEntry)
            return []
        }
        // Keep the supplied root spelling (including Darwin's /var alias).
        // A missing URL resource key is not a reliable test for a symlink.
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: parent.path) else {
            if let onSkip, !Self.isMissing(parent) { onSkip(parent, .unreadableDirectory) }
            return []
        }
        return try Self.inspectSlots(in: parent, names: names, onSkip: onSkip)
    }

    static func inspectSlots(in parent: URL, names: [String], onSkip: SkipHandler?) throws -> [URL] {
        var result: [URL] = []
        var reportedUnreadable = false
        for name in names where !name.hasPrefix(".") {
            try Task.checkCancellation()
            // Do not follow a link to decide what kind of entry it points to.
            let child = parent.appendingPathComponent(name, isDirectory: false)
            var info = stat()
            guard lstat(child.path, &info) == 0 else {
                // A directory may allow listing names but deny search. Ignore vanished entries.
                if errno != ENOENT && !reportedUnreadable {
                    onSkip?(parent, .unreadableDirectory)
                    reportedUnreadable = true
                }
                continue
            }
            let kind = info.st_mode & mode_t(S_IFMT)
            if kind == mode_t(S_IFLNK) { onSkip?(child, .redirectedEntry) }
            if kind == mode_t(S_IFDIR) { result.append(parent.appendingPathComponent(name, isDirectory: true)) }
        }
        return result
    }

    static func version(_ bundle: URL, onSkip: SkipHandler? = nil) -> String? {
        guard let plist = readMetadata(bundle),
              let identifier = plist["CFBundleIdentifier"] as? String, !identifier.isEmpty else {
            onSkip?(bundle, .invalidMetadata)
            return nil
        }
        guard identifier == "com.anthropic.claude-code" else {
            onSkip?(bundle, .unexpectedBundleIdentifier)
            return nil
        }
        guard let version = plist["CFBundleShortVersionString"] as? String else {
            onSkip?(bundle, .invalidMetadata)
            return nil
        }
        let parts = version.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3, parts.allSatisfy({ UInt64($0).map(String.init) == String($0) }) else {
            onSkip?(bundle, .unsupportedVersion)
            return nil
        }
        return version
    }

    private static func readMetadata(_ bundle: URL) -> [String: Any]? {
        let url = bundle.appendingPathComponent("Contents/Info.plist")
        guard url.resolvingSymlinksInPath().path == url.path else { return nil }
        let fd = open(url.path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC)
        guard fd >= 0 else { return nil }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? file.close() }
        var info = stat()
        let limit = 256 * 1024
        guard fstat(fd, &info) == 0, info.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG),
              info.st_size <= limit, let data = try? file.read(upToCount: limit + 1), data.count <= limit
        else { return nil }
        return try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
    }
}

func background<T: Sendable>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
    try Task.checkCancellation()
    let worker = Task.detached(priority: Task.currentPriority, operation: work)
    return try await withTaskCancellationHandler {
        let value = try await worker.value
        try Task.checkCancellation()
        return value
    } onCancel: { worker.cancel() }
}

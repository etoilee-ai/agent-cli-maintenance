import Foundation
#if canImport(Darwin)
import Darwin
#else
import Glibc
#endif

public enum PreflightPolicy: Sendable {
    /// Check the protocol and provider capabilities before every operation (default).
    case always
    /// Reuse successful preflight checks for resolve on this client and its copies.
    /// Only use this with a trusted tool. Every resolve still runs the native command.
    case reuseForResolve
}

// Metadata detects ordinary replacement and in-place changes. It cannot authenticate a tool.
struct ToolIdentity: Equatable, Sendable {
    private let path: String
    private let device: dev_t
    private let inode: ino_t
    private let size: off_t
    private let modified, modifiedNanos, changed, changedNanos: Int

    init(_ url: URL) throws {
        guard url.isFileURL, url.path.hasPrefix("/") else { throw MaintenanceError.invalidRequest }
        var info = stat()
        guard stat(url.path, &info) == 0, info.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG) else {
            throw MaintenanceError.transport
        }
        path = url.resolvingSymlinksInPath().path
        device = info.st_dev
        inode = info.st_ino
        size = info.st_size
        #if canImport(Darwin)
        let m = info.st_mtimespec, c = info.st_ctimespec
        #else
        let m = info.st_mtim, c = info.st_ctim
        #endif
        modified = m.tv_sec
        modifiedNanos = m.tv_nsec
        changed = c.tv_sec
        changedNanos = c.tv_nsec
    }

    func validate(_ url: URL) throws {
        guard try ToolIdentity(url) == self else { throw MaintenanceError.transport }
    }
}

// A separate set of probes per observed tool keeps late completions out of a newer cache.
actor ResolvePreflight {
    private var identity: ToolIdentity?
    private var version = PreflightProbe<UInt32>()
    private var providers: [Provider: PreflightProbe<Capabilities>] = [:]

    func prepare(_ client: MaintenanceClient, for provider: Provider) async throws -> ToolIdentity {
        try Task.checkCancellation()
        let tool: ToolIdentity
        do {
            tool = try ToolIdentity(client.executable)
        } catch {
            identity = nil
            throw error
        }
        if identity != tool {
            identity = tool
            version = PreflightProbe()
            providers.removeAll()
        }
        let protocolCheck = version
        let providerCheck = providers[provider, default: PreflightProbe()]
        providers[provider] = providerCheck
        _ = try await providerCheck.value {
            let number = try await protocolCheck.value {
                let number = try await client.protocolVersion()
                try tool.validate(client.executable)
                return number
            }
            try tool.validate(client.executable)
            let caps = try await client.capabilities(provider, version: number)
            guard caps.operations.contains(.resolve) else { throw MaintenanceError.unsupported(.resolve) }
            try tool.validate(client.executable)
            return caps
        }
        try Task.checkCancellation()
        try tool.validate(client.executable)
        return tool
    }
}

// Coalesce concurrent requests. Each waiter owns its cancellation. Only the last one
// cancels the underlying operation, and it must wait for the native cleanup result.
actor PreflightProbe<Value: Sendable> {
    private final class Flight {
        var task: Task<Void, Never>?
        var waiters: [UUID: CheckedContinuation<Value, Error>] = [:]
    }

    private var cached: Value?
    private var current: Flight?
    var waiterCount: Int { current?.waiters.count ?? 0 }

    func value(_ load: @escaping @Sendable () async throws -> Value) async throws -> Value {
        try Task.checkCancellation()
        if let cached { return cached }
        let id = UUID()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                guard !Task.isCancelled else {
                    continuation.resume(throwing: CancellationError())
                    return
                }
                if let current {
                    current.waiters[id] = continuation
                    return
                }
                let flight = Flight()
                current = flight
                flight.waiters[id] = continuation
                flight.task = Task {
                    let result: Result<Value, Error>
                    do {
                        let value = try await load()
                        try Task.checkCancellation()
                        result = .success(value)
                    } catch {
                        result = .failure(error)
                    }
                    if current === flight {
                        current = nil
                        if case .success(let value) = result { cached = value }
                    }
                    for waiter in flight.waiters.values { waiter.resume(with: result) }
                }
            }
        } onCancel: {
            Task { await self.cancel(id) }
        }
    }

    private func cancel(_ id: UUID) {
        guard let current, let waiter = current.waiters[id] else { return }
        if waiterCount == 1 {
            self.current = nil
            current.task?.cancel()
        } else {
            current.waiters[id] = nil
            waiter.resume(throwing: CancellationError())
        }
    }
}

import Foundation
#if canImport(Darwin)
import Darwin
#else
import Glibc
#endif

public enum RecoveryPlan: Decodable, Sendable {
    case install(CliInstallPlan)
    case update(CliUpdatePlan)

    public init(from decoder: Decoder) throws {
        if let update = try? CliUpdatePlan(from: decoder) {
            self = .update(update)
        } else {
            self = .install(try CliInstallPlan(from: decoder))
        }
    }
}

public enum MaintenanceError: Error, Sendable {
    case invalidRequest
    /// This operation cannot enforce a saved launcher. Use check for guarded verification.
    case unsupportedRememberedLauncher(MaintenanceOperation)
    case incompatibleProtocol
    case unsupported(MaintenanceOperation)
    case native(ErrorResponse, json: Data)
    /// After a transport failure, establish the state of owned work before retrying.
    case transport
}

/// A valid verification result can survive an unmet requirement (exit 1).
public struct OperationResult<Value: Sendable>: Sendable {
    public let value: Value
    public let exitCode: Int32
    public let json: Data
    public var succeeded: Bool { exitCode == 0 }
}

/// Invoked off the main thread. Return promptly so the stderr reader can keep draining.
public typealias ProgressHandler = @Sendable (ProgressEvent) -> Void

// One socket pair per operation. Writing to a child that just exited must never
// signal the embedding app. Do not change the host's process-wide SIGPIPE policy.
private final class CancellationChannel: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false
    private var socket: Int32 = -1

    func cancel() {
        lock.lock()
        defer { lock.unlock() }
        guard !stopped else { return }
        stopped = true
        guard socket >= 0 else { return }
        #if canImport(Darwin)
        let flags: Int32 = 0
        #else
        let flags = Int32(MSG_NOSIGNAL)
        #endif
        let message = Array("cancel\n".utf8)
        message.withUnsafeBytes { bytes in
            var offset = 0
            while offset < bytes.count {
                let written = send(socket, bytes.baseAddress!.advanced(by: offset), bytes.count - offset, flags)
                if written < 0 && errno == EINTR { continue }
                guard written > 0 else { break }
                offset += written
            }
        }
    }

    func start(_ process: Process) throws {
        lock.lock()
        defer { lock.unlock() }
        guard !stopped else { throw CancellationError() }
        var fds: [Int32] = [-1, -1]
        #if canImport(Darwin)
        let kind = SOCK_STREAM
        #else
        let kind = Int32(SOCK_STREAM.rawValue)
        #endif
        guard socketpair(AF_UNIX, kind, 0, &fds) == 0 else { throw MaintenanceError.transport }
        socket = fds[0]
        let input = FileHandle(fileDescriptor: fds[1], closeOnDealloc: true)
        defer { try? input.close() }
        #if canImport(Darwin)
        var enabled: Int32 = 1
        guard setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &enabled,
                         socklen_t(MemoryLayout<Int32>.size)) == 0 else { throw MaintenanceError.transport }
        #endif
        process.standardInput = input
        do { try process.run() } catch { throw MaintenanceError.transport }
    }

    func finish() {
        lock.lock()
        defer { lock.unlock() }
        if socket >= 0 { _ = close(socket); socket = -1 }
    }
}

private func decoder() -> JSONDecoder {
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    return decoder
}

private func drain(_ stream: FileHandle, progress: ProgressHandler?) {
    var line = Data()
    var overflow = false
    let parser = decoder()
    while true {
        let chunk = stream.availableData
        if chunk.isEmpty { return }
        guard let progress else { continue }
        for byte in chunk {
            if byte == 10 {
                if !overflow, let event = try? parser.decode(ProgressEvent.self, from: line) {
                    progress(event)
                }
                line.removeAll(keepingCapacity: true)
                overflow = false
            } else if line.count < 65536 {
                line.append(byte)
            } else {
                overflow = true
            }
        }
    }
}

extension MaintenanceClient {
    func request<T: Decodable & Sendable>(
        _ type: T.Type, _ args: [String], progress: ProgressHandler? = nil
    ) async throws -> OperationResult<T> {
        try Task.checkCancellation()
        guard executable.isFileURL, executable.path.hasPrefix("/"),
              !args.contains(where: { $0 == "--cancel-stdin" || $0.utf8.contains(0) }),
              environment.allSatisfy({ !$0.key.contains("=") && !$0.key.utf8.contains(0) && !$0.value.utf8.contains(0) })
        else { throw MaintenanceError.invalidRequest }

        let channel = CancellationChannel()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                DispatchQueue.global(qos: .userInitiated).async {
                    continuation.resume(with: Result {
                        try invoke(type, args, channel: channel, progress: progress)
                    })
                }
            }
        } onCancel: {
            channel.cancel()
        }
    }

    // Never resume a cancelled caller while the native process is still
    // reporting cleanup. In particular, preserve shutdown/unconfirmed.
    private func invoke<T: Decodable & Sendable>(
        _ type: T.Type, _ args: [String], channel: CancellationChannel, progress: ProgressHandler?
    ) throws -> OperationResult<T> {
        let process = Process()
        let output = Pipe()
        let events = Pipe()
        process.executableURL = executable
        process.arguments = args + ["--cancel-stdin"]
        process.environment = environment
        process.standardOutput = output
        process.standardError = events
        defer { channel.finish() }
        try channel.start(process)

        let finished = DispatchGroup()
        DispatchQueue.global().async(group: finished) { drain(events.fileHandleForReading, progress: progress) }
        let limit = 1024 * 1024
        var data = Data()
        while true {
            let chunk = output.fileHandleForReading.availableData
            if chunk.isEmpty { break }
            if data.count <= limit {
                data.append(chunk)
                if data.count > limit { channel.cancel() }
            }
        }
        process.waitUntilExit()
        finished.wait()
        guard process.terminationReason == .exit, data.count <= limit else { throw MaintenanceError.transport }
        let code = process.terminationStatus
        let parser = decoder()
        if let error = try? parser.decode(ErrorResponse.self, from: data) {
            guard code == 1 else { throw MaintenanceError.transport }
            throw MaintenanceError.native(error, json: data)
        }
        let permitsFailure = ["update", "verify", "login"].contains(args.first ?? "")
        guard code == 0 || (code == 1 && permitsFailure),
              let value = try? parser.decode(type, from: data) else { throw MaintenanceError.transport }
        return OperationResult(value: value, exitCode: code, json: data)
    }
}

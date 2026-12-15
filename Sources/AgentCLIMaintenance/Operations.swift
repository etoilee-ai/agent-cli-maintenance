import Foundation

/// Keep this selection and the client's environment stable across planning and execution.
public struct Selection: Sendable {
    public let provider: Provider
    public let searchDirs: [String]
    public let rememberedLauncher: String?

    public init(_ provider: Provider, searchDirs: [String] = [], rememberedLauncher: String? = nil) {
        self.provider = provider
        self.searchDirs = searchDirs
        self.rememberedLauncher = rememberedLauncher
    }

    /// Restore an ordinary candidate through search order, without creating a custom override.
    public init(_ provider: Provider, candidate: Candidate, searchDirs: [String] = []) throws {
        guard let launcher = candidate.launch.executable,
              !candidate.requiresPin || candidate.searchDir == nil else { throw MaintenanceError.invalidRequest }
        self.init(provider, searchDirs: (candidate.searchDir.map { [$0] } ?? []) + searchDirs,
                  rememberedLauncher: launcher)
    }
}

public struct Requirements: Sendable {
    public var minimum: String?
    public var channelVersion: String?

    public init(minimum: String? = nil, channelVersion: String? = nil) {
        self.minimum = minimum
        self.channelVersion = channelVersion
    }
}

/// Native millisecond budgets, including a separate post-cancellation cleanup allowance.
public struct Timeouts: Sendable {
    public var total: UInt32?
    public var cleanup: UInt32?
    public var probe: UInt32?
    public var authentication: UInt32?
    public var install: UInt32?
    public var downloadStall: UInt32?
    public var update: UInt32?
    public var login: UInt32?

    public init(total: UInt32? = nil, cleanup: UInt32? = nil, probe: UInt32? = nil,
                authentication: UInt32? = nil, install: UInt32? = nil,
                downloadStall: UInt32? = nil, update: UInt32? = nil, login: UInt32? = nil) {
        self.total = total
        self.cleanup = cleanup
        self.probe = probe
        self.authentication = authentication
        self.install = install
        self.downloadStall = downloadStall
        self.update = update
        self.login = login
    }

    fileprivate func arguments(for op: MaintenanceOperation, probing: Bool) throws -> [String] {
        let limits: [(String, UInt32?, Bool)] = [
            ("total", total, true), ("cleanup", cleanup, ![.discover, .doctor].contains(op) || probing),
            ("probe", probe, probing || [.check, .inspect, .verify, .installPlan, .install, .update].contains(op)),
            ("authentication", authentication, [.check, .authStatus, .loginPlan, .login, .install].contains(op)),
            ("install", install, op == .install), ("download-stall", downloadStall, op == .install),
            ("update", update, op == .update), ("login", login, op == .login)
        ]
        var arguments = [String]()
        for (name, value, applicable) in limits {
            guard let value else { continue }
            guard applicable, value > 0 else { throw MaintenanceError.invalidRequest }
            arguments += ["--\(name)-timeout-ms", String(value)]
        }
        return arguments
    }
}

extension MaintenanceClient {
    private func run<T: Decodable & Sendable>(
        _ op: MaintenanceOperation, _ selection: Selection, probe: Bool = false,
        requirements: Requirements = .init(), expectedTarget: String? = nil,
        timeouts: Timeouts = .init(), progress: ProgressHandler? = nil
    ) async throws -> OperationResult<T> {
        var args = [op.rawValue, selection.provider.rawValue]
        if probe { args.append("--probe") }
        for dir in selection.searchDirs {
            guard dir.hasPrefix("/"), !dir.contains(":") else { throw MaintenanceError.invalidRequest }
            args += ["--search-dir", dir]
        }
        if let launcher = selection.rememberedLauncher {
            guard launcher.hasPrefix("/") else { throw MaintenanceError.invalidRequest }
            if op != .update {
                guard [.check, .resolve, .plan, .login, .authStatus, .loginPlan].contains(op)
                else { throw MaintenanceError.unsupportedRememberedLauncher(op) }
                args += ["--remembered-launcher", launcher]
            }
        }
        if let target = expectedTarget {
            guard !target.isEmpty else { throw MaintenanceError.invalidRequest }
            args += ["--expect-target", target]
        }
        if let minimum = requirements.minimum { args += ["--minimum", minimum] }
        if let channel = requirements.channelVersion { args += ["--channel-version", channel] }
        let budgets = try timeouts.arguments(for: op, probing: probe)
        if op == .resolve, let resolvePreflight {
            let tool = try await resolvePreflight.prepare(self, for: selection.provider)
            let result = try await request(T.self, args + budgets, progress: progress)
            try tool.validate(executable)
            return result
        }
        let caps = try await capabilities(selection.provider)
        let supported = op == .doctor ? caps.doctor == true : caps.operations.contains(op)
        guard supported, budgets.isEmpty || caps.nativeTimeouts == true,
              timeouts.downloadStall == nil || caps.downloadStallTimeout == true
        else { throw MaintenanceError.unsupported(op) }
        return try await request(T.self, args + budgets, progress: progress)
    }

    public func doctor(_ provider: Provider, searchDirs: [String] = [], probe: Bool = false,
                       timeouts: Timeouts = .init()) async throws -> OperationResult<DoctorReport> {
        try await run(.doctor, Selection(provider, searchDirs: searchDirs), probe: probe, timeouts: timeouts)
    }

    public func discover(_ provider: Provider, searchDirs: [String] = [], probe: Bool = false,
                         timeouts: Timeouts = .init()) async throws -> OperationResult<Discovery> {
        try await run(.discover, Selection(provider, searchDirs: searchDirs), probe: probe, timeouts: timeouts)
    }

    public func check(_ selection: Selection, requirements: Requirements = .init(),
                      timeouts: Timeouts = .init()) async throws -> OperationResult<Check> {
        try await run(.check, selection, requirements: requirements, timeouts: timeouts)
    }

    public func resolve(_ selection: Selection) async throws -> LaunchInfo {
        let result: OperationResult<LaunchInfo> = try await run(.resolve, selection)
        return result.value
    }

    public func inspect(_ selection: Selection, timeouts: Timeouts = .init()) async throws -> Inspection {
        let result: OperationResult<Inspection> = try await run(.inspect, selection, timeouts: timeouts)
        return result.value
    }

    public func verify(_ selection: Selection, requirements: Requirements = .init(),
                       timeouts: Timeouts = .init()) async throws -> OperationResult<Verification> {
        try await run(.verify, selection, requirements: requirements, timeouts: timeouts)
    }

    public func installPlan(_ selection: Selection, requirements: Requirements = .init(),
                            timeouts: Timeouts = .init()) async throws -> CliInstallPlan {
        let result: OperationResult<CliInstallPlan> = try await run(
            .installPlan, selection, requirements: requirements, timeouts: timeouts)
        return result.value
    }

    public func install(_ selection: Selection, requirements: Requirements = .init(),
                        timeouts: Timeouts = .init(), progress: ProgressHandler? = nil) async throws -> Install {
        let result: OperationResult<Install> = try await run(
            .install, selection, requirements: requirements, timeouts: timeouts, progress: progress)
        return result.value
    }

    public func updatePlan(_ selection: Selection) async throws -> UpdatePlan {
        let result: OperationResult<UpdatePlan> = try await run(.plan, selection)
        return result.value
    }

    /// Pass the fresh automatic plan the user approved. The native tool checks its key under lock.
    public func update(_ selection: Selection, plan: UpdatePlan, requirements: Requirements = .init(),
                       timeouts: Timeouts = .init(), progress: ProgressHandler? = nil) async throws -> OperationResult<Update> {
        guard plan.plan.automatic, let key = plan.targetKey, let launcher = plan.executable,
              selection.rememberedLauncher == nil || selection.rememberedLauncher == launcher
        else { throw MaintenanceError.invalidRequest }
        return try await run(.update, selection, requirements: requirements, expectedTarget: key,
                             timeouts: timeouts, progress: progress)
    }

    public func loginPlan(_ selection: Selection, timeouts: Timeouts = .init()) async throws -> LoginPlan {
        let result: OperationResult<LoginPlan> = try await run(.loginPlan, selection, timeouts: timeouts)
        guard result.value.provider == selection.provider.rawValue else { throw MaintenanceError.transport }
        return result.value
    }

    public func authStatus(_ selection: Selection, expectedTarget: String? = nil,
                           timeouts: Timeouts = .init()) async throws -> Authentication {
        let result: OperationResult<Authentication> = try await run(
            .authStatus, selection, expectedTarget: expectedTarget, timeouts: timeouts)
        return result.value
    }

    public func login(_ selection: Selection, timeouts: Timeouts = .init()) async throws -> OperationResult<Authentication> {
        try await run(.login, selection, timeouts: timeouts)
    }
}

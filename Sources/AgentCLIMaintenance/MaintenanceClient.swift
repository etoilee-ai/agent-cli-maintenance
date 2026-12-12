import Foundation

public enum Provider: String, Sendable {
    case codex
    case claudeCode = "claude-code"
}

public struct MaintenanceClient: Sendable {
    let executable: URL
    let environment: [String: String]
    let resolvePreflight: ResolvePreflight?

    /// Supply a trusted, bundled JSON executable and a consistent host environment.
    public init(executable: URL, environment: [String: String] = ProcessInfo.processInfo.environment) {
        self.init(executable: executable, environment: environment, preflightPolicy: .always)
    }

    public init(executable: URL, environment: [String: String] = ProcessInfo.processInfo.environment,
                preflightPolicy: PreflightPolicy) {
        resolvePreflight = preflightPolicy == .reuseForResolve ? ResolvePreflight() : nil
        self.executable = executable
        self.environment = environment
    }

    public func capabilities(_ provider: Provider) async throws -> Capabilities {
        let version = try await protocolVersion()
        return try await capabilities(provider, version: version)
    }

    func protocolVersion() async throws -> UInt32 {
        struct Version: Decodable { let protocolVersion: UInt32 }
        let version = try await request(Version.self, ["--version"]).value
        guard version.protocolVersion == 2 else { throw MaintenanceError.incompatibleProtocol }
        return version.protocolVersion
    }

    func capabilities(_ provider: Provider, version: UInt32) async throws -> Capabilities {
        let caps = try await request(Capabilities.self, ["capabilities", provider.rawValue]).value
        guard caps.protocolVersion == version else { throw MaintenanceError.incompatibleProtocol }
        return caps
    }
}

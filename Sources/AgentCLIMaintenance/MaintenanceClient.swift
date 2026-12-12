import Foundation

public enum Provider: String, Sendable {
    case codex
    case claudeCode = "claude-code"
}

public struct MaintenanceClient: Sendable {
    let executable: URL
    let environment: [String: String]

    /// Supply a trusted, bundled JSON executable and a consistent host environment.
    public init(executable: URL, environment: [String: String] = ProcessInfo.processInfo.environment) {
        self.executable = executable
        self.environment = environment
    }

    public func capabilities(_ provider: Provider) async throws -> Capabilities {
        struct Version: Decodable { let protocolVersion: UInt32 }
        let version = try await request(Version.self, ["--version"]).value
        guard version.protocolVersion == 2 else { throw MaintenanceError.incompatibleProtocol }
        let caps = try await request(Capabilities.self, ["capabilities", provider.rawValue]).value
        guard caps.protocolVersion == version.protocolVersion else { throw MaintenanceError.incompatibleProtocol }
        return caps
    }
}

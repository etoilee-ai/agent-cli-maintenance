import AgentCLIMaintenance
import Foundation
import Testing

// tests/swift_demo.py extracts the tool and provides a disposable fixture only.
private let fixtureHome = ProcessInfo.processInfo.environment["MAINTENANCE_SWIFT_TEST_HOME"]

@Test(.enabled(if: fixtureHome != nil))
func packagedTool() async throws {
    let home = try #require(fixtureHome)
    let bin = home + "/.local/bin"
    let launcher = bin + "/codex"
    let client = MaintenanceClient(
        executable: URL(fileURLWithPath: home + "/Bundled tool"),
        environment: ["HOME": home, "PATH": bin, "AGENT_CLI_CODEX_PATH": launcher,
                      "MAINTENANCE_FIXTURE_AGENT": "codex"])
    let selection = Selection(.codex)
    let launch = try await client.resolve(selection)
    #expect(launch.executable == launcher)
    let inventory = try await client.discover(.codex, searchDirs: [bin])
    let candidate = try #require(inventory.value.candidates.first)
    let chosen = try Selection(.codex, candidate: candidate, searchDirs: [bin])
    let saved = try #require(chosen.rememberedLauncher)
    let restored = Selection(.codex, searchDirs: chosen.searchDirs, rememberedLauncher: saved)
    let checked = try await client.check(restored, requirements: .init(minimum: "99.0.0"))
    #expect(checked.value.launch.executable == launcher)
    #expect(checked.value.verification?.meetsMinimum == false)
    #expect(checked.value.action == .update)
    let inspection = try await client.inspect(selection)
    let verification = try await client.verify(selection, requirements: .init(minimum: "99.0.0"))
    #expect(!verification.succeeded)
    #expect(verification.value.installation.version == inspection.version)
    let plan = try await client.installPlan(selection)
    // The explicit override and Ready precondition prevent a network install.
    try #require(plan.action == .ready && plan.location == launcher)
    let caps = try await client.capabilities(.codex)
    #if os(macOS)
    try #require(caps.operations.contains(.install))
    #endif
    if caps.operations.contains(.install) {
        let (events, sink) = AsyncStream<ProgressEvent>.makeStream()
        let result = try await client.install(selection, timeouts: .init(total: 15000)) { sink.yield($0) }
        sink.finish()
        let steps = await events.reduce(into: [InstallStep?]()) { $0.append($1.step) }
        #expect(steps == [.verifyInstallation, .checkAuthentication])
        #expect(result.after.installation.executable == launcher)
        #expect(result.authentication == .required)
    }
}

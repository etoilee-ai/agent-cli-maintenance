import AgentCLIDiscovery
@testable import AgentCLIMaintenance
import Foundation
import Testing

private enum BenchmarkFailure: Error { case empty, changed, unverified, helper }

private func measure(_ label: String, _ run: () async throws -> Void) async throws {
    var samples: [UInt64] = []
    for _ in 0...20 {
        let start = DispatchTime.now().uptimeNanoseconds
        try await run()
        samples.append((DispatchTime.now().uptimeNanoseconds - start) / 1000)
    }
    let first = samples.removeFirst()
    samples.sort()
    print("\(label) us first=\(first) warm=20 min=\(samples[0]) p50=\(samples[9]) p95=\(samples[18]) max=\(samples[19])")
}

private let benchmarkHome = ProcessInfo.processInfo.environment["CLAUDE_DESKTOP_BENCHMARK_HOME"]

// Explicit local opt-in only. Never include personal filenames or helper output in diagnostics.
@Test(.enabled(if: benchmarkHome?.hasPrefix("/") == true))
func localClaudeDesktopBenchmark() async throws {
    guard let benchmarkHome else { return }
    let discovery = DesktopDiscovery(home: URL(fileURLWithPath: benchmarkHome))
    let slots = try await discovery.discover(.claudeCode)
    guard !slots.isEmpty else { throw BenchmarkFailure.empty }
    let expected = slots.map(\.executable)
    print("Claude Desktop candidates=\(slots.count)")
    func inventory() async throws -> [DesktopDiscovery.Candidate] {
        let rows = try await discovery.discover(.claudeCode)
        guard rows.map(\.executable) == expected else { throw BenchmarkFailure.changed }
        return rows
    }
    func verify(_ item: DesktopDiscovery.Candidate) async throws {
        guard let evidence = try await DesktopDiscovery.verifyNative(item),
              evidence.managedBy == .claude, evidence.isCurrent else { throw BenchmarkFailure.unverified }
    }
    try await measure("Swift inventory") { _ = try await inventory() }
    try await measure("Swift inventory + first") { try await verify(inventory()[0]) }
    try await measure("Swift inventory + all") {
        for item in try await inventory() { try await verify(item) }
    }
    for (index, item) in slots.enumerated() {
        try await measure("Swift verification #\(index + 1) \(item.layout.rawValue)") { try await verify(item) }
    }

    guard let tool = ProcessInfo.processInfo.environment["CLAUDE_DESKTOP_BENCHMARK_TOOL"] else { return }
    guard tool.hasPrefix("/") else { throw BenchmarkFailure.helper }
    let client = MaintenanceClient(executable: URL(fileURLWithPath: tool),
                                   environment: ["HOME": benchmarkHome, "PATH": "/usr/bin:/bin"])
    func check(_ value: Discovery) throws {
        let verified = value.candidates.filter {
            $0.desktop?.claudeDesktop?.publisher == .anthropic && $0.desktop?.maintenance == .parentApplication &&
            $0.probe.status == .notRequested
        }
        guard Set(verified.compactMap { $0.launch.resolved }) == Set(expected.map { $0.resolvingSymlinksInPath().path })
        else { throw BenchmarkFailure.unverified }
    }
    do {
        try await measure("Helper + Swift transport") {
            try check(await client.request(Discovery.self, ["discover", "claude-code"]).value)
        }
        try await measure("SDK discover") { try check(await client.discover(.claudeCode).value) }
    } catch is CancellationError {
        throw CancellationError()
    } catch {
        throw BenchmarkFailure.helper
    }
}

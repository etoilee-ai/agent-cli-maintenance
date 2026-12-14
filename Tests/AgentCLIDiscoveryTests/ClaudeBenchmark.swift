import AgentCLIDiscovery
@testable import AgentCLIMaintenance
import Foundation
import Testing

private enum BenchmarkFailure: Error { case empty, changed, unverified, helper }

private func measure<T>(_ label: String, validate: (T) throws -> Void,
                        run: () async throws -> T) async throws {
    var samples: [UInt64] = []
    for _ in 0...20 {
        let start = DispatchTime.now().uptimeNanoseconds
        let value = try await run()
        let elapsed = DispatchTime.now().uptimeNanoseconds - start
        try validate(value)
        samples.append(elapsed / 1000)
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
    func inventory(_ rows: [DesktopDiscovery.Candidate]) throws {
        guard rows.map(\.executable) == expected,
              rows.map(\.declaredVersion) == slots.map(\.declaredVersion)
        else { throw BenchmarkFailure.changed }
    }
    func verified(_ evidence: DesktopDiscovery.Verified?) throws {
        guard let evidence, evidence.managedBy == .claude, evidence.isCurrent
        else { throw BenchmarkFailure.unverified }
    }
    try await measure("Swift inventory", validate: inventory) { try await discovery.discover(.claudeCode) }
    for all in [false, true] {
        let label = all ? "Swift inventory + all" : "Swift inventory + first"
        try await measure(label, validate: { (sample: ([DesktopDiscovery.Candidate], [DesktopDiscovery.Verified?])) in
            try inventory(sample.0)
            for item in sample.1 { try verified(item) }
        }) {
            let rows = try await discovery.discover(.claudeCode)
            var results: [DesktopDiscovery.Verified?] = []
            for row in rows.prefix(all ? rows.count : 1) {
                results.append(try await DesktopDiscovery.verifyNative(row))
            }
            return (rows, results)
        }
    }
    for (index, item) in slots.enumerated() {
        try await measure("Swift verification #\(index + 1) \(item.layout.rawValue)", validate: verified) {
            try await DesktopDiscovery.verifyNative(item)
        }
    }

    guard let tool = ProcessInfo.processInfo.environment["CLAUDE_DESKTOP_BENCHMARK_TOOL"] else { return }
    guard tool.hasPrefix("/") else { throw BenchmarkFailure.helper }
    let client = MaintenanceClient(executable: URL(fileURLWithPath: tool),
                                   environment: ["HOME": benchmarkHome, "PATH": "/usr/bin:/bin"])
    let paths = Set(expected.map { $0.resolvingSymlinksInPath().path })
    // Rust excludes roots that cannot be represented in a Unix search path.
    guard !paths.contains(where: { $0.contains(":") }) else {
        print("Skipping helper comparisons because a slot path contains the PATH separator.")
        return
    }
    func check(_ value: Discovery) throws {
        let verified = value.candidates.filter {
            $0.desktop?.claudeDesktop?.publisher == .anthropic && $0.desktop?.maintenance == .parentApplication &&
            $0.probe.status == .notRequested
        }
        guard Set(verified.compactMap(\.launch.resolved).map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path }) == paths
        else { throw BenchmarkFailure.unverified }
    }
    do {
        try await measure("Helper + Swift transport", validate: check) {
            try await client.request(Discovery.self, ["discover", "claude-code"]).value
        }
        try await measure("SDK discover", validate: check) { try await client.discover(.claudeCode).value }
    } catch let failure as BenchmarkFailure {
        throw failure
    } catch is CancellationError {
        throw CancellationError()
    } catch {
        throw BenchmarkFailure.helper
    }
}

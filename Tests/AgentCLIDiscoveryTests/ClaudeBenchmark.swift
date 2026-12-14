@testable import AgentCLIDiscovery
@testable import AgentCLIMaintenance
import Foundation
import Testing

private enum BenchmarkFailure: Error { case empty, changed, unverified, helper, sampleCount, missingTiming }

private func warmCount(_ input: String?) throws -> Int {
    guard let input else { return 20 }
    guard let count = Int(input), (1...1000).contains(count) else { throw BenchmarkFailure.sampleCount }
    return count
}

// Zero-based nearest rank among warm samples only.
private func rank(_ percentile: Int, _ count: Int) -> Int { (percentile * count - 1) / 100 }

@Test func benchmarkSampleBoundsAndRanks() throws {
    #expect(try warmCount(nil) == 20)
    #expect(try warmCount("1000") == 1000)
    for invalid in ["", "0", "-1", "1001", "x"] {
        #expect(throws: BenchmarkFailure.self) { try warmCount(invalid) }
    }
    #expect(rank(95, 1) == 0)
    #expect(rank(50, 20) == 9)
    #expect(rank(95, 20) == 18)
    #expect(rank(95, 21) == 19)
}

private struct Sample {
    let elapsed: UInt64
    let timing: VerificationTiming?
}

private func measure<T>(_ label: String, warm: Int, timing: (T) -> VerificationTiming? = { _ in nil },
                        validate: (T) throws -> Void, run: () async throws -> T) async throws {
    var samples: [Sample] = []
    for _ in 0...warm {
        let start = DispatchTime.now().uptimeNanoseconds
        let value = try await run()
        let elapsed = DispatchTime.now().uptimeNanoseconds - start
        try validate(value)
        samples.append(Sample(elapsed: elapsed, timing: timing(value)))
    }
    let first = samples.removeFirst()
    samples.sort { $0.elapsed < $1.elapsed }
    let median = rank(50, warm)
    let tail = rank(95, warm)
    func summary(_ name: String, _ initial: UInt64, _ sorted: [UInt64]) {
        print("\(name) us first=\(initial / 1000) warm=\(warm) min=\(sorted[0] / 1000) "
              + "p50=\(sorted[median] / 1000) p95=\(sorted[tail] / 1000) max=\(sorted[warm - 1] / 1000)")
    }
    summary(label, first.elapsed, samples.map(\.elapsed))
    guard let initial = first.timing else { return }
    let timings = samples.compactMap(\.timing)
    guard timings.count == warm else { throw BenchmarkFailure.missingTiming }
    print("\(label) validityCalls first=\(initial.validityCalls) warmTotal=\(timings.map(\.validityCalls).reduce(0, +))")
    for phase in VerificationTiming.Phase.allCases {
        guard let value = initial.nanoseconds[phase] else { continue }
        let durations = timings.compactMap { $0.nanoseconds[phase] }
        guard durations.count == warm else { throw BenchmarkFailure.missingTiming }
        summary("\(label) \(phase.rawValue)", value, durations.sorted())
    }
    // Keep the stages of the same slow call together. Marginal p95s cannot be added.
    for (name, index) in [("p95", tail), ("max", warm - 1)] {
        let detail = VerificationTiming.Phase.allCases.compactMap { phase in
            timings[index].nanoseconds[phase].map { "\(phase.rawValue)=\($0 / 1000)" }
        }
        print("\(label) \(name) sample us total=\(samples[index].elapsed / 1000) "
              + "validityCalls=\(timings[index].validityCalls) " + detail.joined(separator: " "))
    }
}

private let benchmarkHome = ProcessInfo.processInfo.environment["CLAUDE_DESKTOP_BENCHMARK_HOME"]

// Explicit local opt-in only. Never include personal filenames or helper output in diagnostics.
@Test(.enabled(if: benchmarkHome?.hasPrefix("/") == true))
func localClaudeDesktopBenchmark() async throws {
    guard let benchmarkHome else { return }
    let warm = try warmCount(ProcessInfo.processInfo.environment["CLAUDE_DESKTOP_BENCHMARK_SAMPLES"])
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
    try await measure("Swift inventory", warm: warm, validate: inventory) { try await discovery.discover(.claudeCode) }
    for all in [false, true] {
        let label = all ? "Swift inventory + all" : "Swift inventory + first"
        try await measure(label, warm: warm, validate: { (sample: ([DesktopDiscovery.Candidate], [DesktopDiscovery.Verified?])) in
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
        let label = "Swift verification #\(index + 1) \(item.layout.rawValue)"
        try await measure(label, warm: warm, timing: { $0.timing }, validate: { (sample: DesktopDiscovery.Sample) in
            try verified(sample.result.verified)
            guard sample.timing != nil else { throw BenchmarkFailure.missingTiming }
        }) {
            try await DesktopDiscovery.runVerification(item, timed: true)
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
        try await measure("Helper + Swift transport", warm: warm, validate: check) {
            try await client.request(Discovery.self, ["discover", "claude-code"]).value
        }
        try await measure("SDK discover", warm: warm, validate: check) { try await client.discover(.claudeCode).value }
    } catch let failure as BenchmarkFailure {
        throw failure
    } catch is CancellationError {
        throw CancellationError()
    } catch {
        throw BenchmarkFailure.helper
    }
}

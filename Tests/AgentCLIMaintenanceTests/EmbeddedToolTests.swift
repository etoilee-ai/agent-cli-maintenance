import Foundation
import Testing
@testable import AgentCLIMaintenance

private let embedded = ProcessInfo.processInfo.environment["MAINTENANCE_EMBEDDED_TOOL"]

// Timings are diagnostic only. Compare identical guarded requests in alternating order.
// The direct transport is a lower bound, not a public way to bypass capability checks.
@Test(.enabled(if: embedded != nil))
func embeddedToolResolution() async throws {
    let tool = try #require(embedded)
    let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: home) }
    let path = home.appendingPathComponent("codex").path
    try Data("#!/bin/sh\nexit 1\n".utf8).write(to: URL(fileURLWithPath: path))
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: path)
    let client = MaintenanceClient(executable: URL(fileURLWithPath: tool),
                                   environment: ["PATH": home.path, "HOME": home.path])
    let saved = Selection(.codex, rememberedLauncher: path)
    let args = ["resolve", "codex", "--remembered-launcher", path]
    let initial = try await client.resolve(saved)
    try #require(initial.executable == path && initial.problem == nil)
    var full = [UInt64]()
    var direct = [UInt64]()
    for i in 0..<40 {
        for preflight in (i.isMultiple(of: 2) ? [true, false] : [false, true]) {
            let start = DispatchTime.now().uptimeNanoseconds
            let launch: LaunchInfo
            if preflight {
                launch = try await client.resolve(saved)
                full.append(DispatchTime.now().uptimeNanoseconds - start)
            } else {
                launch = try await client.request(LaunchInfo.self, args).value
                direct.append(DispatchTime.now().uptimeNanoseconds - start)
            }
            try #require(launch.executable == path && launch.problem == nil)
        }
    }
    for (label, values) in [("SDK", full.sorted()), ("transport", direct.sorted())] {
        print("Embedded resolve \(label) n=40 p50=\(values[19] / 1000)us p95=\(values[37] / 1000)us")
    }
}

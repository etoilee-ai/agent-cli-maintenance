import Foundation
import Testing
import AgentCLIMaintenance

private let embedded = ProcessInfo.processInfo.environment["MAINTENANCE_EMBEDDED_TOOL"]

// Timings are diagnostic only. Compare identical guarded requests in alternating order.
// Warm both public policies before sampling. Every sample still invokes native resolve.
@Test(.enabled(if: embedded != nil))
func embeddedToolResolution() async throws {
    let tool = try #require(embedded)
    let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: home) }
    let path = home.appendingPathComponent("codex").path
    try Data("#!/bin/sh\nexit 1\n".utf8).write(to: URL(fileURLWithPath: path))
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: path)
    let url = URL(fileURLWithPath: tool)
    let environment = ["PATH": home.path, "HOME": home.path]
    let always = MaintenanceClient(executable: url, environment: environment)
    let reuse = MaintenanceClient(executable: url, environment: environment, preflightPolicy: .reuseForResolve)
    let saved = Selection(.codex, rememberedLauncher: path)
    for client in [always, reuse] {
        let initial = try await client.resolve(saved)
        try #require(initial.executable == path && initial.problem == nil)
    }
    let clients = [always, reuse]
    let labels = ["always", "reuseForResolve"]
    var samples = [[UInt64](), [UInt64]()]
    for i in 0..<40 {
        for index in [i % 2, 1 - i % 2] {
            let start = DispatchTime.now().uptimeNanoseconds
            let launch = try await clients[index].resolve(saved)
            samples[index].append(DispatchTime.now().uptimeNanoseconds - start)
            try #require(launch.executable == path && launch.problem == nil)
        }
    }
    for (label, group) in zip(labels, samples) {
        let values = group.sorted()
        print("Embedded resolve \(label) n=40 p50=\(values[19] / 1000)us p95=\(values[37] / 1000)us")
    }

    // A warm preflight must still detect shadowing and disappearance.
    let other = home.appendingPathComponent("other")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
    let alternate = other.appendingPathComponent("codex").path
    try FileManager.default.copyItem(atPath: path, toPath: alternate)
    let shadowed = Selection(.codex, searchDirs: [other.path], rememberedLauncher: path)
    for reason in [LauncherChangeReason.mismatch, .missing] {
        if reason == .missing { try FileManager.default.removeItem(atPath: path) }
        do {
            _ = try await reuse.resolve(shadowed)
            Issue.record("Accepted a different launcher")
        } catch let MaintenanceError.native(error, _) {
            #expect(error.error == .targetChanged)
            #expect(error.launcherChange?.reason == reason)
            #expect(error.launcherChange?.selected == alternate)
        }
    }
}

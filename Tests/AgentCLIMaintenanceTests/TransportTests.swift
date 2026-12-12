import Foundation
import Testing
@testable import AgentCLIMaintenance

func withTool(_ script: String, test: (MaintenanceClient) async throws -> Void) async throws {
    let tool = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try Data(("#!/bin/sh\nset -eu\n" + script + "\n").utf8).write(to: tool)
    defer { try? FileManager.default.removeItem(at: tool) }
    try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: tool.path)
    try await test(MaintenanceClient(executable: tool))
}

@Test func preflight() async throws {
    try await withTool("""
        case "$*" in
          '--version --cancel-stdin') echo '{"protocol_version":2}' ;;
          'capabilities codex --cancel-stdin')
            echo '{"protocol_version":2,"provider":"Codex","operations":["login-plan","future"],"interactive_login":false,"bundled":true,"os":"macos","arch":"aarch64"}' ;;
          *) exit 2 ;;
        esac
        """) { client in
        let caps = try await client.capabilities(.codex)
        #expect(caps.operations == [.loginPlan, .init(rawValue: "future")])
        #expect(caps.nativeTimeouts == nil)
    }
    try await withTool("echo '{\"protocol_version\":3}'") { client in
        do {
            _ = try await client.capabilities(.codex)
            Issue.record("Expected version rejection")
        } catch MaintenanceError.incompatibleProtocol {}
    }
}

@Test func drainsAndPreservesResults() async throws {
    try await withTool("""
        head -c 160000 /dev/zero >&2
        echo >&2
        echo '{"phase":"downloading","bootstrap_bytes":32}' >&2
        echo '{"phase":"verify"}'
        exit 1
        """) { client in
        let (events, source) = AsyncStream<ProgressEvent>.makeStream()
        let result = try await client.request(ProgressEvent.self, ["verify"]) { source.yield($0) }
        source.finish()
        let received = await events.reduce(into: []) { $0.append($1.bootstrapBytes) }
        #expect(received == [32])
        #expect(result.value.phase == .verify)
        #expect(result.exitCode == 1)
        #expect(!result.succeeded)
        #expect(!result.json.isEmpty)
    }
}

@Test func cancellationWaitsForNativeCleanup() async throws {
    try await withTool("""
        echo '{"phase":"installing"}' >&2
        read -r line
        test "$line" = cancel
        echo '{"error":"shutdown","reason":"unconfirmed","category":"environment","stage":"install","detail":"cleanup"}'
        exit 1
        """) { client in
        let (events, source) = AsyncStream<ProgressEvent>.makeStream()
        let task = Task {
            defer { source.finish() }
            return try await client.request(ProgressEvent.self, ["install"]) { source.yield($0) }
        }
        for await event in events where event.phase == .installing { task.cancel() }
        do {
            _ = try await task.value
            Issue.record("Expected cleanup error")
        } catch let MaintenanceError.native(error, json) {
            #expect(error.error == .shutdown)
            #expect(error.reason == .unconfirmed)
            #expect(!json.isEmpty)
        }
    }
}

@Test func rejectsInvalidTransport() async throws {
    for script in ["echo invalid", "echo '{\"phase\":\"verify\"}'; exit 1", "head -c 1100000 /dev/zero"] {
        try await withTool(script) { client in
            do {
                _ = try await client.request(ProgressEvent.self, ["check"])
                Issue.record("Expected transport failure")
            } catch MaintenanceError.transport {}
        }
    }
}

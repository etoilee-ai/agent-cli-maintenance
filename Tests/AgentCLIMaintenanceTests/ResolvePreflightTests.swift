import Foundation
import Testing
@testable import AgentCLIMaintenance

private let script = #"""
#!/bin/bash
set -eu
echo "$*" >> "$ROOT/log"
if [[ -e "$ROOT/cancel" && $1 == --version ]]; then
    touch "$ROOT/started"
    read -r -t 15 line
    test "$line" = cancel
    echo '{"error":"shutdown","reason":"unconfirmed","category":"environment","detail":"cleanup"}'
    exit 1
fi
if [[ -e "$ROOT/hold-$1" ]]; then
    touch "$ROOT/started"
    until [[ -e "$ROOT/release" ]]; do
        (( SECONDS < 15 )) || exit 2
        sleep 0.01
    done
fi
case "$1" in
    --version) echo '{"protocol_version":2}' ;;
    capabilities)
        ops='"resolve","inspect"'
        if [[ -e "$ROOT/unsupported" ]]; then ops='"inspect"'; fi
        echo '{"protocol_version":2,"provider":"'"$2"'","operations":['"$ops"'],"interactive_login":false,"bundled":true,"os":"macos","arch":"aarch64"}' ;;
    resolve) echo '{"executable":"/bin/tool","path_prepend":[]}' ;;
    inspect) echo '{"executable":"/bin/tool","resolved":"/bin/tool","version":"1.2.3"}' ;;
    *) exit 2 ;;
esac
"""#

private struct Fixture: Sendable {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    var tool: URL { root.appendingPathComponent("helper") }
    var environment: [String: String] { ["ROOT": root.path, "PATH": "/bin:/usr/bin"] }

    init() throws {
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try replace(with: script)
    }

    func replace(with body: String) throws {
        try Data(body.utf8).write(to: tool, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: tool.path)
    }

    func client() -> MaintenanceClient {
        MaintenanceClient(executable: tool, environment: environment, preflightPolicy: .reuseForResolve)
    }

    func mark(_ name: String) throws { try Data().write(to: root.appendingPathComponent(name)) }

    func waitForStart() async throws {
        let deadline = ContinuousClock.now + .seconds(10)
        while !FileManager.default.fileExists(atPath: root.appendingPathComponent("started").path) {
            try #require(ContinuousClock.now < deadline)
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    func calls() throws -> [String] {
        try String(contentsOf: root.appendingPathComponent("log"), encoding: .utf8)
            .components(separatedBy: " --cancel-stdin\n").filter { !$0.isEmpty }
    }
}

private let codex = Selection(.codex)
private let cold = ["--version", "capabilities codex", "resolve codex"]

@Test func reuseIsOptInAndLimitedToResolveOnOneClient() async throws {
    let f = try Fixture()
    defer { try? FileManager.default.removeItem(at: f.root) }
    let original = MaintenanceClient(executable: f.tool, environment: f.environment)
    for _ in 0..<2 { _ = try await original.resolve(codex) }
    #expect(try f.calls() == cold + cold)

    let client = f.client()
    _ = try await client.resolve(codex)
    let copy = client
    _ = try await copy.resolve(Selection(.codex, searchDirs: ["/other"], rememberedLauncher: "/other/codex"))
    _ = try await client.resolve(Selection(.claudeCode))
    _ = try await client.resolve(codex)
    _ = try await client.capabilities(.codex)
    _ = try await client.inspect(codex)
    _ = try await f.client().resolve(codex)
    let additional = [
        "resolve codex --search-dir /other --remembered-launcher /other/codex",
        "capabilities claude-code", "resolve claude-code", "resolve codex",
        "--version", "capabilities codex", "--version", "capabilities codex", "inspect codex"
    ]
    let actual = try f.calls()
    let expected = [cold, cold, cold, additional, cold].flatMap { $0 }
    #expect(actual == expected)
}

@Test func replacementAndFailedChecksNeverAuthorizeResolve() async throws {
    let f = try Fixture()
    defer { try? FileManager.default.removeItem(at: f.root) }
    let client = f.client()
    _ = try await client.resolve(codex)
    try f.replace(with: "#!/bin/sh\necho --version >> \"$ROOT/attempts\"\necho '{\"protocol_version\":99}'\n")
    for _ in 0..<2 {
        do {
            _ = try await client.resolve(codex)
            Issue.record("Replaced tool accepted")
        } catch MaintenanceError.incompatibleProtocol {}
    }
    let attempts = try String(contentsOf: f.root.appendingPathComponent("attempts"), encoding: .utf8)
    #expect(attempts == "--version\n--version\n")
    try f.replace(with: script)
    try f.mark("unsupported")
    do {
        _ = try await client.resolve(codex)
        Issue.record("Unsupported resolve accepted")
    } catch MaintenanceError.unsupported(.resolve) {}
    try FileManager.default.removeItem(at: f.root.appendingPathComponent("unsupported"))
    _ = try await client.resolve(codex)
    let actual = try f.calls()
    #expect(actual == cold + ["--version", "capabilities codex", "capabilities codex", "resolve codex"])
}

@Test func concurrentResolutionsShareOnlyThePreflight() async throws {
    let f = try Fixture()
    defer { try? FileManager.default.removeItem(at: f.root) }
    let client = f.client()
    try await withThrowingTaskGroup(of: Void.self) { group in
        for i in 0..<12 {
            group.addTask {
                _ = try await client.resolve(Selection(i.isMultiple(of: 2) ? .codex : .claudeCode))
            }
        }
        try await group.waitForAll()
    }
    let calls = try f.calls()
    #expect(calls.filter { $0 == "--version" }.count == 1)
    for provider in ["codex", "claude-code"] {
        #expect(calls.filter { $0 == "capabilities " + provider }.count == 1)
        #expect(calls.filter { $0 == "resolve " + provider }.count == 6)
    }
}

@Test func cancellingFirstWaiterLeavesSharedWorkRunning() async throws {
    let f = try Fixture()
    defer { try? FileManager.default.removeItem(at: f.root) }
    try f.mark("hold-capabilities")
    let client = f.client()
    let probe = PreflightProbe<Capabilities>()
    let first = Task { try await probe.value { try await client.capabilities(.codex) } }
    try await f.waitForStart()
    let second = Task { try await probe.value { try await client.capabilities(.codex) } }
    let deadline = ContinuousClock.now + .seconds(10)
    while await probe.waiterCount < 2 {
        try #require(ContinuousClock.now < deadline)
        try await Task.sleep(for: .milliseconds(10))
    }
    first.cancel()
    do {
        _ = try await first.value
        Issue.record("Expected cancellation")
    } catch is CancellationError {}
    try f.mark("release")
    let caps = try await second.value
    #expect(caps.operations.contains(.resolve))
    #expect(try f.calls() == ["--version", "capabilities codex"])
}

@Test func lastWaiterPreservesCleanupFailureAndDoesNotSeedCache() async throws {
    let f = try Fixture()
    defer { try? FileManager.default.removeItem(at: f.root) }
    try f.mark("cancel")
    let client = f.client()
    let task = Task { try await client.resolve(codex) }
    try await f.waitForStart()
    task.cancel()
    do {
        _ = try await task.value
        Issue.record("Expected cleanup error")
    } catch let MaintenanceError.native(error, _) {
        #expect(error.reason == .unconfirmed)
    }
    try FileManager.default.removeItem(at: f.root.appendingPathComponent("cancel"))
    _ = try await client.resolve(codex)
    #expect(try f.calls() == ["--version"] + cold)
}

@Test(arguments: ["capabilities", "resolve"])
func helperChangeDuringRequestDiscardsResult(stage: String) async throws {
    let f = try Fixture()
    defer { try? FileManager.default.removeItem(at: f.root) }
    try f.mark("hold-" + stage)
    let client = f.client()
    let pending = Task { try await client.resolve(codex) }
    try await f.waitForStart()
    try f.replace(with: script)
    try f.mark("release")
    do {
        _ = try await pending.value
        Issue.record("Accepted stale tool result")
    } catch MaintenanceError.transport {}
    _ = try await client.resolve(codex)
    let previous = stage == "resolve" ? cold : Array(cold.prefix(2))
    #expect(try f.calls() == previous + cold)
}

@Test func missingHelperRetargetedSymlinkAndInPlaceEditsInvalidateReuse() async throws {
    let f = try Fixture()
    let fs = FileManager.default
    defer { try? fs.removeItem(at: f.root) }
    let link = f.root.appendingPathComponent("current")
    try fs.createSymbolicLink(at: link, withDestinationURL: f.tool)
    let client = MaintenanceClient(executable: link, environment: f.environment,
                                   preflightPolicy: .reuseForResolve)
    _ = try await client.resolve(codex)
    try fs.removeItem(at: link)
    do {
        _ = try await client.resolve(codex)
        Issue.record("Missing helper accepted")
    } catch MaintenanceError.transport {}
    try fs.createSymbolicLink(at: link, withDestinationURL: f.tool)
    _ = try await client.resolve(codex)
    let other = f.root.appendingPathComponent("different")
    try fs.copyItem(at: f.tool, to: other)
    try fs.removeItem(at: link)
    try fs.createSymbolicLink(at: link, withDestinationURL: other)
    _ = try await client.resolve(codex)
    let file = try FileHandle(forWritingTo: other)
    try file.seekToEnd()
    try file.write(contentsOf: Data("\n# changed\n".utf8))
    try file.close()
    _ = try await client.resolve(codex)
    let expected = Array(repeating: cold, count: 4).flatMap { $0 }
    #expect(try f.calls() == expected)
}

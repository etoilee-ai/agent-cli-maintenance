import Foundation
import Testing
@testable import AgentCLIDiscovery
import AgentCLIMaintenance

private let files = FileManager.default
private let tool = ProcessInfo.processInfo.environment["MAINTENANCE_EMBEDDED_TOOL"]

private struct Fixture {
    let home: URL
    let apps: URL
    let nested: URL
    let wrapper: URL
    let direct: URL
    let claude: URL

    init() throws {
        home = files.temporaryDirectory.resolvingSymlinksInPath().appendingPathComponent(UUID().uuidString)
        apps = home.appendingPathComponent("Applications")
        let resources = apps.appendingPathComponent("ChatGPT.app/Contents/Resources")
        nested = resources.appendingPathComponent("codex-cli/CodexCLI.app/Contents/MacOS/codex")
        wrapper = resources.appendingPathComponent("codex-cli/bin/codex")
        direct = apps.appendingPathComponent("Codex.app/Contents/Resources/codex")
        claude = home.appendingPathComponent("Library/Application Support/Claude")
        for url in [nested, wrapper, direct] { try script(url) }
        try slot("claude-code-fixed/a", "2.1.1")
        try slot("claude-code/new/build", "2.1.10")
        try slot("claude-code/old/build", "2.1.9")
        try slot("claude-code-fixed/bad", "2.1.12", id: "other")
        try slot("claude-code/.hidden/build", "2.1.99")
        try slot("sessions/private", "2.1.99")
    }

    func script(_ url: URL) throws {
        try files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("#!/bin/sh\necho ran > \"$HOME/ran\"\n".utf8).write(to: url, options: .atomic)
        try files.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
    }

    func slot(_ name: String, _ version: String, id: String = "com.anthropic.claude-code") throws {
        let contents = claude.appendingPathComponent(name + "/claude.app/Contents")
        try script(contents.appendingPathComponent("MacOS/claude"))
        let info = ["CFBundleIdentifier": id, "CFBundleShortVersionString": version]
        try PropertyListSerialization.data(fromPropertyList: info, format: .binary, options: 0)
            .write(to: contents.appendingPathComponent("Info.plist"))
    }

    var discovery: DesktopDiscovery { DesktopDiscovery(home: home, applications: [apps]) }
}

@Test func desktopLayoutsAreReadOnlyAndIndependent() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let entries = try await f.discovery.discover(.codex)
    #expect(entries.map(\.executable) == [f.nested, f.wrapper, f.direct])
    #expect(entries.map(\.native) == [f.nested, f.nested, f.direct])
    #expect(entries.map(\.wrapper) == [f.wrapper, f.wrapper, nil])
    for item in entries {
        let result = try await DesktopDiscovery.verifyNative(item)
        #expect(result == nil)
    }
    try files.removeItem(at: f.wrapper)
    try files.removeItem(at: f.direct)
    try files.createSymbolicLink(at: f.direct, withDestinationURL: f.nested)
    let after = try await f.discovery.discover(.codex)
    #expect(after.map(\.executable) == [f.nested])
    #expect(!files.fileExists(atPath: f.home.appendingPathComponent("ran").path))
}

@Test func verificationBindsOnlyTheSelectedFile() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await f.discovery.discover(.claudeCode)
    #expect(slots.map(\.declaredVersion) == ["2.1.1", "2.1.10", "2.1.9"])
    let selected = try #require(slots.first)
    var checked: [URL] = []
    let verified = try #require(DesktopDiscovery.verify(selected) { path, rule in
        checked.append(path)
        return rule.contains("Q6L2SF6YDW") && rule.contains("com.anthropic.claude-code")
    })
    #expect(checked == [selected.executable])
    #expect(verified.managedBy == .claude)
    #expect(verified.isCurrent)
    let reused = DesktopDiscovery.verify(selected, reusing: verified) { _, _ in false }
    #expect(reused != nil)
    try f.script(selected.executable)
    let invalid = DesktopDiscovery.verify(selected, reusing: verified) { _, _ in false }
    #expect(invalid == nil)
    #expect(!verified.isCurrent)
    let replaced = DesktopDiscovery.verify(selected) { path, _ in
        try? f.script(path)
        return true
    }
    #expect(replaced == nil)
}

@Test(.enabled(if: tool != nil))
func desktopDiscoveryComparison() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let helper = URL(fileURLWithPath: try #require(tool))
    let client = MaintenanceClient(executable: helper, environment: ["HOME": f.home.path, "PATH": "/usr/bin:/bin"])
    for (provider, local) in [(Provider.codex, DesktopDiscovery.Provider.codex), (.claudeCode, .claudeCode)] {
        let inventory = try await f.discovery.discover(local)
        // Darwin can report temporary homes under either /var or /private/var.
        func normalized(_ path: String) -> String {
            URL(fileURLWithPath: path).resolvingSymlinksInPath().path
        }
        let rust = try await client.discover(provider).value.candidates.filter {
            $0.launch.executable.map(normalized)?.hasPrefix(normalized(f.home.path) + "/") == true
        }
        #expect(inventory.map { normalized($0.executable.path) } == rust.compactMap(\.launch.executable).map(normalized))
        #expect(inventory.map(\.declaredVersion) == rust.map { $0.desktop?.claudeDesktop?.declaredVersion })
        #expect(inventory.map(\.layout.rawValue) == rust.map {
            $0.desktop?.claudeDesktop?.layout.rawValue ?? $0.desktop?.kind.rawValue ?? ""
        })
        #expect(rust.allSatisfy { $0.desktop?.publisher == nil })
    }

    // Compare the two API paths on the same fixture. The helper also checks PATH and signatures.
    var groups = [[UInt64](), [UInt64](), [UInt64]()]
    for iteration in 0..<20 {
        for step in 0..<3 {
            let index = (iteration + step) % 3
            let start = DispatchTime.now().uptimeNanoseconds
            if index < 2 {
                let copies = try await f.discovery.discover(.claudeCode)
                if index == 1 {
                    for item in copies { _ = try await DesktopDiscovery.verifyNative(item) }
                }
            } else {
                _ = try await client.discover(.claudeCode)
            }
            groups[index].append(DispatchTime.now().uptimeNanoseconds - start)
        }
    }
    for (label, group) in zip(["Swift inventory", "Swift inventory + verification", "SDK discover"], groups) {
        let values = group.sorted()
        print("Desktop \(label) n=20 p50=\(values[9]/1000)us p95=\(values[18]/1000)us")
    }
    #expect(!files.fileExists(atPath: f.home.appendingPathComponent("ran").path))
}

private let signedSample = ProcessInfo.processInfo.environment["DESKTOP_SAMPLE_HOME"]

@Test(.enabled(if: signedSample != nil))
func signedDesktopSample() async throws {
    let home = URL(fileURLWithPath: try #require(signedSample))
    let discovery = DesktopDiscovery(home: home, applications: [home.appendingPathComponent("Applications")])
    let native = try await discovery.discover(.codex).filter { $0.layout == .native }
    let name = try #require(ProcessInfo.processInfo.environment["DESKTOP_SAMPLE_APP"])
    let candidate = try #require(native.first { $0.application.rawValue == name })
    let start = DispatchTime.now().uptimeNanoseconds
    let verified = try await DesktopDiscovery.verifyNative(candidate)
    let elapsed = DispatchTime.now().uptimeNanoseconds - start
    let evidence = try #require(verified)
    #expect(evidence.managedBy?.rawValue == name)
    #expect(evidence.teamIdentifier == "2DC432GLL2")
    print("Desktop signed native + parent seal: \(name) \(elapsed / 1000)us")
}

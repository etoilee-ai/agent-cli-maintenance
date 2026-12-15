import AgentCLIDiscovery
import Foundation
import Testing

@Test func publicApplicationRootsReplaceDefaults() async throws {
    let f = try Fixture()
    let files = FileManager.default
    defer { try? files.removeItem(at: f.home) }
    let custom = f.home.appendingPathComponent("Custom Apps")
    let app = custom.appendingPathComponent("ChatGPT.app")
    let direct = app.appendingPathComponent("Contents/Resources/codex")
    try f.script(direct)
    let disabled = DesktopDiscovery(home: f.home, applications: [])
    #expect(try await disabled.discover(.codex).isEmpty)
    #expect(try await disabled.discover(.claudeCode).count == 3)

    let discovery = DesktopDiscovery(home: f.home, applications: [custom, custom])
    let report = try await discovery.discoverDetailed(.codex)
    #expect(report.skipped.isEmpty)
    #expect(report.candidates.map(\.executable) == [direct])
    let entry = try #require(report.candidates.first)
    #expect(entry.application == .chatGPT)
    #expect(entry.bundle.path == app.path)
    try files.setAttributes([.posixPermissions: 0o644], ofItemAtPath: direct.path)
    let broken = try await discovery.discoverDetailed(.codex)
    #expect(broken.candidates.isEmpty)
    #expect(broken.skipped.map(\.url) == [direct])
    #expect(broken.skipped.map(\.reason) == [.invalidExecutable])
    #expect(!files.fileExists(atPath: f.home.appendingPathComponent("ran").path))
}

@Test func missingAndUnreadableClaudeGroupsAreDistinct() async throws {
    let files = FileManager.default
    let home = files.temporaryDirectory.resolvingSymlinksInPath().appendingPathComponent(UUID().uuidString)
    let root = home.appendingPathComponent("Library/Application Support/Claude")
    try files.createDirectory(at: root, withIntermediateDirectories: true)
    defer { try? files.removeItem(at: home) }
    let discovery = DesktopDiscovery(home: home, applications: [])
    #expect(try await discovery.discoverDetailed(.claudeCode).skipped.isEmpty)
    let group = root.appendingPathComponent("claude-code-fixed")
    try Data().write(to: group)
    let report = try await discovery.discoverDetailed(.claudeCode)
    #expect(report.candidates.isEmpty)
    #expect(report.skipped.map(\.url) == [group])
    #expect(report.skipped.map(\.reason) == [.unreadableDirectory])
}

@Test func skippedClaudeSlotsExplainFilteringWithoutChangingSelection() async throws {
    let f = try Fixture()
    let files = FileManager.default
    defer { try? files.removeItem(at: f.home) }
    let versions = ["2.1.1-beta.1", "2.1.1+build.7", "nightly", "2.01.1"]
    for version in versions { try f.slot("claude-code-fixed/" + version, version) }
    let fixed = f.claude.appendingPathComponent("claude-code-fixed")
    try f.slot("claude-code-fixed/malformed", "1.0.0")
    try Data("invalid".utf8).write(to: fixed.appendingPathComponent("malformed/claude.app/Contents/Info.plist"))
    try f.slot("claude-code-fixed/no-id", "1.0.0")
    let invalid = fixed.appendingPathComponent("no-id/claude.app")
    try PropertyListSerialization.data(fromPropertyList: ["CFBundleIdentifier": 42], format: .binary, options: 0)
        .write(to: invalid.appendingPathComponent("Contents/Info.plist"))
    let link = fixed.appendingPathComponent("redirect")
    try files.createSymbolicLink(at: link, withDestinationURL: fixed.appendingPathComponent("a"))
    let fileLink = fixed.appendingPathComponent("file-link")
    try files.createSymbolicLink(at: fileLink, withDestinationURL: f.direct)
    let discovery = DesktopDiscovery(home: f.home, applications: [])
    let report = try await discovery.discoverDetailed(.claudeCode)
    let ordinary = try await discovery.discover(.claudeCode)
    #expect(report.candidates.map(\.executable) == ordinary.map(\.executable))
    #expect(report.candidates.map(\.declaredVersion) == ["2.1.1", "2.1.10", "2.1.9"])
    let first = try #require(report.candidates.first)
    #expect(first.application == .claude)
    #expect(first.bundle.path == fixed.appendingPathComponent("a/claude.app").path)
    #expect(report.skipped.count == versions.count + 5)
    for version in versions {
        let bundle = fixed.appendingPathComponent(version + "/claude.app")
        #expect(report.skipped.contains { $0.url.path == bundle.path && $0.reason == .unsupportedVersion })
    }
    for redirect in [link, fileLink] {
        #expect(report.skipped.contains { $0.url.path == redirect.path && $0.reason == .redirectedEntry })
    }
    #expect(report.skipped.contains { $0.reason == .unexpectedBundleIdentifier })
    #expect(report.skipped.contains { $0.url.path == invalid.path && $0.reason == .invalidMetadata })
    #expect(report.skipped.filter { $0.reason == .invalidMetadata }.count == 2)
    #expect(!files.fileExists(atPath: f.home.appendingPathComponent("ran").path))
}

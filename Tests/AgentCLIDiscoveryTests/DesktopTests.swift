import Foundation
import Testing
@testable import AgentCLIDiscovery
import AgentCLIMaintenance

private var files: FileManager { .default }
private let tool = ProcessInfo.processInfo.environment["MAINTENANCE_EMBEDDED_TOOL"]

struct Fixture {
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
        let cliInfo = nested.deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Info.plist")
        try PropertyListSerialization.data(fromPropertyList: ["CFBundleIdentifier": "codex", "CFBundleExecutable": "codex"],
                                            format: .xml, options: 0).write(to: cliInfo)
        try slot("claude-code-fixed/a", "2.1.1")
        try slot("claude-code/new/build", "2.1.10")
        try slot("claude-code/old/build", "2.1.9")
        try slot("claude-code-fixed/bad", "2.1.12", id: "other")
        try slot("claude-code/.hidden/build", "2.1.99")
        try slot("sessions/private", "2.1.99")
    }

    func script(_ url: URL) throws {
        try files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let marker = home.appendingPathComponent("ran").path.replacingOccurrences(of: "'", with: "'\\''")
        try Data("#!/bin/sh\necho ran > '\(marker)'\n".utf8).write(to: url, options: .atomic)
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

private extension DesktopDiscovery {
    static func verify(_ candidate: Candidate, reusing previous: Verified? = nil,
                       signed: (URL, String) -> Bool) -> Verified? {
        verifyDetailed(candidate, reusing: previous) { path, rule, target in
            signed(path, rule) ? nil : Diagnostic(.signatureValidation, target)
        }?.verified
    }
}

@Test func timingIsOptInAndCountsOnlySystemChecks() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await f.discovery.discover(.claudeCode)
    let slot = try #require(slots.first)
    let plain = try await DesktopDiscovery.runVerification(slot) { _, _, _ in nil }
    #expect(plain.timing == nil)
    let sample = try await DesktopDiscovery.runVerification(slot, timed: true) { _, _, _ in nil }
    #expect(plain.result.verified?.executable == slot.executable)
    #expect(sample.result.verified?.executable == slot.executable)
    let timing = try #require(sample.timing)
    #expect(timing.validityCalls == 0)
    #expect(timing.nanoseconds[.validity] == nil)
    for phase in [VerificationTiming.Phase.queue, .identity, .metadata, .version, .finalChecks] {
        #expect(timing.nanoseconds[phase] != nil)
    }
    #if canImport(Darwin)
    #expect(timing.nanoseconds[.pathGuard] != nil)
    #expect(timing.nanoseconds[.plistGuard] != nil)
    #endif
    let failure = DesktopDiscovery.Diagnostic(.signatureValidation, .native, -1)
    let failed = try await DesktopDiscovery.runVerification(slot, timed: true) { _, _, _ in failure }
    #expect(failed.result.diagnostic == failure)
    #expect(failed.timing?.nanoseconds[.version] == nil)
    #expect(failed.timing?.nanoseconds[.finalChecks] == nil)
}

@Test func verificationReportsTheFailedStepWithoutInferringPermissions() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await f.discovery.discover(.claudeCode)
    let slot = try #require(slots.first)
    let failed = try await DesktopDiscovery.verifyOnQueue(slot) { _, _, target in
        DesktopDiscovery.Diagnostic(.signatureValidation, target, -67061)
    }
    #expect(failed.verified == nil)
    #expect(failed.diagnostic == DesktopDiscovery.Diagnostic(.signatureValidation, .native, -67061))
    let unsigned = try await DesktopDiscovery.verifyNativeDetailed(slot)
    #expect(unsigned.verified == nil)
    #expect(unsigned.diagnostic?.target == .native)
    let entries = try await f.discovery.discover(.codex)
    let direct = try #require(entries.first { $0.executable == f.direct })
    let partial = try await DesktopDiscovery.verifyOnQueue(direct) { _, _, target in
        target == .native ? nil : DesktopDiscovery.Diagnostic(.codeCreation, target, -1)
    }
    #expect(partial.verified != nil)
    #expect(partial.verified?.managedBy == nil)
    #expect(partial.diagnostic?.target == .parentApplication)
    try files.removeItem(at: slot.bundle.appendingPathComponent("Contents/Info.plist"))
    let missing = try await DesktopDiscovery.verifyNativeDetailed(slot)
    #expect(missing.verified == nil)
    #expect(missing.diagnostic?.stage == .metadata)
    #expect(missing.diagnostic?.osStatus == nil)
}

@Test func desktopLayoutsAreReadOnlyAndIndependent() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let entries = try await f.discovery.discover(.codex)
    #expect(entries.map(\.executable) == [f.wrapper, f.direct, f.nested])
    #expect(entries.map(\.native) == [f.nested, f.direct, f.nested])
    #expect(entries.map(\.wrapper) == [f.wrapper, nil, f.wrapper])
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

@Test func wrapperDoesNotOccupyASignatureWorker() async throws {
    final class UnexpectedQueue: OperationQueue, @unchecked Sendable {
        override func addOperation(_ op: Operation) {
            Issue.record("A wrapper entered the signature queue")
            super.addOperation(op)
        }
    }
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let entries = try await f.discovery.discover(.codex)
    let wrapper = try #require(entries.first { $0.layout == .wrapper })
    let result = try await DesktopDiscovery.verifyOnQueue(wrapper, queue: UnexpectedQueue()) { _, _, _ in nil }
    #expect(result.verified == nil)
    #expect(result.diagnostic == nil)
    let cancelled = Task {
        withUnsafeCurrentTask { $0?.cancel() }
        return try await DesktopDiscovery.verifyNative(wrapper)
    }
    do {
        _ = try await cancelled.value
        Issue.record("Caller cancellation should precede wrapper filtering")
    } catch is CancellationError {}
}

@Test func signatureWorkersRespectTaskPriorities() {
    #expect(DesktopDiscovery.signatureQoS(.background) == .background)
    #expect(DesktopDiscovery.signatureQoS(.low) == .utility)
    #expect(DesktopDiscovery.signatureQoS(.medium) == .default)
    #expect(DesktopDiscovery.signatureQoS(.high) == .userInitiated)
}

@Test func cancelledSignatureScanSkipsParentAndReleasesCaller() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let entries = try await f.discovery.discover(.codex)
    let direct = try #require(entries.first { $0.executable == f.direct })
    let queue = OperationQueue()
    queue.maxConcurrentOperationCount = 1
    let release = DispatchSemaphore(value: 0)
    defer { release.signal() }
    let (started, signal) = AsyncStream<Void>.makeStream()
    let task = Task {
        defer { signal.finish() }
        return try await DesktopDiscovery.verifyOnQueue(direct, queue: queue) { url, _, _ in
            #expect(OperationQueue.current === queue)
            if url == direct.bundle {
                Issue.record("Parent validation began after cancellation")
                return nil
            }
            signal.yield(())
            if release.wait(timeout: .now() + 10) == .timedOut {
                Issue.record("Cancellation did not release the caller")
            }
            return nil
        }
    }
    var iterator = started.makeAsyncIterator()
    try #require(await iterator.next() != nil)
    task.cancel()
    do {
        _ = try await task.value
        Issue.record("Expected CancellationError")
    } catch is CancellationError {}
    release.signal()
    await withCheckedContinuation { done in
        queue.addBarrierBlock { done.resume() }
    }
}

@Test(.timeLimit(.minutes(1))) func cancelledScansHoldWorkersButQueuedCancellationSkipsValidation() async throws {
    final class ObservedQueue: OperationQueue, @unchecked Sendable {
        let submissions = AsyncStream<Operation>.makeStream()

        override func addOperation(_ op: Operation) {
            super.addOperation(op)
            submissions.continuation.yield(op)
        }
    }

    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await f.discovery.discover(.claudeCode)
    let original = try #require(slots.first)
    let replacement = try #require(slots.first { $0.executable != original.executable })
    let queue = ObservedQueue()
    queue.maxConcurrentOperationCount = 2
    var submitted = queue.submissions.stream.makeAsyncIterator()
    let release = DispatchSemaphore(value: 0)
    defer {
        release.signal()
        release.signal()
        queue.submissions.continuation.finish()
    }

    // Two requests for the same slot can occupy both workers even after
    // cancellation has returned control to their callers.
    var running: [Operation] = []
    var callers: [Task<DesktopDiscovery.VerificationResult, Error>] = []
    for _ in 0..<2 {
        let (started, signal) = AsyncStream<Void>.makeStream()
        callers.append(Task {
            defer { signal.finish() }
            return try await DesktopDiscovery.verifyOnQueue(original, queue: queue) { _, _, _ in
                signal.yield(())
                if release.wait(timeout: .now() + 10) == .timedOut {
                    Issue.record("Caller failed to detach while signature workers were occupied")
                }
                return nil
            }
        })
        var start = started.makeAsyncIterator()
        try #require(await start.next() != nil)
        running.append(try #require(await submitted.next()))
    }
    for caller in callers {
        caller.cancel()
        await #expect(throws: CancellationError.self) { try await caller.value }
    }

    let obsolete = Task {
        try await DesktopDiscovery.verifyOnQueue(original, queue: queue) { _, _, _ in
            Issue.record("Queued validation ran after cancellation")
            return nil
        }
    }
    let queued = try #require(await submitted.next())
    obsolete.cancel()
    await #expect(throws: CancellationError.self) { try await obsolete.value }
    #expect(queued.isCancelled)

    let current = Task {
        try await DesktopDiscovery.verifyOnQueue(replacement, queue: queue) { _, _, _ in nil }
    }
    let pending = try #require(await submitted.next())
    #expect(running.allSatisfy { $0.isExecuting && $0.isCancelled })
    #expect(!pending.isExecuting && !pending.isFinished)
    release.signal()
    release.signal()
    let result = try await current.value
    #expect(result.verified?.executable == replacement.executable)
    await withCheckedContinuation { done in
        queue.addBarrierBlock { done.resume() }
    }
}

#if canImport(Darwin)
@Test(.enabled(if: geteuid() != 0))
func listedClaudeGroupWithoutSearchPermissionIsReportedOnce() async throws {
    let f = try Fixture()
    let files = FileManager.default
    defer { try? files.removeItem(at: f.home) }
    let group = f.claude.appendingPathComponent("claude-code-fixed")
    // Take the listing before revoking search access. Foundation can also deny
    // the listing itself, which would bypass the child lookup failure.
    let names = try files.contentsOfDirectory(atPath: group.path)
    #expect(names.count >= 2)
    try files.setAttributes([.posixPermissions: 0o400], ofItemAtPath: group.path)
    defer { try? files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: group.path) }
    var rejected: [URL] = []
    let slots = try DesktopDiscovery.inspectSlots(in: group, names: names) { url, reason in
        #expect(reason == .unreadableDirectory)
        rejected.append(url)
    }
    #expect(slots.isEmpty)
    #expect(rejected == [group])
    let report = try await f.discovery.discoverDetailed(.claudeCode)
    #expect(report.skipped.map(\.reason) == [.unreadableDirectory])
    #expect(report.skipped.map(\.url.path) == [group.path])
    #expect(report.candidates.map(\.layout) == [.download, .download])
}
#endif

@Test func duplicateRootsAndEqualVersionOrdering() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let alias = f.home.appendingPathComponent("apps-alias")
    try files.createSymbolicLink(at: alias, withDestinationURL: f.apps)
    let discovery = DesktopDiscovery(home: f.home, applications: [f.apps, alias])
    let entries = try await discovery.discover(.codex)
    #expect(entries.map(\.executable) == [f.wrapper, f.direct, f.nested])
    try f.slot("claude-code-fixed/a-1", "2.1.1")
    let slots = try await discovery.discover(.claudeCode)
    let names = slots.prefix(2).map { $0.bundle.deletingLastPathComponent().lastPathComponent }
    #expect(names == ["a", "a-1"])
}

@Test func verificationBindsOnlyTheSelectedFile() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let bundle = f.claude.appendingPathComponent("claude-code-fixed/a/claude.app")
    #expect(DesktopDiscovery.version(bundle) == "2.1.1")
    #expect(FileIdentity(bundle.appendingPathComponent("Contents/MacOS/claude")) != nil)
    let linked = f.claude.appendingPathComponent("claude-code-fixed/linked")
    try files.createSymbolicLink(at: linked, withDestinationURL: bundle.deletingLastPathComponent())
    // Verify enumeration directly before later file identity checks can hide a followed link.
    let directories = try f.discovery.slotDirectories(linked.deletingLastPathComponent())
    #expect(directories.map(\.lastPathComponent).sorted() == ["a", "bad"])
    let slots = try await f.discovery.discover(.claudeCode)
    #expect(slots.map(\.declaredVersion) == ["2.1.1", "2.1.10", "2.1.9"])
    let selected = try #require(slots.first)
    var checked: [URL] = []
    let verified = try #require(DesktopDiscovery.verify(selected) { path, rule in
        checked.append(path)
        return rule.contains("Q6L2SF6YDW") && rule.contains("com.anthropic.claude-code")
    })
    #expect(checked.count == 1)
    #if canImport(Darwin)
    #expect(checked.first == selected.executable)
    #else
    #expect(checked.first?.path.hasPrefix("/dev/fd/") == true)
    #endif
    #expect(verified.managedBy == .claude)
    #expect(verified.isCurrent)
    let reused = DesktopDiscovery.verify(selected, reusing: verified) { _, _ in false }
    #expect(reused == nil)
    try f.script(selected.executable)
    let invalid = DesktopDiscovery.verify(selected, reusing: verified) { _, _ in false }
    #expect(invalid == nil)
    #expect(!verified.isCurrent)
    let replaced = DesktopDiscovery.verify(selected) { _, _ in
        try? f.script(selected.executable)
        return true
    }
    #expect(replaced == nil)
}

@Test func nestedCodexPlistAndResourcesRequireRevalidation() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let entries = try await f.discovery.discover(.codex)
    let nested = try #require(entries.first { $0.executable == f.nested })
    let plist = f.nested.deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Info.plist")
    try Data("original".utf8).write(to: plist)
    let verified = try #require(DesktopDiscovery.verify(nested) { _, _ in true })
    let rechecked = DesktopDiscovery.verify(nested, reusing: verified) { _, _ in false }
    #expect(rechecked == nil)
    try Data("changed".utf8).write(to: plist, options: .atomic)
    #expect(!verified.isCurrent)
    let changed = DesktopDiscovery.verify(nested, reusing: verified) { _, _ in false }
    #expect(changed == nil)
    let direct = try #require(entries.first { $0.executable == f.direct })
    let original = try #require(DesktopDiscovery.verify(direct) { _, _ in true })
    var checks: [URL] = []
    let current = try #require(DesktopDiscovery.verify(direct, reusing: original) { url, _ in
        checks.append(url)
        return false
    })
    #expect(checks == [direct.bundle])
    #expect(current.managedBy == nil)
}

@Test func claudePlistIsBoundToTheSignatureAndToReuse() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await f.discovery.discover(.claudeCode)
    let item = try #require(slots.first)
    let plist = item.bundle.appendingPathComponent("Contents/Info.plist")
    let original = try Data(contentsOf: plist)
    let verified = try #require(DesktopDiscovery.verify(item) { _, _ in true })
    try original.write(to: plist, options: .atomic)
    #expect(!verified.isCurrent)
    let reused = DesktopDiscovery.verify(item, reusing: verified) { _, _ in false }
    #expect(reused == nil)
    let changed = DesktopDiscovery.verify(item) { _, _ in
        do { try original.write(to: plist, options: .atomic) }
        catch { Issue.record(error) }
        return true
    }
    #expect(changed == nil)
    let unaffected = DesktopDiscovery.verify(item) { _, _ in
        do { try original.write(to: plist.deletingLastPathComponent().appendingPathComponent("sibling")) }
        catch { Issue.record(error) }
        return true
    }
    #expect(unaffected != nil)
}

@Test func ancestorSwapCannotSubstituteTheFileBeingVerified() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await f.discovery.discover(.claudeCode)
    let item = try #require(slots.first)
    let parent = item.executable.deletingLastPathComponent()
    let saved = parent.deletingLastPathComponent().appendingPathComponent("saved")
    let other = Data("different executable".utf8)
    var observed: Data?
    let verified = DesktopDiscovery.verify(item) { path, _ in
        do {
            try files.moveItem(at: parent, to: saved)
            try files.createDirectory(at: parent, withIntermediateDirectories: false)
            try other.write(to: item.executable)
            observed = try Data(contentsOf: path)
            try files.removeItem(at: parent)
            try files.moveItem(at: saved, to: parent)
            return observed == other
        } catch {
            Issue.record(error)
            return false
        }
    }
    #if canImport(Darwin)
    #expect(observed == other)
    #else
    let expected = try Data(contentsOf: item.executable)
    #expect(observed == expected)
    #endif
    #expect(verified == nil)
}

#if canImport(Darwin)
@Test func parentSealCannotBeBorrowedFromAnotherInstallation() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let entries = try await f.discovery.discover(.codex)
    let item = try #require(entries.first { $0.executable == f.direct })
    let original = try #require(DesktopDiscovery.verify(item) { path, _ in path == item.executable })
    #expect(original.managedBy == nil)
    var checked: [URL] = []
    let other = f.apps.appendingPathComponent("backup")
    let result = DesktopDiscovery.verify(item, reusing: original) { bundle, _ in
        checked.append(bundle)
        do {
            try files.moveItem(at: bundle, to: other)
            try files.createDirectory(at: bundle, withIntermediateDirectories: false)
            try files.removeItem(at: bundle)
            try files.moveItem(at: other, to: bundle)
            return true
        } catch {
            Issue.record(error)
            return false
        }
    }
    #expect(checked == [item.bundle])
    #expect(result == nil)
}
#endif

// Compare both spellings of a Darwin temporary home (/var and /private/var)
// using the same Foundation normalization. Keep saved launcher paths literal.
private func normalized(_ path: String) -> String {
    URL(fileURLWithPath: path).resolvingSymlinksInPath().path
}

@Test(.enabled(if: tool != nil))
func desktopDiscoveryComparison() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let helper = URL(fileURLWithPath: try #require(tool))
    let client = MaintenanceClient(executable: helper, environment: ["HOME": f.home.path, "PATH": "/usr/bin:/bin"])
    for (provider, local) in [(Provider.codex, DesktopDiscovery.Provider.codex), (.claudeCode, .claudeCode)] {
        let inventory = try await f.discovery.discover(local)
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
    try await compareClaudeCopies(f, client)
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
    let sample = try await DesktopDiscovery.runVerification(candidate, timed: true)
    let elapsed = DispatchTime.now().uptimeNanoseconds - start
    let evidence = try #require(sample.result.verified)
    #expect(sample.timing?.validityCalls == 2)
    for phase in [VerificationTiming.Phase.codeCreation, .requirementCreation, .validity] {
        #expect(sample.timing?.nanoseconds[phase] != nil)
    }
    #expect(evidence.managedBy?.rawValue == name)
    #expect(evidence.teamIdentifier == "2DC432GLL2")
    print("Desktop signed native + parent seal: \(name) \(elapsed / 1000)us")
}

private func identicalClaudeCopies(_ f: Fixture) async throws -> [DesktopDiscovery.Candidate] {
    try f.slot("claude-code-fixed/b", "2.1.10")
    try f.slot("claude-code/new/another", "2.1.10")
    for marker in ["claude-code-fixed/a.checked", "claude-code/new/build/.verified"] {
        try Data().write(to: f.claude.appendingPathComponent(marker))
    }
    try f.script(f.home.appendingPathComponent(".local/bin/claude"))
    let slots = try await f.discovery.discover(.claudeCode)
    #expect(slots.map(\.layout) == [.fixed, .fixed, .download, .download, .download])
    #expect(slots.map(\.declaredVersion) == ["2.1.10", "2.1.1", "2.1.10", "2.1.10", "2.1.9"])
    let names = slots.map { $0.bundle.deletingLastPathComponent().lastPathComponent }
    #expect(names == ["b", "a", "another", "build", "build"])
    let first = try #require(slots.first)
    let same = slots.filter { $0.declaredVersion == first.declaredVersion }
    #expect(same.count == 3)
    let bytes = try Data(contentsOf: first.executable)
    let identities = try same.map { item in
        let data = try Data(contentsOf: item.executable)
        #expect(data == bytes)
        return try #require(FileIdentity(item.executable)).inode
    }
    #expect(Set(identities).count == 3)
    return slots
}

@Test func identicalClaudeProgramsRemainSeparate() async throws {
    let f = try Fixture()
    defer { try? files.removeItem(at: f.home) }
    let slots = try await identicalClaudeCopies(f)
    for item in slots {
        let evidence = try await DesktopDiscovery.verifyNative(item)
        #expect(evidence == nil)
    }
    #expect(!files.fileExists(atPath: f.home.appendingPathComponent("ran").path))
}

// Also run from the signed helper job on both macOS architectures.
private func compareClaudeCopies(_ f: Fixture, _ client: MaintenanceClient) async throws {
    let slots = try await identicalClaudeCopies(f)
    let home = normalized(f.home.path) + "/"
    let rows = try await client.discover(.claudeCode).value.candidates.filter {
        $0.launch.resolved.map(normalized)?.hasPrefix(home) == true
    }
    let standalone = try #require(rows.first)
    #expect(standalone.launch.resolved.map(normalized) == home + ".local/bin/claude")
    #expect(standalone.desktop == nil)
    let copies = Array(rows.dropFirst())
    #expect(copies.compactMap(\.launch.resolved).map(normalized) == slots.map { normalized($0.executable.path) })
    #expect(copies.map { $0.desktop?.claudeDesktop?.declaredVersion } == slots.map(\.declaredVersion))
    #expect(copies.compactMap { $0.desktop?.claudeDesktop?.layout.rawValue } == slots.map { $0.layout.rawValue })
    #expect(copies.allSatisfy {
        $0.desktop?.claudeDesktop?.publisher == nil && $0.desktop?.maintenance == nil &&
        $0.probe.status == .notRequested && !$0.requiresPin
    })
    let fixed = try #require(copies.first)
    let download = try #require(copies.first { $0.desktop?.claudeDesktop?.layout == .download })
    for (selected, other) in [(fixed, download), (download, fixed)] {
        let saved = try Selection(.claudeCode, candidate: selected)
        let resolved = try await client.resolve(saved)
        #expect(resolved.executable == saved.rememberedLauncher)
        let plan = try await client.updatePlan(saved)
        #expect(!plan.plan.automatic && plan.plan.commands.isEmpty)
        #expect(plan.program == nil && plan.targetKey == nil && plan.args.isEmpty)
        let changed = Selection(.claudeCode, searchDirs: [try #require(other.searchDir)] + saved.searchDirs,
                                rememberedLauncher: saved.rememberedLauncher)
        for planning in [false, true] {
            do {
                if planning { _ = try await client.updatePlan(changed) }
                else { _ = try await client.resolve(changed) }
                Issue.record("A saved Desktop launcher changed silently")
            } catch MaintenanceError.native(let error, _) {
                #expect(error.error == .targetChanged)
                #expect(error.launcherChange?.reason == .mismatch)
                #expect(error.launcherChange?.selected == other.launch.executable)
                #expect(error.launcherChange?.remembered == saved.rememberedLauncher)
            }
        }
    }
}

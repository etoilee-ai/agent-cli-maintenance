import Foundation
import Testing
@testable import AgentCLIMaintenance

private let preflightScript = """
case "$1" in
  --version) echo '{"protocol_version":2}'; exit ;;
  capabilities)
    echo '{"protocol_version":2,"provider":"Codex","operations":["install-plan","install","verify","auth-status","login"],"interactive_login":false,"bundled":true,"os":"macos","arch":"arm64","native_timeouts":true,"download_stall_timeout":true}'
    exit ;;
esac

"""

@Test func doctorUsesSeparateProtocolTwoCapability() async throws {
    try await withTool(preflightScript + "exit 2") { client in
        do {
            _ = try await client.doctor(.codex)
            Issue.record("Expected missing doctor capability")
        } catch MaintenanceError.unsupported(.doctor) {}
    }
    try await withTool("""
        case "$*" in
          '--version --cancel-stdin') echo '{"protocol_version":2}' ;;
          'capabilities codex --cancel-stdin')
            echo '{"protocol_version":2,"provider":"Codex","operations":["discover"],"doctor":true,"interactive_login":false,"bundled":true,"os":"macos","arch":"arm64"}' ;;
          'doctor codex --probe --cancel-stdin')
            echo '{"provider":"Codex","os":"macos","arch":"arm64","probed":true,"launchers":[],"automatic_update":false,"findings":[]}' ;;
          *) exit 2 ;;
        esac
        """) { client in
        let result = try await client.doctor(.codex, probe: true)
        #expect(result.value.probed)
    }
}

@Test func typedNativeArguments() async throws {
    try await withTool(preflightScript + """
        case "$*" in
          'install-plan codex --minimum 1.0.0 --cancel-stdin')
            echo '{"action":"install"}' ;;
          'install codex --minimum 1.0.0 --total-timeout-ms 500 --cleanup-timeout-ms 300 --install-timeout-ms 400 --download-stall-timeout-ms 200 --cancel-stdin')
            echo '{"phase":"installing","bootstrap_bytes":7}' >&2
            echo '{"phase":"installing","step":"download_payload","transfer":{"id":1,"state":"active","received_bytes":32}}' >&2
            echo '{"after":{"channel_status":"unknown","installation":{"executable":"/bin/codex","resolved":"/bin/codex","version":"1.1.0"}},"authentication":"required"}' ;;
          'auth-status codex --search-dir /a b --remembered-launcher /a b/codex --expect-target key --cancel-stdin')
            echo '{"authentication":"authenticated"}' ;;
          'login codex --login-timeout-ms 200 --cancel-stdin')
            echo '{"authentication":"required"}'; exit 1 ;;
          'verify codex --channel-version 2.0.0 --cancel-stdin')
            echo '{"channel_status":"behind","installation":{"executable":"/bin/codex","resolved":"/bin/codex","version":"1.1.0"}}'
            exit 1 ;;
          *) exit 2 ;;
        esac
        """) { client in
        let selected = Selection(.codex)
        let requirements = Requirements(minimum: "1.0.0")
        let plan = try await client.installPlan(selected, requirements: requirements)
        #expect(plan.action == .install)
        let (events, sink) = AsyncStream<ProgressEvent>.makeStream()
        let installed = try await client.install(selected, requirements: requirements,
                                                 timeouts: .init(total: 500, cleanup: 300, install: 400, downloadStall: 200)) {
            sink.yield($0)
        }
        sink.finish()
        let samples = await events.reduce(into: [ProgressEvent]()) { $0.append($1) }
        #expect(samples.map(\.step) == [nil, .downloadPayload])
        let transfers = samples.compactMap(\.transfer)
        #expect(transfers.count == 1)
        #expect(transfers.first?.receivedBytes == 32)
        #expect(transfers.first?.totalBytes == nil)
        #expect(installed.after.installation.version == "1.1.0")
        let saved = Selection(.codex, searchDirs: ["/a b"], rememberedLauncher: "/a b/codex")
        let status = try await client.authStatus(saved, expectedTarget: "key")
        #expect(status.authentication == .authenticated)
        let login = try await client.login(selected, timeouts: .init(login: 200))
        #expect(!login.succeeded && login.value.authentication == .required)
        let verified = try await client.verify(selected, requirements: .init(channelVersion: "2.0.0"))
        #expect(!verified.succeeded && verified.value.installation.version == "1.1.0")
    }
}

@Test func rejectsUnsupportedAndUnboundRequests() async throws {
    try await withTool(preflightScript + "exit 2") { client in
        do {
            _ = try await client.loginPlan(Selection(.codex))
            Issue.record("Expected missing capability")
        } catch MaintenanceError.unsupported(.loginPlan) {}
        let saved = Selection(.codex, rememberedLauncher: "/bin/codex")
        do {
            _ = try await client.install(saved)
            Issue.record("Never drop a saved launcher to install")
        } catch MaintenanceError.unsupportedRememberedLauncher(.install) {}
        do {
            _ = try await client.installPlan(saved)
            Issue.record("Unexpected unguarded install plan")
        } catch MaintenanceError.unsupportedRememberedLauncher(.installPlan) {}
        do {
            _ = try await client.inspect(saved)
            Issue.record("Unexpected unguarded inspection")
        } catch MaintenanceError.unsupportedRememberedLauncher(.inspect) {}
        do {
            _ = try await client.verify(saved)
            Issue.record("Unexpected unguarded verification")
        } catch MaintenanceError.unsupportedRememberedLauncher(.verify) {}
        do {
            _ = try await client.discover(.codex, timeouts: .init(probe: 100))
            Issue.record("No probing was requested")
        } catch MaintenanceError.invalidRequest {}
    }
}

@Test func installFailurePreservesAttemptAndOuterExit() async throws {
    try await withTool(preflightScript + """
        echo '{"phase":"installing","transfer":{"id":2,"state":"failed","received_bytes":0,"exit_code":60}}' >&2
        echo '{"error":"installer_failed","category":"execution","stage":"install","detail":"fixture","install_diagnostic":{"step":"download_payload","tool":"curl","exit_code":60,"installer_exit_code":1,"transfer_id":2}}'
        exit 1
        """) { client in
        let (events, sink) = AsyncStream<ProgressEvent>.makeStream()
        do {
            _ = try await client.install(Selection(.codex)) { sink.yield($0) }
            Issue.record("Expected an installation error")
        } catch let MaintenanceError.native(error, _) {
            let facts = try #require(error.installDiagnostic)
            #expect(facts.step == .downloadPayload)
            #expect(facts.tool == .curl)
            #expect(facts.exitCode == 60 && facts.installerExitCode == 1)
            #expect(facts.transferId == 2)
        }
        sink.finish()
        let codes = await events.reduce(into: []) { $0.append($1.transfer?.exitCode) }
        #expect(codes == [60])
    }
}

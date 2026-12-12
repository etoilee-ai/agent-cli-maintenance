import AgentCLIMaintenance
import Foundation

let helper = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/agent-cli-maintenance")
let client = MaintenanceClient(executable: helper)
let caps = try await client.capabilities(.codex)
guard caps.os == "macos", caps.operations.contains(.check), caps.operations.contains(.resolve) else {
    exit(1)
}
print("Embedded tool supports protocol \(caps.protocolVersion) on \(caps.arch)")

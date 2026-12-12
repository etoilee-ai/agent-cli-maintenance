import AgentCLIMaintenance
import Foundation

extension MaintenanceClient {
  func externalLogin(_ selection: Selection, timeout: Int) async throws -> Never {
    let plan = try await loginPlan(selection)
    let agent = selection.provider.rawValue
    switch plan.action.rawValue {
    case "authenticated" where plan.authentication == .authenticated:
      report(["authentication": "authenticated"], code: 0)
    case "manual", "unavailable":
      throw Failure(error: "manual_login", reason: plan.launch.problem?.rawValue ?? plan.action.rawValue)
    case "login" where plan.authentication == .required:
      break
    default:
      throw Failure(error: "invalid_plan")
    }
    guard plan.launch.problem == nil, let launcher = plan.launch.executable, launcher.hasPrefix("/"),
      let key = plan.targetKey, !key.isEmpty, let command = plan.command,
      command.program == launcher || command.program == plan.launch.resolved
    else { throw Failure(error: "invalid_plan") }

    show("Sign in to \(agent) using \(launcher.debugDescription)? Type yes to confirm.")
    guard try confirmed() else { report(["authentication": "required"], code: 0) }

    let bound = Selection(selection.provider, searchDirs: selection.searchDirs, rememberedLauncher: launcher)
    let before = try await authStatus(bound, expectedTarget: key)
    if before.authentication == .authenticated { report(["authentication": "authenticated"], code: 0) }
    guard before.authentication == .required else { throw Failure(error: "manual_login") }

    show("Waiting for official sign-in")
    try command.execute(ProcessInfo.processInfo.environment, selection.searchDirs, timeout)
    show("Verifying sign-in")
    let after = try await authStatus(bound, expectedTarget: key)
    report(["authentication": after.authentication.rawValue], code: after.authentication == .authenticated ? 0 : 1)
  }
}

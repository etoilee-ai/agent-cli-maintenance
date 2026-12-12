import Foundation

private struct LoginPlan: Decodable {
  let provider: String
  let action: String
  let launch: Launch
  let authentication: String?
  let command: LoginCommand?
  let target_key: String?
}

private struct AuthStatus: Codable { let authentication: String }

extension Maintenance {
  func externalLogin(_ agent: String, search: [String], remembered: [String], timeout: Int) throws -> Never {
    let plan = try run(LoginPlan.self, ["login-plan", agent] + search + remembered).value
    guard plan.provider == agent else { throw Failure(error: "invalid_plan") }
    switch plan.action {
    case "authenticated" where plan.authentication == "authenticated":
      report(AuthStatus(authentication: "authenticated"), code: 0)
    case "manual", "unavailable":
      throw Failure(error: "manual_login", reason: plan.launch.problem ?? plan.action)
    case "login" where plan.authentication == "required":
      break
    default:
      throw Failure(error: "invalid_plan")
    }
    guard plan.launch.problem == nil, let launcher = plan.launch.executable, launcher.hasPrefix("/"),
      let key = plan.target_key, !key.isEmpty, let command = plan.command,
      command.program == launcher || command.program == plan.launch.resolved
    else { throw Failure(error: "invalid_plan") }

    show("Sign in to \(agent) using \(launcher.debugDescription)? Type yes to confirm.")
    guard readLine() == "yes" else { report(AuthStatus(authentication: "required"), code: 0) }

    let status = ["auth-status", agent, "--remembered-launcher", launcher, "--expect-target", key] + search
    let before = try run(AuthStatus.self, status).value
    if before.authentication == "authenticated" { report(before, code: 0) }
    guard before.authentication == "required" else { throw Failure(error: "manual_login") }

    show("Waiting for official sign-in")
    let directories = stride(from: 1, to: search.count, by: 2).map { search[$0] }
    try cancellation.withExternalChild {
      try command.execute(environment, directories, cancellation, timeout)
    }
    show("Verifying sign-in")
    let after = try run(AuthStatus.self, status).value
    report(after, code: after.authentication == "authenticated" ? 0 : 1)
  }
}

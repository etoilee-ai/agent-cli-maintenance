import Foundation

struct Version: Decodable { let protocol_version: Int }
struct Capabilities: Decodable { let operations: [String] }
struct Installation: Codable {
  let executable: String
  let version: String
  let method: String?
}
struct Verification: Codable {
  let installation: Installation
  let meets_minimum: Bool?
}
struct Launch: Codable {
  let executable: String?
  let resolved: String?
  let problem: String?
  let path_prepend: [String]
  let node: String?
}
struct Discovery: Decodable {
  struct Candidate: Decodable {
    struct Probe: Decodable { let status: String }
    let launch: Launch
    let search_dir: String?
    let requires_pin: Bool
    let probe: Probe
  }
  let candidates: [Candidate]
}
struct Check: Codable {
  let launch: Launch
  let verification: Verification?
  let authentication: String?
  let action: String
  let can_update: Bool
  let manual_reason: String?
}
struct Plan: Decodable {
  struct Decision: Decodable { let automatic: Bool }
  let plan: Decision
  let executable: String?
  let method: String?
  let target_key: String?
}
struct Update: Decodable { let after: Verification }

func report<T: Encodable>(_ value: T, code: Int32) -> Never {
  if let data = try? JSONEncoder().encode(value) {
    FileHandle.standardOutput.write(data + Data([10]))
    exit(code)
  }
  exit(2)
}

func reportNative(_ json: Data, code: Int32) -> Never {
  FileHandle.standardOutput.write(json)
  exit(code)
}

func demo() throws -> Never {
  var args = CommandLine.arguments.dropFirst()
  guard let path = args.popFirst(), path.hasPrefix("/"),
    let agent = args.popFirst(), !agent.hasPrefix("-")
  else { throw Failure(error: "usage") }
  var externalLogin = false
  var loginTimeout: Int?
  var update = false
  var firstWorking = false
  var search = [String]()
  var requirements = [String]()
  var remembered = [String]()
  while let argument = args.popFirst() {
    switch argument {
    case "--external-login" where !externalLogin: externalLogin = true
    case "--login-timeout-ms" where loginTimeout == nil:
      guard let value = args.popFirst(), let ms = Int(value), (1...86400000).contains(ms) else {
        throw Failure(error: "usage")
      }
      loginTimeout = ms
    case "--update" where !update: update = true
    case "--first-working" where !firstWorking: firstWorking = true
    case "--minimum", "--remembered-launcher", "--search-dir":
      guard let value = args.popFirst(), !value.hasPrefix("-") else {
        throw Failure(error: "usage")
      }
      if argument == "--minimum" {
        requirements += [argument, value]
      } else if argument == "--search-dir" {
        search += [argument, value]
      } else {
        remembered += [argument, value]
      }
    default: throw Failure(error: "usage")
    }
  }
  if externalLogin ? (update || firstWorking || !requirements.isEmpty) : loginTimeout != nil {
    throw Failure(error: "usage")
  }
  let cancellation = Cancellation()
  let signals = [SIGINT, SIGTERM].map { number -> DispatchSourceSignal in
    signal(number, SIG_IGN)
    let source = DispatchSource.makeSignalSource(signal: number, queue: .global())
    source.setEventHandler { if !cancellation.cancel() { exit(130) } }
    source.resume()
    return source
  }
  defer { signals.forEach { $0.cancel() } }
  let client = Maintenance(
    cancellation: cancellation, binary: URL(fileURLWithPath: path),
    environment: ProcessInfo.processInfo.environment)
  guard try client.run(Version.self, ["--version"]).value.protocol_version == 2 else {
    throw Failure(error: "incompatible_protocol")
  }
  let supported = try client.run(Capabilities.self, ["capabilities", agent]).value.operations
  if externalLogin {
    guard supported.contains("login-plan"), supported.contains("auth-status") else {
      throw Failure(error: "unsupported")
    }
    try client.externalLogin(agent, search: search, remembered: remembered, timeout: loginTimeout ?? 300000)
  }
  let needed = update ? ["check", "plan", "update"] : ["check"]
  guard needed.allSatisfy(supported.contains) else { throw Failure(error: "unsupported") }
  if firstWorking {
    // First use only. Never let a saved selection fall through to a new copy.
    guard remembered.isEmpty else { throw Failure(error: "usage") }
    guard supported.contains("discover") else { throw Failure(error: "unsupported") }
    let inventory = try client.run(
      Discovery.self, ["discover", agent, "--probe", "--total-timeout-ms", "30000"] + search)
    guard let choice = inventory.value.candidates.first(where: {
      $0.probe.status == "ok" && (!$0.requires_pin || $0.search_dir == nil)
    }), let path = choice.launch.executable else {
      reportNative(inventory.json, code: 1)
    }
    if let directory = choice.search_dir {
      search = ["--search-dir", directory] + search
      show("Restore with --search-dir \(directory.debugDescription) --remembered-launcher \(path.debugDescription)")
    }
    remembered = ["--remembered-launcher", path]
  }
  let check = ["check", agent] + requirements + search
  let initial = try client.run(Check.self, check + remembered)
  let status = initial.value
  guard update else { reportNative(initial.json, code: 0) }
  guard status.can_update, let launcher = status.launch.executable,
    let current = status.verification?.installation
  else { reportNative(initial.json, code: 1) }

  let guardArgs = ["--remembered-launcher", launcher]
  let plan = try client.run(Plan.self, ["plan", agent] + search + guardArgs).value
  guard plan.executable == launcher, plan.plan.automatic,
    let key = plan.target_key, !key.isEmpty
  else { throw Failure(error: "manual_required") }
  show(
    "Update \(launcher.debugDescription) (\(current.version)) via \(plan.method ?? "unknown")? Type yes to confirm."
  )
  guard readLine() == "yes" else { reportNative(initial.json, code: 0) }
  let result = try client.run(
    Update.self, ["update", agent, "--expect-target", key] + requirements + search)
  guard result.value.after.installation.executable == launcher else {
    throw Failure(error: "target_changed")
  }
  let next = try client.run(Check.self, check + guardArgs)
  guard let verified = next.value.verification,
    verified.installation.version == result.value.after.installation.version
  else {
    throw Failure(error: "verification_failed")
  }
  reportNative(next.json, code: result.code)
}

signal(SIGPIPE, SIG_IGN)
do {
  try demo()
} catch let native as NativeFailure {
  if native.failure.reason == "unconfirmed" {
    show("Cleanup could not be confirmed. Do not retry automatically.")
  }
  reportNative(native.json, code: 1)
} catch let failure as Failure {
  report(failure, code: 1)
} catch {
  report(Failure(error: "transport_error"), code: 2)
}

import Foundation
import AgentCLIMaintenance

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

func demo() async throws -> Never {
  var args = CommandLine.arguments.dropFirst()
  guard let path = args.popFirst(), path.hasPrefix("/"),
    let agent = args.popFirst(), !agent.hasPrefix("-")
  else { throw Failure(error: "usage") }
  var externalLogin = false
  var loginTimeout: Int?
  var update = false
  var firstWorking = false
  var search = [String]()
  var requirements = Requirements()
  var remembered: String?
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
        guard requirements.minimum == nil else { throw Failure(error: "usage") }
        requirements.minimum = value
      } else if argument == "--search-dir" {
        search.append(value)
      } else {
        guard remembered == nil else { throw Failure(error: "usage") }
        remembered = value
      }
    default: throw Failure(error: "usage")
    }
  }
  if externalLogin ? (update || firstWorking || requirements.minimum != nil) : loginTimeout != nil {
    throw Failure(error: "usage")
  }
  guard let provider = Provider(rawValue: agent) else { throw Failure(error: "unsupported") }
  let client = MaintenanceClient(executable: URL(fileURLWithPath: path))
  var selection = Selection(provider, searchDirs: search, rememberedLauncher: remembered)
  let supported = try await client.capabilities(provider).operations
  if externalLogin {
    guard supported.contains(.loginPlan), supported.contains(.authStatus) else { throw Failure(error: "unsupported") }
    try await client.externalLogin(selection, timeout: loginTimeout ?? 300000)
  }
  if update && !(supported.contains(.plan) && supported.contains(.update)) { throw Failure(error: "unsupported") }
  if firstWorking {
    guard remembered == nil else { throw Failure(error: "usage") }
    let inventory = try await client.discover(provider, searchDirs: search, probe: true, timeouts: .init(total: 30000))
    guard let choice = inventory.value.candidates.first(where: {
      $0.probe.status == .ok && (!$0.requiresPin || $0.searchDir == nil)
    }), let path = choice.launch.executable else { reportNative(inventory.json, code: 1) }
    selection = try Selection(provider, candidate: choice, searchDirs: search)
    if let directory = choice.searchDir {
      show("Restore with --search-dir \(directory.debugDescription) --remembered-launcher \(path.debugDescription)")
    }
  }
  let initial = try await client.check(selection, requirements: requirements)
  let status = initial.value
  guard update else { reportNative(initial.json, code: 0) }
  guard status.canUpdate, let launcher = status.launch.executable,
    let current = status.verification?.installation
  else { reportNative(initial.json, code: 1) }

  let bound = Selection(provider, searchDirs: selection.searchDirs, rememberedLauncher: launcher)
  let plan = try await client.updatePlan(bound)
  guard plan.executable == launcher, plan.plan.automatic, plan.targetKey?.isEmpty == false
  else { throw Failure(error: "manual_required") }
  show("Update \(launcher.debugDescription) (\(current.version)) via \(plan.method?.rawValue ?? "unknown")? Type yes to confirm.")
  guard try confirmed() else { reportNative(initial.json, code: 0) }
  let result = try await client.update(bound, plan: plan, requirements: requirements) { event in
    show("progress \(event.phase.rawValue.debugDescription)")
  }
  guard result.value.after.installation.executable == launcher else { throw Failure(error: "target_changed") }
  let next = try await client.check(bound, requirements: requirements)
  guard next.value.verification?.installation.version == result.value.after.installation.version
  else { throw Failure(error: "verification_failed") }
  reportNative(next.json, code: result.exitCode)
}

signal(SIGPIPE, SIG_IGN)
let worker = Task.detached { () -> Void in
  do {
    try await demo()
  } catch let MaintenanceError.native(error, json) {
    if error.reason == .unconfirmed { show("Cleanup could not be confirmed. Do not retry automatically.") }
    reportNative(json, code: 1)
  } catch let failure as Failure {
    report(failure, code: 1)
  } catch MaintenanceError.unsupported {
    report(Failure(error: "unsupported"), code: 1)
  } catch MaintenanceError.incompatibleProtocol {
    report(Failure(error: "incompatible_protocol"), code: 1)
  } catch is CancellationError {
    report(Failure(error: "shutdown", reason: "stopping"), code: 1)
  } catch {
    report(Failure(error: "transport_error"), code: 2)
  }
}
let signals = [SIGINT, SIGTERM].map { number -> DispatchSourceSignal in
  signal(number, SIG_IGN)
  let source = DispatchSource.makeSignalSource(signal: number, queue: .global())
  // The global dispatch queue cannot inherit the top-level main actor.
  source.setEventHandler { @Sendable [worker] in worker.cancel() }
  source.resume()
  return source
}
await worker.value
signals.forEach { $0.cancel() }

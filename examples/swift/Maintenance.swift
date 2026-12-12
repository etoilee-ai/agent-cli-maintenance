import Dispatch
import Foundation

#if canImport(Darwin)
  import Darwin
#else
  import Glibc
#endif

struct Failure: Error, Codable {
  let error: String
  var reason: String? = nil
  var launcher_change: Change? = nil
  struct Change: Codable {
    let remembered: String
    let selected: String?
    let reason: String
  }
}

private struct Progress: Decodable { let phase: String }

func show(_ text: String) {
  FileHandle.standardError.write(Data((text + "\n").utf8))
}

// Drain stderr concurrently with stdout. Only display protocol events.
private func drain(_ stream: FileHandle) {
  var line = Data()
  var overflow = false
  while true {
    let bytes = stream.availableData
    if bytes.isEmpty { return }
    for byte in bytes {
      if byte == 10 {
        if !overflow, let event = try? JSONDecoder().decode(Progress.self, from: line) {
          show("progress \(event.phase.debugDescription)")
        }
        line.removeAll(keepingCapacity: true)
        overflow = false
      } else if line.count < 65536 {
        line.append(byte)
      } else {
        overflow = true
      }
    }
  }
}

// One signal subscription per demo process. A desktop Cancel button can call
// cancel() directly. The serial queue protects the active pipe and sticky state.
final class Cancellation: @unchecked Sendable {
  private let queue = DispatchQueue(label: "demo.cancel")
  private var active: FileHandle?
  private var stopped = false
  private var external = false

  var isCancelled: Bool { queue.sync { stopped } }

  // Keep the host alive on signals until the external process group is reaped.
  func withExternalChild(_ body: () throws -> Void) throws {
    try queue.sync {
      guard !stopped else { throw Failure(error: "shutdown", reason: "stopping") }
      external = true
    }
    defer { queue.sync { external = false } }
    try body()
  }

  func attach(_ pipe: FileHandle) throws {
    try queue.sync {
      guard !stopped else { throw Failure(error: "shutdown", reason: "stopping") }
      active = pipe
    }
  }

  func detach() {
    queue.sync {
      try? active?.close()
      active = nil
    }
  }

  func cancel() -> Bool {
    queue.sync {
      guard !stopped else { return active != nil || external }
      stopped = true
      if external { return true }
      guard let active else { return false }
      try? active.write(contentsOf: Data("cancel\n".utf8))
      return true
    }
  }
}

// Retain the validated JSON alongside the subset decoded for host decisions.
struct NativeFailure: Error {
  let failure: Failure
  let json: Data
}

struct Maintenance {
  let cancellation: Cancellation
  let binary: URL
  let environment: [String: String]

  // Blocking adapter. Use a worker queue in an app. The standalone demo owns signals.
  func run<T: Decodable>(_ type: T.Type, _ args: [String]) throws -> (
    value: T, code: Int32, json: Data
  ) {
    let process = Process()
    let input = Pipe()
    let output = Pipe()
    let events = Pipe()
    process.executableURL = binary
    process.arguments = args + ["--cancel-stdin"]
    process.environment = environment
    process.standardInput = input
    process.standardOutput = output
    process.standardError = events

    try cancellation.attach(input.fileHandleForWriting)
    defer { cancellation.detach() }
    try process.run()
    let finished = DispatchGroup()
    DispatchQueue.global().async(group: finished) { drain(events.fileHandleForReading) }
    var data = Data()
    let limit = 1024 * 1024
    while true {
      let chunk = output.fileHandleForReading.availableData
      if chunk.isEmpty { break }
      if data.count <= limit { data.append(chunk) }
    }
    process.waitUntilExit()
    finished.wait()
    guard process.terminationReason == .exit, data.count <= limit else {
      throw Failure(error: "transport_error")
    }
    let code = process.terminationStatus
    let decoder = JSONDecoder()
    if let failure = try? decoder.decode(Failure.self, from: data) {
      guard code != 0 else { throw Failure(error: "transport_error") }
      throw NativeFailure(failure: failure, json: data)
    }
    // update can exit 1 with valid verification facts.
    guard code == 0 || (args.first == "update" && code == 1) else {
      throw Failure(error: "transport_error")
    }
    return (try decoder.decode(type, from: data), code, data)
  }
}

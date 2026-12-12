import Foundation
#if canImport(Darwin)
  import Darwin
#else
  import Glibc
#endif

// This host supports browser-based login only. Product-specific I/O belongs here.
struct LoginCommand: Decodable {
  let program: String
  let args: [String]
  let cwd: String
  let path_prepend: [String]
  let path_append: [String]

  func execute(_ environment: [String: String], _ search: [String],
               _ cancellation: Cancellation, _ timeout: Int) throws {
    var env = environment
    let original = (env["PATH"] ?? "").split(separator: ":").filter { $0.hasPrefix("/") }
    let dirs = path_prepend + search + original.map(String.init) + path_append
    guard program.hasPrefix("/"), cwd.hasPrefix("/"), !cwd.utf8.contains(0), !args.isEmpty,
      dirs.allSatisfy({ $0.hasPrefix("/") && !$0.contains(":") })
    else { throw Failure(error: "invalid_plan") }
    env["PATH"] = dirs.joined(separator: ":")
    env["HOME"] = cwd
    env["USERPROFILE"] = cwd
    guard !cancellation.isCancelled else { throw Failure(error: "shutdown", reason: "stopping") }
    let pid = try spawn(env)
    try supervise(pid, cancellation, DispatchTime.now() + .milliseconds(timeout))
  }

  private func spawn(_ env: [String: String]) throws -> pid_t {
    func check(_ result: Int32) throws {
      if result != 0 { throw Failure(error: "login_spawn_failed") }
    }

    #if canImport(Darwin)
      var actions: posix_spawn_file_actions_t?
      var attributes: posix_spawnattr_t?
    #else
      var actions = posix_spawn_file_actions_t()
      var attributes = posix_spawnattr_t()
    #endif
    try check(posix_spawn_file_actions_init(&actions))
    defer { posix_spawn_file_actions_destroy(&actions) }
    try check(posix_spawnattr_init(&attributes))
    defer { posix_spawnattr_destroy(&attributes) }

    try check(posix_spawn_file_actions_addchdir_np(&actions, cwd))
    for fd in [STDIN_FILENO, STDOUT_FILENO, STDERR_FILENO] {
      try check(posix_spawn_file_actions_addopen(&actions, fd, "/dev/null", O_RDWR, 0))
    }
    var flags = Int16(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK)
    #if canImport(Darwin)
      flags |= Int16(POSIX_SPAWN_CLOEXEC_DEFAULT)
    #else
      try check(posix_spawn_file_actions_addclosefrom_np(&actions, 3))
    #endif
    var defaults = sigset_t()
    sigemptyset(&defaults)
    try check(posix_spawnattr_setsigmask(&attributes, &defaults))
    for number in [SIGINT, SIGTERM, SIGPIPE] { sigaddset(&defaults, number) }
    try check(posix_spawnattr_setsigdefault(&attributes, &defaults))
    try check(posix_spawnattr_setpgroup(&attributes, 0))
    try check(posix_spawnattr_setflags(&attributes, flags))

    // Pass literal argv and envp, with no shell or command-line quoting.
    var strings = [UnsafeMutablePointer<CChar>]()
    defer { for pointer in strings { free(pointer) } }
    func copy(_ value: String) throws -> UnsafeMutablePointer<CChar>? {
      guard !value.utf8.contains(0), let pointer = strdup(value) else {
        throw Failure(error: "login_spawn_failed")
      }
      strings.append(pointer)
      return pointer
    }
    let argv = try ([program] + args).map(copy) + [nil]
    let envp = try env.map { try copy("\($0.key)=\($0.value)") } + [nil]
    var pid: pid_t = 0
    try check(posix_spawn(&pid, program, &actions, &attributes, argv, envp))
    return pid
  }

  private func supervise(_ pid: pid_t, _ cancellation: Cancellation, _ deadline: DispatchTime) throws {
    let unconfirmed = Failure(error: "shutdown", reason: "unconfirmed")
    var failure: Failure?
    // Keep the group leader waitable until the last group signal to prevent PID reuse.
    while true {
      var info = siginfo_t()
      if waitid(P_PID, id_t(pid), &info, WEXITED | WNOHANG | WNOWAIT) != 0 {
        if errno == EINTR && !cancellation.isCancelled && DispatchTime.now() < deadline { continue }
        if errno == ECHILD { throw unconfirmed }
        failure = unconfirmed
        break
      }
      if info.si_signo != 0 { break }
      if cancellation.isCancelled {
        failure = Failure(error: "shutdown", reason: "stopping")
        break
      }
      if DispatchTime.now() >= deadline {
        failure = Failure(error: "timeout")
        break
      }
      Thread.sleep(forTimeInterval: 0.025)
    }

    if failure != nil && killpg(pid, SIGTERM) == 0 {
      Thread.sleep(forTimeInterval: 0.25)
    }
    // Also stop helpers that outlive a normal exit. Never signal a reaped group.
    // macOS may deny a signal transiently during teardown. Like the Rust
    // supervisor, require both a reaped leader and an absent group below.
    _ = killpg(pid, SIGKILL)
    let cleanup = DispatchTime.now() + .seconds(5)
    var reaped = false
    repeat {
      if !reaped {
        let result = waitpid(pid, nil, WNOHANG)
        if result < 0 && errno != EINTR { throw unconfirmed }
        reaped = result == pid
      }
      if reaped && killpg(pid, 0) != 0 && errno == ESRCH {
        if let failure { throw failure }
        return
      }
      Thread.sleep(forTimeInterval: 0.025)
    } while DispatchTime.now() < cleanup
    throw unconfirmed
  }
}

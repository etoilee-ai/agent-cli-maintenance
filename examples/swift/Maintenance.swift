import Foundation

struct Failure: Error, Codable {
  let error: String
  var reason: String? = nil
}

func show(_ text: String) {
  FileHandle.standardError.write(Data((text + "\n").utf8))
}

// This demo owns stdin. Remain cancellable while the user decides.
func confirmed() throws -> Bool {
  var response = [UInt8]()
  var input = pollfd(fd: STDIN_FILENO, events: Int16(POLLIN), revents: 0)
  while response.count <= 3 {
    try Task.checkCancellation()
    let result = poll(&input, 1, 100)
    if result == 0 || (result < 0 && errno == EINTR) { continue }
    var byte: UInt8 = 0
    guard result > 0, read(STDIN_FILENO, &byte, 1) == 1 else { return false }
    if byte == 10 { return response == Array("yes".utf8) }
    response.append(byte)
  }
  return false
}

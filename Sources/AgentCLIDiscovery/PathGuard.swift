#if canImport(Darwin)
import Darwin
import Foundation

/// Security must see the real bundle hierarchy, including external signed plists.
/// Keep each directory and the executable open, watching for transient renames
/// or removal during both Security lookups. Ignore unrelated sibling writes.
final class PathGuard {
    private let queue = kqueue()
    private var descriptors: [Int32] = []

    init?(_ url: URL, expected: FileIdentity, executable: Bool = true) {
        guard queue >= 0, let resolved = realpath(url.path, nil) else { return nil }
        defer { free(resolved) }
        let path = String(cString: resolved)
        // Foundation can expose the system aliases /var and /tmp.
        guard path == url.path || (path == "/private" + url.path &&
            (url.path.hasPrefix("/var/") || url.path.hasPrefix("/tmp/"))) else { return nil }
        let components = path.split(separator: "/")
        var parent = AT_FDCWD
        for index in components.indices {
            let file = index == components.index(before: components.endIndex)
            let flags = O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK | (file ? O_RDONLY : O_DIRECTORY | O_EVTONLY)
            var name = String(components[index])
            if index == components.startIndex { name = "/" + name }
            let fd = openat(parent, name, flags)
            guard fd >= 0 else { return nil }
            descriptors.append(fd)
            var event = kevent64_s()
            event.ident = UInt64(fd)
            event.filter = Int16(EVFILT_VNODE)
            event.flags = UInt16(EV_ADD | EV_CLEAR)
            event.fflags = UInt32(NOTE_RENAME | NOTE_DELETE | NOTE_REVOKE)
            if file { event.fflags |= UInt32(NOTE_WRITE | NOTE_ATTRIB | NOTE_LINK) }
            guard kevent64(queue, &event, 1, nil, 0, 0, nil) == 0 else { return nil }
            // A rename before registration would leave us monitoring a displaced
            // directory. Confirm each entry against its already watched parent.
            var opened = stat()
            var live = stat()
            guard fstat(fd, &opened) == 0,
                  fstatat(parent, name, &live, AT_SYMLINK_NOFOLLOW) == 0,
                  opened.st_dev == live.st_dev, opened.st_ino == live.st_ino else { return nil }
            parent = fd
        }
        guard FileIdentity(descriptor: parent) == expected, FileIdentity(url, executable: executable) == expected,
              unchanged else { return nil }
    }

    var unchanged: Bool {
        var event = kevent64_s()
        var immediate = timespec()
        return kevent64(queue, nil, 0, &event, 1, 0, &immediate) == 0
    }

    deinit {
        if queue >= 0 { _ = close(queue) }
        for fd in descriptors { _ = close(fd) }
    }
}
#endif

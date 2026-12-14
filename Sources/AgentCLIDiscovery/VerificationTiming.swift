import Foundation

// Internal benchmark only. A worker owns the recorder and returns a numeric snapshot.
struct VerificationTiming: Sendable {
    enum Phase: String, CaseIterable, Sendable {
        case queue, identity, pathGuard, metadata, plistGuard
        case codeCreation, requirementCreation, validity, version, finalChecks
    }
    var nanoseconds: [Phase: UInt64] = [:]
    var validityCalls = 0

    final class Recorder {
        private(set) var snapshot = VerificationTiming()
        private var last: UInt64

        init(submitted: UInt64) {
            last = submitted
            mark(.queue)
        }

        func start() { last = DispatchTime.now().uptimeNanoseconds }

        func mark(_ phase: Phase) {
            let now = DispatchTime.now().uptimeNanoseconds
            snapshot.nanoseconds[phase, default: 0] += now - last
            if phase == .validity { snapshot.validityCalls += 1 }
            last = now
        }
    }
}

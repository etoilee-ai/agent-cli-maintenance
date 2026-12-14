import AgentCLIDiscovery
import Foundation

/// One settings panel owns this task. The status is for display only.
@MainActor
final class ClaudeSelection {
    enum Status { case idle, checking, verified, unavailable }
    private(set) var status: Status = .idle
    private var active: (path: String, id: UUID, task: Task<Void, Never>)?

    func select(_ path: String) {
        // Swift String equality folds canonically equivalent Unicode spellings.
        if let active, active.path.utf8.elementsEqual(path.utf8) { return }
        clear()
        status = .checking
        let id = UUID()
        let task = Task { [weak self] in
            let verified = (try? await Self.check(path)) == true
            // An old A must not publish or clear the new A after A → B → A.
            guard let self, self.active?.id == id, !Task.isCancelled else { return }
            self.active = nil
            self.status = verified ? .verified : .unavailable
        }
        active = (path, id, task)
    }

    // Call on dismissal, deselection or suspected replacement, even at the same path.
    func clear() {
        active?.task.cancel()
        active = nil
        status = .idle
    }

    deinit { active?.task.cancel() }

    private nonisolated static func check(_ path: String) async throws -> Bool {
        let slots = try await DesktopDiscovery().discover(.claudeCode)
        guard let selected = slots.first(where: { $0.executable.path.utf8.elementsEqual(path.utf8) }),
              let evidence = try await DesktopDiscovery.verifyNative(selected)
        else { return false }
        return evidence.managedBy == .claude && evidence.isCurrent
    }
}

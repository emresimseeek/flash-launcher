import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// Fires scheduled work only when the test advances the clock.
@MainActor
final class ManualScheduler: Scheduler {
    final class Item: ScheduledWork {
        let due: Duration
        // Dropped on cancel, as a cancelled task drops its closure.
        var work: (@MainActor () -> Void)?
        var isCancelled: Bool { work == nil }

        init(due: Duration, work: @escaping @MainActor () -> Void) {
            self.due = due
            self.work = work
        }

        func cancel() { work = nil }
    }

    private(set) var now: Duration = .zero
    private(set) var items: [Item] = []

    func schedule(after delay: Duration, _ work: @escaping @MainActor () -> Void) -> any ScheduledWork {
        let item = Item(due: now + delay, work: work)
        items.append(item)
        return item
    }

    var pending: Int { items.filter { !$0.isCancelled }.count }

    func advance(by delta: Duration) {
        now += delta
        let due = items.filter { !$0.isCancelled && $0.due <= now }
        items.removeAll { $0.isCancelled || $0.due <= now }
        for item in due {
            item.work?()
        }
    }
}

@MainActor
final class FakePerformer: ActionPerformer {
    private(set) var opened: [String] = []
    private(set) var urls: [URL] = []
    private(set) var revealed: [[URL]] = []
    var nextError: (any Error)?
    var opensURLs = true

    func openApplication(at path: String, completion: @escaping @MainActor @Sendable ((any Error)?) -> Void) {
        opened.append(path)
        let error = nextError
        nextError = nil
        completion(error)
    }

    func open(_ url: URL) -> Bool {
        urls.append(url)
        return opensURLs
    }

    func reveal(_ urls: [URL]) {
        revealed.append(urls)
    }
}

@MainActor
final class RecordingAnnouncer: Announcer {
    private(set) var spoken: [String] = []
    func announce(_ text: String) { spoken.append(text) }
}

@MainActor
final class FakeRegistrar: HotKeyRegistrar {
    struct Call: Equatable {
        var isRegistration: Bool
        var keyCode: UInt32
        var modifiers: UInt32
        var options: UInt32
    }

    private(set) var handlers: [UInt32: @MainActor (HotKeyPress) -> Void] = [:]
    private var nextID: UInt32 = 1
    private(set) var calls: [Call] = []
    /// Statuses for the next registrations, in order; `noErr` when empty.
    var scripted: [OSStatus] = []
    private var live: [ObjectIdentifier: Call] = [:]

    func register(keyCode: UInt32, modifiers: UInt32, options: UInt32) -> (status: OSStatus, token: HotKeyToken?) {
        let call = Call(isRegistration: true, keyCode: keyCode, modifiers: modifiers, options: options)
        calls.append(call)
        let status = scripted.isEmpty ? noErr : scripted.removeFirst()
        guard status == noErr else { return (status, nil) }
        let token = HotKeyToken(ref: nil, id: nextID)
        nextID += 1
        live[ObjectIdentifier(token)] = call
        tokens.append(token)
        return (status, token)
    }

    private var tokens: [HotKeyToken] = []

    func unregister(_ token: HotKeyToken) -> OSStatus {
        var call =
            live.removeValue(forKey: ObjectIdentifier(token))
            ?? Call(isRegistration: false, keyCode: 0, modifiers: 0, options: 0)
        call.isRegistration = false
        calls.append(call)
        return noErr
    }

    func setHandler(_ handler: (@MainActor (HotKeyPress) -> Void)?, forID id: UInt32) {
        handlers[id] = handler
    }

    /// Fires registration `id` as Carbon would.
    func fire(id: UInt32) {
        handlers[id]?(HotKeyPress(handlerTime: uptimeNanoseconds(), id: id))
    }

    /// The handler ids of the live registrations, sorted ascending.
    func liveIDs() -> [UInt32] { handlers.keys.sorted() }

    var registrations: [Call] { calls.filter(\.isRegistration) }
    var unregistrations: [Call] { calls.filter { !$0.isRegistration } }
}

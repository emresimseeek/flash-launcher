import AppKit
import CoreGraphics
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// Records every key the injector posts, with an optional clock and held modifiers.
final class RecordingPoster: InjectorPoster, @unchecked Sendable {
    struct Posted: Equatable {
        var key: UInt16
        var down: Bool
        var unicode: [UInt16]?
        var flags: CGEventFlags
    }

    private struct State {
        var stored: [Posted] = []
        var intervals: [TimeInterval] = []
        var heldPolls = 0
        var held: CGEventFlags = .maskShift
    }

    private let state = Mutex(State())
    /// Runs before each post (a test moves the abort generation from here).
    var beforePost: ((Int) -> Void)?

    /// Modifiers stay down for this many polls.
    var heldPolls: Int {
        get { state.withLock { $0.heldPolls } }
        set { state.withLock { $0.heldPolls = newValue } }
    }

    var held: CGEventFlags {
        get { state.withLock { $0.held } }
        set { state.withLock { $0.held = newValue } }
    }

    func post(virtualKey: UInt16, keyDown: Bool, unicode: [UInt16]?, flags: CGEventFlags) {
        let index = state.withLock { $0.stored.count }
        beforePost?(index)
        state.withLock {
            $0.stored.append(Posted(key: virtualKey, down: keyDown, unicode: unicode, flags: flags))
        }
    }

    func heldModifiers() -> CGEventFlags {
        state.withLock { state in
            guard state.heldPolls > 0 else { return [] }
            state.heldPolls -= 1
            return state.held
        }
    }

    func setSuppressionInterval(_ seconds: TimeInterval) {
        state.withLock { $0.intervals.append(seconds) }
    }

    var posted: [Posted] { state.withLock { $0.stored } }
    var suppression: [TimeInterval] { state.withLock { $0.intervals } }
}

/// A pasteboard for the watcher and the welcome window. `strict` fails the test on any content read:
/// a test sets it where nothing past the types may be read.
@MainActor
final class FakeClipboard: ClipboardSource, WelcomeClipboard {
    var changeCount = 1
    var accessBehavior = PasteboardBehavior.alwaysAllow
    /// Each item's types and data.
    var items: [[String: Data]] = []
    var fileList: [String]?
    var isStrict = false
    /// Reads of content, by type.
    private(set) var contentReads: [String] = []
    /// What the behaviour becomes right after the next content read (an alert would move it).
    var behaviorAfterRead: Int?
    var nilFor: Set<String> = []

    func set(_ types: [String: Data]...) {
        items = types
        changeCount += 1
    }

    func setText(_ text: String, extra: [String: Data] = [:]) {
        var item = extra
        item[NSPasteboard.PasteboardType.string.rawValue] = Data(text.utf8)
        set(item)
    }

    func itemTypes() -> [[String]] {
        items.map { $0.keys.sorted() }
    }

    private func read(_ type: String) {
        if isStrict, type != ClipMarkers.source {
            Issue.record("content read past the types: \(type)")
        }
        contentReads.append(type)
        if let after = behaviorAfterRead {
            accessBehavior = after
            behaviorAfterRead = nil
        }
    }

    func string(forType type: String) -> String? {
        read(type)
        if nilFor.contains(type) { return nil }
        return items.first { $0[type] != nil }.flatMap { $0[type] }.map { String(decoding: $0, as: UTF8.self) }
    }

    func data(forType type: String) -> Data? {
        read(type)
        if nilFor.contains(type) { return nil }
        return items.first { $0[type] != nil }?[type]
    }

    func filePaths() -> [String]? {
        read(NSPasteboard.PasteboardType.fileURL.rawValue)
        return fileList
    }

    var hasItems: Bool { !items.isEmpty }

    func readOnce() -> Bool {
        read("first")
        return !items.isEmpty
    }
}

/// Repeating timers the test fires by hand; it records what each was asked for.
@MainActor
final class ManualTimers: RepeatingTimers {
    final class Started: ScheduledWork {
        let interval: Duration
        let tolerance: Duration
        var tick: (@MainActor () -> Void)?
        var isCancelled = false

        init(interval: Duration, tolerance: Duration, tick: @escaping @MainActor () -> Void) {
            self.interval = interval
            self.tolerance = tolerance
            self.tick = tick
        }

        func cancel() {
            isCancelled = true
            tick = nil
        }
    }

    private(set) var started: [Started] = []
    var live: [Started] { started.filter { !$0.isCancelled } }

    func start(interval: Duration, tolerance: Duration, _ tick: @escaping @MainActor () -> Void) -> any ScheduledWork {
        let timer = Started(interval: interval, tolerance: tolerance, tick: tick)
        started.append(timer)
        return timer
    }

    func fire() {
        for timer in live { timer.tick?() }
    }
}

/// An observer that records its starts and stops and lets the test deliver events.
@MainActor
final class FakeKeyObserver: KeyObserver {
    private(set) var starts = 0
    private(set) var stops = 0
    private(set) var reenables = 0
    var failure: KeyObserverError?
    private var onEvent: (@Sendable (ObservedEvent) -> Void)?
    private var onStop: (@Sendable () -> Void)?
    var isRunning: Bool { onEvent != nil }
    var grantedMask: UInt64? { isRunning ? observedEventMask : nil }

    func start(
        onEvent: @escaping @Sendable (ObservedEvent) -> Void, onStop: @escaping @Sendable () -> Void
    ) throws(KeyObserverError) {
        starts += 1
        if let failure { throw failure }
        self.onEvent = onEvent
        self.onStop = onStop
    }

    func stop() {
        guard isRunning else { return }
        stops += 1
        onStop?()
        onEvent = nil
        onStop = nil
    }

    func reenable() { reenables += 1 }

    func deliver(_ event: ObservedEvent) { onEvent?(event) }
}

/// Change counts a test marks as Flash's own.
@MainActor
final class FakeOwnWrites: OwnPasteboardWrites {
    var counts: Set<Int> = []
    func isOwnWrite(_ changeCount: Int) -> Bool { counts.contains(changeCount) }
}

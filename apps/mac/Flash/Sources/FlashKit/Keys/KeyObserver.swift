import AppKit
import CoreGraphics
import Darwin
import Foundation
import Synchronization

/// Why an observer did not start.
public enum KeyObserverError: Error, Equatable, Sendable {
    /// `CGEventTapCreate` returned NULL.
    case tapNotCreated
    /// The tap exists but the system cleared its key-down bit: it would only see clicks. Carries the
    /// mask the system kept.
    case noKeyAccess(mask: UInt64)
}

/// Watches typed keys and clicks for snippet expansion. Two implementations stand behind it: the
/// listen-only event tap (shipped) and the AppKit global monitor (the named fallback); one constant
/// picks, and the two never run together. Started and stopped on the main thread.
@MainActor
public protocol KeyObserver: AnyObject {
    /// Starts delivering events to `onEvent` on the observer's one key thread; `onStop` runs on that
    /// thread right before the observer lets go of its source.
    func start(
        onEvent: @escaping @Sendable (ObservedEvent) -> Void, onStop: @escaping @Sendable () -> Void
    ) throws(KeyObserverError)
    func stop()
    /// Turns a tap the system disabled back on.
    func reenable()
    var isRunning: Bool { get }
    /// The mask the system kept for this observer's tap, for the timing line; nil without a tap.
    var grantedMask: UInt64? { get }
}

/// Which observer ships. The tap is proved on this Mac; the monitor exists for the day it is not.
public enum KeyObserverKind: String, Sendable {
    case tap
    case monitor
}

public let shippedKeyObserver = KeyObserverKind.tap

/// The events the tap asks for: key downs and the three mouse downs. No key-up, modifier or move
/// events: each would cost a callback and none changes a decision. Built with shifts because
/// `CGEventMaskBit` is a C macro Swift does not import.
public let observedEventMask: CGEventMask =
    (CGEventMask(1) << CGEventType.keyDown.rawValue) | (CGEventMask(1) << CGEventType.leftMouseDown.rawValue)
    | (CGEventMask(1) << CGEventType.rightMouseDown.rawValue) | (CGEventMask(1) << CGEventType.otherMouseDown.rawValue)

/// The key-down bit of a tap mask.
public let keyDownBit: CGEventMask = CGEventMask(1) << CGEventType.keyDown.rawValue

/// The installed taps of this process, as `CGGetEventTapList` reports them. Each call also resets
/// the min and max latencies to their averages (the header says so), which is what the typing-cost
/// step wants between its measurements.
public func ownEventTaps(pid: pid_t = getpid()) -> [CGEventTapInformation] {
    var count: UInt32 = 0
    guard CGGetEventTapList(0, nil, &count) == .success, count > 0 else { return [] }
    var list = [CGEventTapInformation](repeating: CGEventTapInformation(), count: Int(count))
    var filled: UInt32 = 0
    guard CGGetEventTapList(count, &list, &filled) == .success else { return [] }
    return list.prefix(Int(filled)).filter { $0.tappingProcess == pid }
}

private func makeListenTap(callback: CGEventTapCallBack, userInfo: UnsafeMutableRawPointer?) -> CFMachPort? {
    CGEvent.tapCreate(
        tap: .cgSessionEventTap, place: .headInsertEventTap, options: .listenOnly,
        eventsOfInterest: observedEventMask, callback: callback, userInfo: userInfo)
}

private func dropTap(_ port: CFMachPort) {
    CGEvent.tapEnable(tap: port, enable: false)
    CFMachPortInvalidate(port)
}

/// The listen-only session tap on its own thread and run loop.
///
/// Listen-only, because an active tap that stops answering can hold every key on the system; a
/// listener "receives events but cannot modify or divert them", so a key reaches its app whatever
/// the callback does.
@MainActor
public final class EventTapObserver: KeyObserver {
    private static let stopWaitSeconds = 1

    private var context: TapContext?
    private let log: LogSink

    public init(log: LogSink) {
        self.log = log
    }

    public var isRunning: Bool { context?.isRunning == true }
    public var grantedMask: UInt64? { context?.mask }

    public func start(
        onEvent: @escaping @Sendable (ObservedEvent) -> Void, onStop: @escaping @Sendable () -> Void
    ) throws(KeyObserverError) {
        guard !isRunning else { return }
        let context = TapContext(onEvent: onEvent, onStop: onStop)
        // The thread holds the context for its whole life, so the callback's unretained pointer to it
        // can never outlive it.
        let thread = Thread { context.run() }
        thread.name = "flash.keys"
        thread.qualityOfService = .userInteractive
        thread.start()
        context.ready.wait()
        if let failure = context.failure {
            context.finished.wait()
            throw failure
        }
        self.context = context
    }

    public func reenable() {
        context?.perform { port in CGEvent.tapEnable(tap: port, enable: true) }
    }

    public func stop() {
        guard let context else { return }
        self.context = nil
        context.perform { [context] port in
            // One OTHER on the key thread before the tap goes, then the tap is turned off and its
            // port invalidated; "Releasing the mach port also releases the tap".
            context.onStop()
            dropTap(port)
            CFRunLoopStop(CFRunLoopGetCurrent())
        }
        if context.finished.wait(timeout: .now() + .seconds(Self.stopWaitSeconds)) == .timedOut {
            log.write(.warn, "keys: the key thread did not end within \(Self.stopWaitSeconds) s")
        }
    }
}

/// What the key thread owns: its callbacks, and the port and run loop once the tap exists. The
/// mutable values are written once on the key thread before `ready` is signalled and read after it,
/// so the semaphore orders them; unchecked Sendable for that reason.
final class TapContext: @unchecked Sendable {
    let onEvent: @Sendable (ObservedEvent) -> Void
    let onStop: @Sendable () -> Void
    let ready = DispatchSemaphore(value: 0)
    let finished = DispatchSemaphore(value: 0)
    private(set) var failure: KeyObserverError?
    private(set) var mask: UInt64?
    private var runLoop: CFRunLoop?
    private var port: CFMachPort?
    private let running = Atomic<Bool>(false)

    init(onEvent: @escaping @Sendable (ObservedEvent) -> Void, onStop: @escaping @Sendable () -> Void) {
        self.onEvent = onEvent
        self.onStop = onStop
    }

    var isRunning: Bool { running.load(ordering: .relaxed) }

    func run() {
        defer {
            running.store(false, ordering: .relaxed)
            finished.signal()
        }
        let info = Unmanaged.passUnretained(self).toOpaque()
        guard let port = makeListenTap(callback: eventTapCallback, userInfo: info) else {
            failure = .tapNotCreated
            ready.signal()
            return
        }
        // "the appropriate bits in the mask are cleared" when a tap may not see them: a tap made
        // without key access still exists with the mouse bits, so the mask is read back.
        let granted = ownEventTaps().first { $0.eventsOfInterest & observedEventMask != 0 }?.eventsOfInterest ?? 0
        guard granted & keyDownBit != 0, let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0)
        else {
            dropTap(port)
            failure = granted & keyDownBit == 0 ? .noKeyAccess(mask: granted) : .tapNotCreated
            ready.signal()
            return
        }
        let loop = CFRunLoopGetCurrent()
        CFRunLoopAddSource(loop, source, .commonModes)
        runLoop = loop
        self.port = port
        mask = granted
        running.store(true, ordering: .relaxed)
        ready.signal()
        CFRunLoopRun()
        CFRunLoopRemoveSource(loop, source, .commonModes)
    }

    /// On the key thread only.
    func deliver(_ type: CGEventType, _ event: CGEvent) {
        let kind: ObservedKind
        switch type {
        case .keyDown: kind = .keyDown
        case .leftMouseDown, .rightMouseDown, .otherMouseDown: kind = .mouseDown
        case .tapDisabledByTimeout: kind = .tapDisabledByTimeout
        case .tapDisabledByUserInput: kind = .tapDisabledByUserInput
        default: return
        }
        onEvent(ObservedEvent(kind: kind, event: event))
    }

    /// Runs `body` on the key thread's run loop.
    func perform(_ body: @escaping @Sendable (CFMachPort) -> Void) {
        guard let loop = runLoop, let port else { return }
        // The port is only used inside the block, which runs on the key thread that owns it.
        nonisolated(unsafe) let owned = port
        CFRunLoopPerformBlock(loop, CFRunLoopMode.commonModes.rawValue) { body(owned) }
        CFRunLoopWakeUp(loop)
    }
}

/// The C callback: it may not capture, so the context comes through `userInfo`. A listener's return
/// value is ignored by the system; the event is handed back unchanged anyway.
private func eventTapCallback(
    proxy: CGEventTapProxy, type: CGEventType, event: CGEvent, userInfo: UnsafeMutableRawPointer?
) -> Unmanaged<CGEvent>? {
    if let userInfo {
        Unmanaged<TapContext>.fromOpaque(userInfo).takeUnretainedValue().deliver(type, event)
    }
    return Unmanaged.passUnretained(event)
}

/// The fallback: AppKit's global monitor. Its handler runs on the main thread, so in this mode main
/// is the one key thread. "Key-related events may only be monitored if accessibility is enabled or
/// if your application is trusted for accessibility access", and it never sees events sent to
/// Flash itself.
@MainActor
public final class GlobalMonitorObserver: KeyObserver {
    private var monitor: Any?
    private var onStop: (@Sendable () -> Void)?
    private let install: @MainActor (@escaping @MainActor (NSEvent) -> Void) -> Any?
    private let remove: @MainActor (Any) -> Void

    public init(
        install: @escaping @MainActor (@escaping @MainActor (NSEvent) -> Void) -> Any? = { handler in
            NSEvent.addGlobalMonitorForEvents(
                matching: [.keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown]
            ) { event in MainActor.assumeIsolated { handler(event) } }
        },
        remove: @escaping @MainActor (Any) -> Void = { NSEvent.removeMonitor($0) }
    ) {
        self.install = install
        self.remove = remove
    }

    public var isRunning: Bool { monitor != nil }
    public var grantedMask: UInt64? { nil }

    public func start(
        onEvent: @escaping @Sendable (ObservedEvent) -> Void, onStop: @escaping @Sendable () -> Void
    ) throws(KeyObserverError) {
        guard monitor == nil else { return }
        self.onStop = onStop
        monitor = install { event in onEvent(Self.observed(event)) }
        if monitor == nil { throw .tapNotCreated }
    }

    public func stop() {
        guard let monitor else { return }
        onStop?()
        remove(monitor)
        self.monitor = nil
        onStop = nil
    }

    public func reenable() {}

    /// The same fields the tap reads, from the event's own CGEvent when it has one.
    static func observed(_ event: NSEvent) -> ObservedEvent {
        let kind: ObservedKind = event.type == .keyDown ? .keyDown : .mouseDown
        var observed =
            event.cgEvent.map { ObservedEvent(kind: kind, event: $0) }
            ?? ObservedEvent(kind: kind, keyCode: event.keyCode)
        // An event AppKit made itself may carry its text only on the NSEvent.
        if kind == .keyDown, observed.units.count == 0, let characters = event.characters {
            observed.units = KeyUnits(characters.utf16)
        }
        return observed
    }
}

/// The timing-mode tap proof: one listen-only session tap, made and read back from the tap list, then
/// removed. It never adds the tap to a run loop, so no event is delivered.
public func probeEventTap() -> String {
    guard
        let port = makeListenTap(
            callback: { _, _, event, _ in Unmanaged.passUnretained(event) }, userInfo: nil)
    else { return "tap probe created=0" }
    let entry = ownEventTaps().first
    let mask = entry?.eventsOfInterest ?? 0
    let enabled = entry?.enabled == true ? 1 : 0
    dropTap(port)
    return "tap mask=0x\(String(mask, radix: 16)) enabled=\(enabled) keydown=\(mask & keyDownBit != 0 ? 1 : 0)"
}

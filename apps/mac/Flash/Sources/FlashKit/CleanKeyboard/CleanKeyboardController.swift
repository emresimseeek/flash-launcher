import AppKit
import Carbon.HIToolbox
import CoreGraphics
import Foundation
import IOKit.hidsystem
import Synchronization

/// Why Clean Keyboard could not lock input.
public enum CleanKeyboardError: Error, Equatable, Sendable {
    case missingAccessibility
    case tapNotCreated
    case keyAccessCleared(mask: UInt64)
}

/// How Clean Keyboard mode left its locked state.
public enum CleanKeyboardUnlockReason: Equatable, Sendable {
    case shortcut
    case button
    case timeout
    case shutdown
}

/// Keyboard and media-key event types blocked while Clean Keyboard is active; mouse/trackpad
/// events remain unmasked so the user can always click Unlock.
public let cleanKeyboardBlockedMask: CGEventMask =
    (CGEventMask(1) << CGEventType.keyDown.rawValue)
    | (CGEventMask(1) << CGEventType.keyUp.rawValue)
    | (CGEventMask(1) << CGEventType.flagsChanged.rawValue)
    | (CGEventMask(1) << UInt64(NX_SYSDEFINED))

/// Core key bits an active blocking tap must retain after creation.
private let cleanKeyboardRequiredBits: CGEventMask =
    (CGEventMask(1) << CGEventType.keyDown.rawValue)
    | (CGEventMask(1) << CGEventType.keyUp.rawValue)
    | (CGEventMask(1) << CGEventType.flagsChanged.rawValue)

/// Fail-safe unlock shortcut check (`⌘⌃U`, ignoring CapsLock / Fn so stray lock states never trap
/// the user). Never inspects or logs any key content.
public enum CleanKeyboardCombo {
    public static let unlockKeyCode: UInt16 = UInt16(kVK_ANSI_U)
    public static let requiredModifiers: CGEventFlags = [.maskCommand, .maskControl]
    public static let checkedModifiers: CGEventFlags = [.maskCommand, .maskControl, .maskAlternate, .maskShift]

    public static func isUnlockEvent(
        type: CGEventType = .keyDown,
        keyCode: UInt16,
        flags: CGEventFlags,
        layoutUnlockKeyCode: UInt16 = unlockKeyCode
    ) -> Bool {
        guard type == .keyDown, keyCode == layoutUnlockKeyCode || keyCode == unlockKeyCode else { return false }
        return flags.intersection(checkedModifiers) == requiredModifiers
    }
}

/// True only for auxiliary media/control key events (`NX_SUBTYPE_AUX_CONTROL_BUTTONS`) so
/// unrelated system-defined events (such as auxiliary mouse buttons) pass through untouched.
func isCleanKeyboardMediaEvent(_ event: CGEvent) -> Bool {
    autoreleasepool {
        NSEvent(cgEvent: event)?.subtype.rawValue == Int16(NX_SUBTYPE_AUX_CONTROL_BUTTONS)
    }
}

/// Active event-blocking seam; swaps cleanly for recording mode and unit tests.
@MainActor
public protocol CleanKeyboardTap: AnyObject {
    func start(onUnlock: @escaping @Sendable () -> Void) throws(CleanKeyboardError)
    func stop()
}

/// Under `--system-runner record`, records `clean_keyboard on`/`off` without creating a live tap.
@MainActor
public final class RecordingCleanKeyboardTap: CleanKeyboardTap {
    private var started = false
    private let timingLine: @MainActor (String) -> Void

    public init(timingLine: @escaping @MainActor (String) -> Void) {
        self.timingLine = timingLine
    }

    public func start(onUnlock: @escaping @Sendable () -> Void) throws(CleanKeyboardError) {
        started = true
        timingLine("clean_keyboard on")
    }

    public func stop() {
        guard started else { return }
        started = false
        timingLine("clean_keyboard off")
    }
}

/// Active `.defaultTap` event tap installed strictly while Clean Keyboard is active and torn down
/// synchronously on unlock, timeout, or app termination.
@MainActor
public final class LiveCleanKeyboardTap: CleanKeyboardTap {
    private static let stopWaitSeconds = 1

    private var context: CleanKeyboardTapContext?
    private let log: LogSink

    public init(log: LogSink) {
        self.log = log
    }

    public func start(onUnlock: @escaping @Sendable () -> Void) throws(CleanKeyboardError) {
        guard context == nil else { return }
        let unlockKeyCode = KeyLayout().keyCode(for: "u", ansi: CleanKeyboardCombo.unlockKeyCode)
        let ctx = CleanKeyboardTapContext(unlockKeyCode: unlockKeyCode, onUnlock: onUnlock)
        let thread = Thread { ctx.run() }
        thread.name = "flash.clean_keyboard"
        thread.qualityOfService = .userInteractive
        thread.start()
        ctx.ready.wait()
        if let failure = ctx.failure {
            ctx.finished.wait()
            throw failure
        }
        self.context = ctx
    }

    public func stop() {
        guard let ctx = context else { return }
        context = nil
        ctx.stop()
        if ctx.finished.wait(timeout: .now() + .seconds(Self.stopWaitSeconds)) == .timedOut {
            log.write(.warn, "clean_keyboard: tap thread did not end within \(Self.stopWaitSeconds) s")
        }
    }
}

private final class CleanKeyboardTapContext: @unchecked Sendable {
    let unlockKeyCode: UInt16
    let onUnlock: @Sendable () -> Void
    let ready = DispatchSemaphore(value: 0)
    let finished = DispatchSemaphore(value: 0)
    private(set) var failure: CleanKeyboardError?
    private var runLoop: CFRunLoop?
    private var port: CFMachPort?
    private let stopping = Atomic<Bool>(false)
    private let unlockFired = Atomic<Bool>(false)

    init(unlockKeyCode: UInt16, onUnlock: @escaping @Sendable () -> Void) {
        self.unlockKeyCode = unlockKeyCode
        self.onUnlock = onUnlock
    }

    func run() {
        defer { finished.signal() }
        let info = Unmanaged.passUnretained(self).toOpaque()
        guard
            let port = CGEvent.tapCreate(
                tap: .cgSessionEventTap,
                place: .headInsertEventTap,
                options: .defaultTap,
                eventsOfInterest: cleanKeyboardBlockedMask,
                callback: cleanKeyboardTapCallback,
                userInfo: info
            )
        else {
            failure = .tapNotCreated
            ready.signal()
            return
        }
        let granted =
            ownEventTaps()
            .last { $0.options == .defaultTap && ($0.eventsOfInterest & cleanKeyboardBlockedMask) != 0 }?
            .eventsOfInterest ?? 0
        guard granted & cleanKeyboardRequiredBits == cleanKeyboardRequiredBits,
            let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0)
        else {
            CGEvent.tapEnable(tap: port, enable: false)
            CFMachPortInvalidate(port)
            failure =
                granted & cleanKeyboardRequiredBits != cleanKeyboardRequiredBits
                ? .keyAccessCleared(mask: granted)
                : .tapNotCreated
            ready.signal()
            return
        }
        let loop = CFRunLoopGetCurrent()
        CFRunLoopAddSource(loop, source, .commonModes)
        runLoop = loop
        self.port = port
        ready.signal()
        CFRunLoopRun()
        CFRunLoopRemoveSource(loop, source, .commonModes)
    }

    func stop() {
        stopping.store(true, ordering: .releasing)
        guard let loop = runLoop, let port else {
            return
        }
        nonisolated(unsafe) let ownedPort = port
        CFRunLoopPerformBlock(loop, CFRunLoopMode.commonModes.rawValue) {
            CGEvent.tapEnable(tap: ownedPort, enable: false)
            CFMachPortInvalidate(ownedPort)
            CFRunLoopStop(CFRunLoopGetCurrent())
        }
        CFRunLoopWakeUp(loop)
    }

    func handle(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if !stopping.load(ordering: .acquiring), let port {
                CGEvent.tapEnable(tap: port, enable: true)
            }
            return Unmanaged.passUnretained(event)
        }
        if type == .keyDown {
            let keyCode = UInt16(event.getIntegerValueField(.keyboardEventKeycode))
            if CleanKeyboardCombo.isUnlockEvent(
                keyCode: keyCode, flags: event.flags, layoutUnlockKeyCode: unlockKeyCode)
            {
                if !unlockFired.exchange(true, ordering: .acquiring) {
                    DispatchQueue.main.async { [onUnlock] in onUnlock() }
                }
            }
            return nil
        }
        if type == .keyUp || type == .flagsChanged {
            return nil
        }
        if type.rawValue == UInt32(NX_SYSDEFINED), isCleanKeyboardMediaEvent(event) {
            return nil
        }
        return Unmanaged.passUnretained(event)
    }
}

private func cleanKeyboardTapCallback(
    proxy: CGEventTapProxy,
    type: CGEventType,
    event: CGEvent,
    userInfo: UnsafeMutableRawPointer?
) -> Unmanaged<CGEvent>? {
    guard let userInfo else { return Unmanaged.passUnretained(event) }
    return Unmanaged<CleanKeyboardTapContext>.fromOpaque(userInfo).takeUnretainedValue().handle(type, event)
}

/// Manages the Clean Keyboard lock session, Accessibility preflight, active tap lifecycle,
/// floating HUD countdown, and fail-safe unlock paths.
@MainActor
public final class CleanKeyboardController {
    public static let autoUnlockSeconds = 300

    private let access: PostEventAccess
    private let tap: CleanKeyboardTap
    private let overlayHost: CleanKeyboardOverlayHost
    private let scheduler: Scheduler
    private let log: LogSink

    public private(set) var isLocked = false
    public private(set) var lastUnlockReason: CleanKeyboardUnlockReason?
    public let model = CleanKeyboardOverlayModel()
    public var onMissingAccessibility: (@MainActor () -> Void)?

    private var tickWork: (any ScheduledWork)?

    public init(
        access: PostEventAccess,
        tap: CleanKeyboardTap,
        overlayHost: CleanKeyboardOverlayHost,
        scheduler: Scheduler,
        log: LogSink
    ) {
        self.access = access
        self.tap = tap
        self.overlayHost = overlayHost
        self.scheduler = scheduler
        self.log = log
    }

    public func activate() {
        guard !isLocked else { return }
        guard access.canListen else {
            onMissingAccessibility?()
            return
        }
        do {
            try tap.start { [weak self] in
                Task { @MainActor in self?.unlock(reason: .shortcut) }
            }
        } catch {
            log.write(.warn, "clean_keyboard: tap could not start: \(error)")
            overlayHost.hide()
            onMissingAccessibility?()
            return
        }
        isLocked = true
        lastUnlockReason = nil
        model.remainingSeconds = Self.autoUnlockSeconds
        overlayHost.show(model: model) { [weak self] in
            self?.unlock(reason: .button)
        }
        scheduleNextTick()
    }

    public func unlock(reason: CleanKeyboardUnlockReason) {
        guard isLocked else { return }
        isLocked = false
        lastUnlockReason = reason
        tickWork?.cancel()
        tickWork = nil
        overlayHost.hide()
        tap.stop()
    }

    public func stop() {
        unlock(reason: .shutdown)
        tickWork?.cancel()
        tickWork = nil
        overlayHost.hide()
        tap.stop()
    }

    private func scheduleNextTick() {
        tickWork?.cancel()
        tickWork = scheduler.schedule(after: .seconds(1)) { [weak self] in
            self?.handleSecondElapsed()
        }
    }

    private func handleSecondElapsed() {
        guard isLocked else { return }
        if model.remainingSeconds <= 1 {
            model.remainingSeconds = 0
            unlock(reason: .timeout)
            return
        }
        model.remainingSeconds -= 1
        scheduleNextTick()
    }
}

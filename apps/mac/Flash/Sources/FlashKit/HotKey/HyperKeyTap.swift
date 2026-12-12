import Carbon.HIToolbox
import CoreGraphics
import Foundation
import Synchronization

/// What a quick tap of the Hyper key does (`hyperkey.tap_action`).
public enum HyperTapAction: String, Equatable, Sendable, CaseIterable {
    case escape
    case capsLock = "caps_lock"
    case none

    public init(setting: String?) {
        self = setting.flatMap(HyperTapAction.init(rawValue:)) ?? .escape
    }
}

/// The modifier set one chord gets (`hyperkey.include_shift`).
public enum HyperModifiers {
    public static func flags(includeShift: Bool) -> CGEventFlags {
        includeShift
            ? [.maskControl, .maskAlternate, .maskShift, .maskCommand]
            : [.maskControl, .maskAlternate, .maskCommand]
    }

    /// The same set as Carbon masks, for matching a recorded combo.
    public static func carbonMask(includeShift: Bool) -> UInt32 {
        UInt32(controlKey | optionKey | cmdKey | (includeShift ? shiftKey : 0))
    }
}

/// One input the tap feeds the state machine; times are uptime nanoseconds.
public enum HyperKeyInput: Equatable, Sendable {
    case hyperDown(at: UInt64, isRepeat: Bool)
    case hyperUp(at: UInt64)
    case key(isDown: Bool)
}

/// What the tap does with the event that produced the input.
public enum HyperKeyDecision: Equatable, Sendable {
    case pass
    case suppress
    case addFlags(CGEventFlags)
    /// Drop the Hyper key's release and run the tap action.
    case tap(HyperTapAction)
}

/// The Hyper key's rules, free of any event source so they are testable: held plus any key adds the
/// Hyper modifiers to that key; pressed and released alone within `tapWindow` runs the tap action.
public struct HyperKeyStateMachine: Equatable, Sendable {
    /// Longer holds without a chord count as an aborted chord, not a tap.
    public static let tapWindowNanos: UInt64 = 400_000_000

    public var tapAction: HyperTapAction
    public var includeShift: Bool
    public private(set) var isHeld = false
    public private(set) var isChorded = false
    private var downAt: UInt64 = 0

    public init(tapAction: HyperTapAction = .escape, includeShift: Bool = true) {
        self.tapAction = tapAction
        self.includeShift = includeShift
    }

    public mutating func handle(_ input: HyperKeyInput) -> HyperKeyDecision {
        switch input {
        case .hyperDown(let at, let isRepeat):
            if isRepeat || isHeld { return .suppress }
            isHeld = true
            isChorded = false
            downAt = at
            return .suppress
        case .hyperUp(let at):
            guard isHeld else { return .suppress }
            isHeld = false
            let wasTap = !isChorded && at >= downAt && at - downAt <= Self.tapWindowNanos
            isChorded = false
            return wasTap ? .tap(tapAction) : .suppress
        case .key(let isDown):
            guard isHeld else { return .pass }
            if isDown { isChorded = true }
            return .addFlags(HyperModifiers.flags(includeShift: includeShift))
        }
    }

    /// The tap stopped mid-hold (paused, disabled): nothing stays held.
    public mutating func reset() {
        isHeld = false
        isChorded = false
    }
}

// MARK: Caps Lock remapping

/// Caps Lock is a lock key: a session tap sees one flags-changed event per lock toggle and none on
/// release, so a hold cannot be told from a tap. The documented `hidutil` user key mapping (Apple
/// TN2450) turns it into F18, which has a real press and release the tap can watch.
public protocol HyperKeyRemapping: AnyObject, Sendable {
    /// Maps Caps Lock to the Hyper source key; false when another mapping is in place or it failed.
    func apply() -> HyperRemapResult
    /// Removes Flash's mapping only; a mapping someone else set stays.
    func remove()
}

public enum HyperRemapResult: Equatable, Sendable {
    case applied
    /// Another tool already set a user key mapping; Flash leaves it alone.
    case conflict
    case failed
}

public enum HyperKeyCodes {
    /// The key the tap watches once Caps Lock is mapped onto it.
    public static let source = UInt16(kVK_F18)
    public static let capsLock = UInt16(kVK_CapsLock)
    public static let escape = UInt16(kVK_Escape)
    /// HID usage page 7 codes as `hidutil` takes them.
    public static let capsLockUsage: UInt64 = 0x7_0000_0039
    public static let f18Usage: UInt64 = 0x7_0000_006D
}

/// Reads `hidutil property --get UserKeyMapping` output: the mapped (source, destination) pairs.
public enum HIDUtilMappingParser {
    public static func pairs(in output: String) -> [(src: UInt64, dst: UInt64)] {
        var pairs: [(UInt64, UInt64)] = []
        var src: UInt64?
        var dst: UInt64?
        for line in output.split(whereSeparator: \.isNewline) {
            let text = line.trimmingCharacters(in: .whitespaces)
            if let value = number(after: "HIDKeyboardModifierMappingSrc", in: text) { src = value }
            if let value = number(after: "HIDKeyboardModifierMappingDst", in: text) { dst = value }
            if let s = src, let d = dst {
                pairs.append((s, d))
                src = nil
                dst = nil
            }
        }
        return pairs
    }

    /// True when nothing but Flash's own Caps Lock mapping is set. Fails closed: any key line it
    /// cannot read (another field, a non-numeric value, an unpaired source) counts as someone
    /// else's mapping.
    public static func isFreeForFlash(_ output: String) -> Bool {
        var keyLines = 0
        for line in output.split(whereSeparator: \.isNewline) where line.contains("=") {
            let text = line.trimmingCharacters(in: .whitespaces)
            let isSrc = number(after: "HIDKeyboardModifierMappingSrc", in: text) != nil
            let isDst = number(after: "HIDKeyboardModifierMappingDst", in: text) != nil
            guard isSrc || isDst else { return false }
            keyLines += 1
        }
        let found = pairs(in: output)
        guard keyLines == found.count * 2 else { return false }
        return found.allSatisfy { $0.src == HyperKeyCodes.capsLockUsage && $0.dst == HyperKeyCodes.f18Usage }
    }

    private static func number(after key: String, in text: String) -> UInt64? {
        guard text.contains(key), let eq = text.firstIndex(of: "=") else { return nil }
        let raw = text[text.index(after: eq)...].trimmingCharacters(in: CharacterSet(charactersIn: " ;\"\t"))
        if raw.hasPrefix("0x") { return UInt64(raw.dropFirst(2), radix: 16) }
        return UInt64(raw)
    }
}

/// Runs `/usr/bin/hidutil`; the mapping lasts until logout, so Flash removes it on quit and on a
/// launch with the Hyper key off.
public final class HIDUtilRemapper: HyperKeyRemapping, @unchecked Sendable {
    private let tool = URL(fileURLWithPath: "/usr/bin/hidutil")
    private let lock = NSLock()
    /// Set once this launch wrote the mapping, so a read it cannot parse still lets Flash clear it.
    private var didApply = false

    public init() {}

    public func apply() -> HyperRemapResult {
        lock.lock()
        defer { lock.unlock() }
        guard let current = run(["property", "--get", "UserKeyMapping"]) else { return .failed }
        guard HIDUtilMappingParser.isFreeForFlash(current) else { return .conflict }
        let mapping =
            "{\"UserKeyMapping\":[{\"HIDKeyboardModifierMappingSrc\":\(HyperKeyCodes.capsLockUsage),"
            + "\"HIDKeyboardModifierMappingDst\":\(HyperKeyCodes.f18Usage)}]}"
        guard run(["property", "--set", mapping]) != nil else { return .failed }
        didApply = true
        return .applied
    }

    public func remove() {
        lock.lock()
        defer { lock.unlock() }
        guard let current = run(["property", "--get", "UserKeyMapping"]) else { return }
        let ours = !HIDUtilMappingParser.pairs(in: current).isEmpty && HIDUtilMappingParser.isFreeForFlash(current)
        let unreadable = HIDUtilMappingParser.pairs(in: current).isEmpty && current.contains("=")
        guard ours || (didApply && unreadable) else { return }
        _ = run(["property", "--set", "{\"UserKeyMapping\":[]}"])
        didApply = false
    }

    private func run(_ arguments: [String]) -> String? {
        let process = Process()
        process.executableURL = tool
        process.arguments = arguments
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        do {
            try process.run()
        } catch {
            return nil
        }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}

// MARK: the event tap

/// Why the Hyper key tap could not start.
public enum HyperKeyTapError: Error, Equatable, Sendable {
    case tapNotCreated
}

/// The live tap seam; a fake in the tests.
@MainActor
public protocol HyperKeyTap: AnyObject {
    var isRunning: Bool { get }
    func start(
        machine: HyperKeyStateMachine, onTapAction: @escaping @Sendable (HyperTapAction) -> Void,
        onDisabled: @escaping @Sendable () -> Void
    ) throws(HyperKeyTapError)
    func update(tapAction: HyperTapAction, includeShift: Bool)
    func stop()
}

/// Keyboard events only: mouse events never pass through Flash's Hyper key thread.
let hyperKeyEventMask: CGEventMask =
    (CGEventMask(1) << CGEventType.keyDown.rawValue)
    | (CGEventMask(1) << CGEventType.keyUp.rawValue)
    | (CGEventMask(1) << CGEventType.flagsChanged.rawValue)

/// An active session tap on its own thread and run loop, like the Clean Keyboard tap, so a slow
/// main thread never delays a key.
@MainActor
public final class LiveHyperKeyTap: HyperKeyTap {
    private static let stopWaitSeconds = 1
    private var context: HyperKeyTapContext?
    private let log: LogSink

    public init(log: LogSink) {
        self.log = log
    }

    public var isRunning: Bool { context != nil }

    public func start(
        machine: HyperKeyStateMachine, onTapAction: @escaping @Sendable (HyperTapAction) -> Void,
        onDisabled: @escaping @Sendable () -> Void
    ) throws(HyperKeyTapError) {
        guard context == nil else { return }
        let ctx = HyperKeyTapContext(machine: machine, onTapAction: onTapAction, onDisabled: onDisabled)
        let thread = Thread { ctx.run() }
        thread.name = "flash.hyper_key"
        thread.qualityOfService = .userInteractive
        thread.start()
        ctx.ready.wait()
        if ctx.failed {
            ctx.finished.wait()
            throw .tapNotCreated
        }
        context = ctx
    }

    public func update(tapAction: HyperTapAction, includeShift: Bool) {
        context?.update(tapAction: tapAction, includeShift: includeShift)
    }

    public func stop() {
        guard let ctx = context else { return }
        context = nil
        ctx.stop()
        if ctx.finished.wait(timeout: .now() + .seconds(Self.stopWaitSeconds)) == .timedOut {
            log.write(.warn, "hyper_key: tap thread did not end within \(Self.stopWaitSeconds) s")
        }
    }
}

final class HyperKeyTapContext: @unchecked Sendable {
    let ready = DispatchSemaphore(value: 0)
    let finished = DispatchSemaphore(value: 0)
    private(set) var failed = false
    private let machine: Mutex<HyperKeyStateMachine>
    private let onTapAction: @Sendable (HyperTapAction) -> Void
    private let onDisabled: @Sendable () -> Void
    private var runLoop: CFRunLoop?
    private var port: CFMachPort?
    private let stopping = Atomic<Bool>(false)

    init(
        machine: HyperKeyStateMachine, onTapAction: @escaping @Sendable (HyperTapAction) -> Void,
        onDisabled: @escaping @Sendable () -> Void
    ) {
        self.machine = Mutex(machine)
        self.onTapAction = onTapAction
        self.onDisabled = onDisabled
    }

    func update(tapAction: HyperTapAction, includeShift: Bool) {
        machine.withLock {
            $0.tapAction = tapAction
            $0.includeShift = includeShift
        }
    }

    func run() {
        defer { finished.signal() }
        let info = Unmanaged.passUnretained(self).toOpaque()
        guard
            let port = CGEvent.tapCreate(
                tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap,
                eventsOfInterest: hyperKeyEventMask, callback: hyperKeyTapCallback, userInfo: info),
            let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port, 0)
        else {
            failed = true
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
        guard let loop = runLoop, let port else { return }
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
            // A held Hyper key whose release was lost must not stick.
            machine.withLock { $0.reset() }
            if !stopping.load(ordering: .acquiring), let port {
                CGEvent.tapEnable(tap: port, enable: true)
            }
            onDisabled()
            return Unmanaged.passUnretained(event)
        }
        // Flash's own posts (the tap action's Escape, pastes, expansions) are never reinterpreted.
        if event.getIntegerValueField(.eventSourceUserData) == OwnEventTag.userData {
            return Unmanaged.passUnretained(event)
        }
        guard type == .keyDown || type == .keyUp else { return Unmanaged.passUnretained(event) }
        let keyCode = UInt16(event.getIntegerValueField(.keyboardEventKeycode))
        let input: HyperKeyInput
        if keyCode == HyperKeyCodes.source {
            let now = uptimeNanoseconds()
            input =
                type == .keyDown
                ? .hyperDown(at: now, isRepeat: event.getIntegerValueField(.keyboardEventAutorepeat) != 0)
                : .hyperUp(at: now)
        } else {
            input = .key(isDown: type == .keyDown)
        }
        switch machine.withLock({ $0.handle(input) }) {
        case .pass:
            return Unmanaged.passUnretained(event)
        case .suppress:
            return nil
        case .addFlags(let flags):
            event.flags = event.flags.union(flags)
            return Unmanaged.passUnretained(event)
        case .tap(let action):
            if action != .none { onTapAction(action) }
            return nil
        }
    }
}

private func hyperKeyTapCallback(
    proxy: CGEventTapProxy, type: CGEventType, event: CGEvent, userInfo: UnsafeMutableRawPointer?
) -> Unmanaged<CGEvent>? {
    guard let userInfo else { return Unmanaged.passUnretained(event) }
    return Unmanaged<HyperKeyTapContext>.fromOpaque(userInfo).takeUnretainedValue().handle(type, event)
}

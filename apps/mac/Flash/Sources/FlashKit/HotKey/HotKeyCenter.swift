import AppKit
import Carbon.HIToolbox

/// The launcher's default combo.
public let defaultLauncherCombo = "alt+Space"

/// One registered hot key, as the registrar returned it.
public final class HotKeyToken {
    let ref: EventHotKeyRef?
    /// The `EventHotKeyID.id` of this registration; a press names it.
    public let id: UInt32

    init(ref: EventHotKeyRef?, id: UInt32) {
        self.ref = ref
        self.id = id
    }
}

/// The two Carbon calls behind one seam: `CarbonRegistrar` in the app, a fake in every logic test
/// except the serialized Carbon suite, because a combo can exist only once per process. Each
/// registration gets its own id and its own handler, so the launcher and every command hotkey
/// share the one installed Carbon handler.
@MainActor
public protocol HotKeyRegistrar: AnyObject {
    func register(keyCode: UInt32, modifiers: UInt32, options: UInt32) -> (status: OSStatus, token: HotKeyToken?)
    @discardableResult
    func unregister(_ token: HotKeyToken) -> OSStatus
    /// What runs when registration `id` fires, on the main thread with the handler's
    /// CLOCK_UPTIME_RAW reading; nil removes it.
    func setHandler(_ handler: (@MainActor (_ press: HotKeyPress) -> Void)?, forID id: UInt32)
}

extension HotKeyRegistrar {
    func release(_ token: HotKeyToken) {
        setHandler(nil, forID: token.id)
        unregister(token)
    }
}

extension OSStatus {
    /// Carbon's `eventHotKeyExistsErr` (-9878): another process holds the same exclusive hotkey.
    var isHotKeyTaken: Bool { self == OSStatus(eventHotKeyExistsErr) }
}

/// What the launcher hotkey is doing, for the menu's status line.
public enum HotKeyState: Equatable, Sendable {
    case idle
    case registered(Combo)
    /// `eventHotKeyExistsErr` from the exclusive registration: another app holds the combo.
    case taken(Combo)
    case failed(Combo, OSStatus)
    /// The combo parsed, but no Mac key has its code (F21-F24, Insert); the text as written.
    case unsupported(String)
    /// The setting did not parse as a combo; the text as written (may be empty).
    case invalid(String)

    /// The status line, or nil when all is well.
    public var message: String? {
        switch self {
        case .idle, .registered: return nil
        case .taken(let combo): return "\(combo.display) is used by another app. Choose another shortcut."
        case .failed(let combo, let status): return "\(combo.display) could not be registered (error \(status))"
        case .unsupported(let text), .invalid(let text): return "\(text) is not supported on Mac"
        }
    }
}

/// Registers the launcher hotkey with Carbon, exclusively (never shared, so one press never
/// triggers two apps), and keeps it registered across setting changes, wake and session switches.
@MainActor
public final class HotKeyCenter {
    private let registrar: HotKeyRegistrar
    private let onPressed: @MainActor (HotKeyPress) -> Void
    /// The command hotkeys, paused and resumed with the launcher's.
    public weak var commands: CommandHotKeys?
    /// True while the shortcut recorder captures keys: nothing is registered meanwhile.
    public private(set) var isPaused = false
    /// The combo to register again on resume.
    private var pausedCombo: Combo?
    private let options: UInt32
    private let log: LogSink
    private var observers: [NSObjectProtocol] = []
    private let notificationCenter: NotificationCenter
    private var token: HotKeyToken?
    /// The combo held right now (nil when none is registered).
    public private(set) var registered: Combo? {
        didSet { if registered != oldValue { onRegisteredChange?(registered) } }
    }
    /// The menu names this combo, not the wanted one: after a failed change the old one still works.
    public var onRegisteredChange: (@MainActor (Combo?) -> Void)?
    public private(set) var state: HotKeyState = .idle {
        didSet { if state != oldValue { onStateChange?(state) } }
    }
    /// The status of the last `RegisterEventHotKey` call, for the timing log.
    public private(set) var lastStatus: OSStatus?
    public var onStateChange: (@MainActor (HotKeyState) -> Void)?
    public var onRegistration: (@MainActor (OSStatus) -> Void)?

    public init(
        registrar: HotKeyRegistrar, option: HotKeyOption, log: LogSink,
        notificationCenter: NotificationCenter = NSWorkspace.shared.notificationCenter,
        onPressed: @escaping @MainActor (HotKeyPress) -> Void
    ) {
        self.registrar = registrar
        self.options = option == .exclusive ? UInt32(kEventHotKeyExclusive) : UInt32(kEventHotKeyNoOptions)
        self.log = log
        self.notificationCenter = notificationCenter
        self.onPressed = onPressed
        // Forum 763878 reports Option hotkeys lost "after enough screen unlocks"; registering
        // again is cheap and idempotent.
        for name in [NSWorkspace.didWakeNotification, NSWorkspace.sessionDidBecomeActiveNotification] {
            observers.append(
                notificationCenter.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.reRegister() }
                })
        }
    }

    /// Applies the `commands.launcher_hotkey` fragment (a TOML string). An unchanged combo is not
    /// registered again; a failure keeps the old combo registered.
    public func apply(settingFragment fragment: String) {
        guard !isPaused else {
            pausedCombo = (try? Combo.fromSettingFragment(fragment)) ?? pausedCombo
            return
        }
        let combo: Combo
        do {
            combo = try Combo.fromSettingFragment(fragment)
        } catch {
            state = .invalid((try? Combo.unquoteBasicString(fragment)) ?? fragment)
            log.write(.error, "launcher hotkey: the setting is not a usable shortcut (\(error))")
            return
        }
        apply(combo)
    }

    /// Registers `combo` in place of the current one.
    public func apply(_ combo: Combo) {
        guard case .key(let keyCode) = combo.key else {
            state = .unsupported(combo.text)
            log.write(.error, "launcher hotkey: the key has no Mac key code")
            return
        }
        if let registered, registered == combo, token != nil {
            state = .registered(combo)
            return
        }
        let previous = registered
        releaseCurrent()
        let status = register(keyCode: keyCode, modifiers: combo.carbonModifiers)
        if status == noErr {
            registered = combo
            state = .registered(combo)
            return
        }
        state = status.isHotKeyTaken ? .taken(combo) : .failed(combo, status)
        log.write(.error, "launcher hotkey: RegisterEventHotKey failed with status \(status)")
        if let previous, case .key(let oldCode) = previous.key {
            if register(keyCode: oldCode, modifiers: previous.carbonModifiers) == noErr {
                registered = previous
            }
        }
    }

    /// Unregisters and registers the current combo again (wake, session active).
    public func reRegister() {
        guard !isPaused else { return }
        commands?.reRegisterAll()
        // The combo that failed to register, if any: its message stays while an older one is held.
        let wanted = pendingCombo
        guard let combo = registered ?? wanted, case .key(let keyCode) = combo.key else { return }
        // An unusable setting also keeps the old combo, and config.toml still names it, so its
        // message stays too.
        let keepsMessage: Bool
        switch state {
        case .unsupported, .invalid: keepsMessage = true
        default: keepsMessage = wanted != nil && wanted != combo
        }
        releaseCurrent()
        let status = register(keyCode: keyCode, modifiers: combo.carbonModifiers)
        if status == noErr {
            registered = combo
            if !keepsMessage {
                state = .registered(combo)
            }
        } else {
            state = status.isHotKeyTaken ? .taken(combo) : .failed(combo, status)
            log.write(.error, "launcher hotkey: registering again failed with status \(status)")
        }
    }

    private var pendingCombo: Combo? {
        switch state {
        case .taken(let combo), .failed(let combo, _): return combo
        default: return nil
        }
    }

    /// Unregisters and stops listening (quit).
    public func stop() {
        releaseCurrent()
        for observer in observers {
            notificationCenter.removeObserver(observer)
        }
        observers.removeAll()
    }

    private func releaseCurrent() {
        if let token {
            registrar.release(token)
        }
        token = nil
        registered = nil
    }

    private func register(keyCode: UInt32, modifiers: UInt32) -> OSStatus {
        let result = registrar.register(keyCode: keyCode, modifiers: modifiers, options: options)
        lastStatus = result.status
        onRegistration?(result.status)
        if result.status == noErr, let registeredToken = result.token {
            token = registeredToken
            registrar.setHandler(onPressed, forID: registeredToken.id)
        }
        return result.status
    }

    /// Unregisters the launcher and every command hotkey, so the recorder captures a combo
    /// instead of firing it.
    public func pauseAll() {
        guard !isPaused else { return }
        pausedCombo = registered
        releaseCurrent()
        commands?.pause()
        isPaused = true
    }

    /// Registers everything again after the recorder; a failing combo keeps its message and the
    /// state of the others, as any other failed registration does.
    public func resumeAll() {
        guard isPaused else { return }
        isPaused = false
        if let combo = pausedCombo {
            apply(combo)
        }
        pausedCombo = nil
        commands?.resume()
    }

    /// A trial registration of `combo` that is released at once: whether another app holds it
    /// exclusively.
    public func trial(_ combo: Combo) -> OSStatus {
        guard case .key(let keyCode) = combo.key else { return OSStatus(eventHotKeyInvalidErr) }
        let result = registrar.register(
            keyCode: keyCode, modifiers: combo.carbonModifiers, options: UInt32(kEventHotKeyExclusive))
        if let token = result.token {
            registrar.unregister(token)
        }
        return result.status
    }
}

/// The real registrar. Both Carbon calls are "Not thread safe" (CarbonEvents.h), so it is
/// main-actor only; its event handler is installed once, on the application target.
@MainActor
public final class CarbonRegistrar: HotKeyRegistrar {
    private var handlers: [UInt32: @MainActor (HotKeyPress) -> Void] = [:]
    private var handler: EventHandlerRef?
    private static let signature: OSType = 0x666C_7368  // 'flsh'
    private var nextID: UInt32 = 1

    public init() {}

    public func register(keyCode: UInt32, modifiers: UInt32, options: UInt32) -> (status: OSStatus, token: HotKeyToken?)
    {
        installHandlerOnce()
        var ref: EventHotKeyRef?
        // Never reused in a process, so a late press of a released combo finds no handler.
        let number = nextID
        nextID &+= 1
        let id = EventHotKeyID(signature: Self.signature, id: number)
        let status = RegisterEventHotKey(keyCode, modifiers, id, GetApplicationEventTarget(), options, &ref)
        guard status == noErr else { return (status, nil) }
        return (status, HotKeyToken(ref: ref, id: number))
    }

    public func setHandler(_ handler: (@MainActor (HotKeyPress) -> Void)?, forID id: UInt32) {
        handlers[id] = handler
    }

    @discardableResult
    public func unregister(_ token: HotKeyToken) -> OSStatus {
        guard let ref = token.ref else { return OSStatus(eventHotKeyInvalidErr) }
        return UnregisterEventHotKey(ref)
    }

    /// Removes the event handler (tests and quit).
    public func removeHandler() {
        if let handler {
            RemoveEventHandler(handler)
        }
        handler = nil
    }

    fileprivate func fire(_ press: HotKeyPress) {
        handlers[press.id]?(press)
    }

    private func installHandlerOnce() {
        guard handler == nil else { return }
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        // The registrar lives as long as the hotkey center that owns it; the handler is removed
        // before it goes away.
        let context = Unmanaged.passUnretained(self).toOpaque()
        var installed: EventHandlerRef?
        let status = InstallEventHandler(GetApplicationEventTarget(), hotKeyHandler, 1, &spec, context, &installed)
        if status == noErr {
            handler = installed
        }
    }
}

private let hotKeyHandler: EventHandlerUPP = { _, event, context in
    // Read first, so event delivery and the app's own work can be told apart.
    let handlerTime = uptimeNanoseconds()
    guard let event, let context else { return OSStatus(eventNotHandledErr) }
    var id = EventHotKeyID()
    let status = GetEventParameter(
        event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
        MemoryLayout<EventHotKeyID>.size, nil, &id)
    guard status == noErr else { return status }
    // Carbon's EventTime is "seconds since the last system startup" with no named clock: a
    // diagnostic only, never a timing number.
    let eventTime = GetEventTime(event)
    let registrar = Unmanaged<CarbonRegistrar>.fromOpaque(context).takeUnretainedValue()
    // Carbon calls application-target handlers on the main thread; this traps if it ever does not.
    MainActor.assumeIsolated {
        registrar.fire(HotKeyPress(handlerTime: handlerTime, eventTime: eventTime, id: id.id))
    }
    return noErr
}

/// One hotkey press.
public struct HotKeyPress: Sendable, Equatable {
    /// CLOCK_UPTIME_RAW at the Carbon handler's start, in nanoseconds.
    public var handlerTime: UInt64
    /// Carbon's own event time in seconds since startup; logged as a diagnostic only.
    public var eventTime: Double
    /// The registration that fired.
    public var id: UInt32

    public init(handlerTime: UInt64, eventTime: Double = 0, id: UInt32 = 0) {
        self.handlerTime = handlerTime
        self.eventTime = eventTime
        self.id = id
    }
}

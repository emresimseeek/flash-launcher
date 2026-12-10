import AppKit
import Carbon.HIToolbox

/// Why a pressed combo cannot be a shortcut. The texts never hold the combo in a log.
public enum RecorderRefusal: Error, Equatable, Sendable {
    case needsModifier
    case unsupportedKey
    case reserved
    case usedByAnotherApp
    /// One of Flash's own row actions answers it in the panel.
    case usedByFlash

    public var text: String {
        switch self {
        case .needsModifier: return "Add Control, Option or Command (only F1-F24 work alone)"
        case .unsupportedKey: return "This key is not supported"
        case .reserved: return "Flash or macOS needs this shortcut"
        case .usedByAnotherApp: return "Used by another app"
        case .usedByFlash: return "Used by Flash"
        }
    }
}

/// Turns one key press into the core's canonical combo, or why not.
public enum RecorderCombo {
    /// Flash posts ⌘V and ⌃⌘Q itself, and a Carbon hotkey fires for posted events, so a hotkey on
    /// them would capture Flash's own keys; the rest are the edit keys, the system's and the
    /// panel's own (the action list's ⌘K). The row actions' shortcuts come from the core instead.
    public static let reserved: Set<String> = [
        "cmd+KeyC", "cmd+KeyV", "cmd+KeyX", "cmd+KeyZ", "shift+cmd+KeyZ", "cmd+KeyA", "cmd+KeyQ", "cmd+KeyW",
        "cmd+KeyH", "cmd+Comma", "cmd+KeyK", "ctrl+cmd+KeyQ", "cmd+Tab", "cmd+Space",
        // ⌘1-⌘9 open a row of the launcher's list.
        "cmd+Digit1", "cmd+Digit2", "cmd+Digit3", "cmd+Digit4", "cmd+Digit5", "cmd+Digit6", "cmd+Digit7",
        "cmd+Digit8", "cmd+Digit9",
        // Panel navigation and tertiary-action keys.
        "cmd+ArrowUp", "cmd+ArrowDown", "alt+ArrowUp", "alt+ArrowDown", "alt+Enter",
        "ctrl+KeyN", "ctrl+KeyP", "ctrl+KeyJ", "ctrl+KeyK",
    ]

    /// The canonical combo (modifiers in the order ctrl, alt, shift, cmd) of `keyCode` with `flags`.
    /// `flashShortcuts` are the core's row-action combos, checked after the reserved keys.
    public static func combo(
        keyCode: UInt16, flags: NSEvent.ModifierFlags, flashShortcuts: Set<String> = []
    ) -> Result<String, RecorderRefusal> {
        guard let code = KeyCodes.code(forKeyCode: UInt32(keyCode)) else { return .failure(.unsupportedKey) }
        let held = flags.intersection(.chordModifiers)
        let parts = Combo.modifierOrder.filter { held.contains($0.flag) }.map(\.name)
        let functionKey = code.hasPrefix("F") && Int(code.dropFirst()) != nil
        // Shift alone would turn a letter shortcut into typing a capital.
        let realModifier = held.contains(.control) || held.contains(.option) || held.contains(.command)
        guard realModifier || functionKey else { return .failure(.needsModifier) }
        let combo = (parts + [code]).joined(separator: "+")
        guard !reserved.contains(combo) else { return .failure(.reserved) }
        guard !flashShortcuts.contains(combo) else { return .failure(.usedByFlash) }
        return .success(combo)
    }
}

/// A system shortcut as `CopySymbolicHotKeys` lists it: the key code and Carbon modifier masks
/// (checked on this Mac: Space carries 256 for Command, 2304 for Command-Option).
public struct SymbolicHotKey: Equatable, Sendable {
    public var keyCode: UInt32
    public var modifiers: UInt32

    public init(keyCode: UInt32, modifiers: UInt32) {
        self.keyCode = keyCode
        self.modifiers = modifiers
    }

    /// The enabled system shortcuts. Read only while a combo is being recorded: the header says
    /// "do not call this API unnecessarily".
    @MainActor
    public static func enabled() -> [SymbolicHotKey] {
        var array: Unmanaged<CFArray>?
        guard CopySymbolicHotKeys(&array) == noErr, let list = array?.takeRetainedValue() as? [[String: Any]] else {
            return []
        }
        return list.compactMap { entry in
            guard (entry[kHISymbolicHotKeyEnabled as String] as? Bool) == true,
                let code = entry[kHISymbolicHotKeyCode as String] as? Int,
                let modifiers = entry[kHISymbolicHotKeyModifiers as String] as? Int
            else { return nil }
            return SymbolicHotKey(keyCode: UInt32(code), modifiers: UInt32(modifiers))
        }
    }
}

/// Watches key presses for the recorder; a fake in the tests.
@MainActor
public protocol KeyPressMonitor: AnyObject {
    /// Starts delivering key-down presses to `handler`; each one is consumed.
    func start(_ handler: @escaping @MainActor (_ keyCode: UInt16, _ flags: NSEvent.ModifierFlags) -> Void)
    /// Stops; safe to call when not started.
    func stop()
}

/// A local monitor: it sees a key before the window does and returns nil, so "return nil to stop
/// the dispatching of the event" keeps the combo from reaching the field or a menu.
@MainActor
public final class LocalKeyMonitor: KeyPressMonitor {
    private var token: Any?

    public init() {}

    public func start(_ handler: @escaping @MainActor (UInt16, NSEvent.ModifierFlags) -> Void) {
        stop()
        token = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            MainActor.assumeIsolated { handler(event.keyCode, event.modifierFlags) }
            return nil
        }
    }

    public func stop() {
        // Removed exactly once: "Removing the same eventMonitor instance multiple times results in
        // an over-release condition".
        guard let token else { return }
        self.token = nil
        NSEvent.removeMonitor(token)
    }
}

/// How a recording ended.
public enum RecorderOutcome: Equatable, Sendable {
    /// A combo that passed the local checks and the trial registration; `warning` when macOS uses
    /// it too. The caller writes it to the core next.
    case combo(String, warning: String?)
    /// Delete: the launcher goes back to its default, a command loses its hotkey.
    case cleared
    case cancelled
    /// Refused before anything was written.
    case refused(RecorderRefusal)
}

/// The shortcut recorder: while it records, every hotkey is unregistered (so the current combo
/// is captured, not fired), keys go to it alone, and closing the window, losing key or changing
/// the page cancels it.
@MainActor
public final class ShortcutRecorder {
    private let center: HotKeyCenter?
    private let monitor: KeyPressMonitor
    private let symbolic: @MainActor () -> [SymbolicHotKey]
    private let flashShortcuts: @MainActor () -> Set<String>
    private let announcer: Announcer?
    private var finish: (@MainActor (RecorderOutcome) -> Void)?
    public private(set) var isRecording = false

    public init(
        center: HotKeyCenter?, monitor: KeyPressMonitor = LocalKeyMonitor(),
        symbolic: @escaping @MainActor () -> [SymbolicHotKey] = SymbolicHotKey.enabled,
        flashShortcuts: @escaping @MainActor () -> Set<String> = { [] }, announcer: Announcer? = nil
    ) {
        self.center = center
        self.monitor = monitor
        self.symbolic = symbolic
        self.flashShortcuts = flashShortcuts
        self.announcer = announcer
    }

    public func start(_ finish: @escaping @MainActor (RecorderOutcome) -> Void) {
        if isRecording { end(.cancelled) }
        self.finish = finish
        isRecording = true
        center?.pauseAll()
        announcer?.announce("Recording shortcut")
        monitor.start { [weak self] keyCode, flags in
            self?.handle(keyCode: keyCode, flags: flags)
        }
    }

    public func cancel() {
        guard isRecording else { return }
        end(.cancelled)
    }

    /// Quit: the monitor goes, and nothing is registered again, since everything is about to be
    /// unregistered anyway.
    public func abandon() {
        guard isRecording else { return }
        isRecording = false
        finish = nil
        monitor.stop()
    }

    /// One key press while recording.
    public func handle(keyCode: UInt16, flags: NSEvent.ModifierFlags) {
        guard isRecording else { return }
        let held = flags.intersection(.chordModifiers)
        if keyCode == UInt16(kVK_Escape), held.isEmpty {
            end(.cancelled)
            return
        }
        if keyCode == UInt16(kVK_Delete) || keyCode == UInt16(kVK_ForwardDelete), held.isEmpty {
            end(.cleared)
            return
        }
        switch RecorderCombo.combo(keyCode: keyCode, flags: flags, flashShortcuts: flashShortcuts()) {
        case .failure(let refusal):
            end(.refused(refusal))
        case .success(let text):
            // Checked before anything is written: an exclusive holder elsewhere makes the trial
            // registration fail, a non-exclusive one cannot be seen at all.
            guard let parsed = try? Combo(parsing: text) else {
                end(.refused(.unsupportedKey))
                return
            }
            if let center, center.trial(parsed).isHotKeyTaken {
                end(.refused(.usedByAnotherApp))
                return
            }
            var systemUses = false
            if case .key(let code) = parsed.key {
                systemUses = symbolic().contains { $0.keyCode == code && $0.modifiers == parsed.carbonModifiers }
            }
            end(.combo(text, warning: systemUses ? "macOS also uses this shortcut" : nil))
        }
    }

    private func end(_ outcome: RecorderOutcome) {
        guard isRecording else { return }
        isRecording = false
        monitor.stop()
        center?.resumeAll()
        switch outcome {
        case .cancelled: announcer?.announce("Recording cancelled")
        case .combo, .cleared: announcer?.announce("Shortcut set")
        case .refused(let refusal): announcer?.announce(refusal.text)
        }
        let done = finish
        finish = nil
        done?(outcome)
    }
}

import AppKit
import Carbon.HIToolbox

/// What one key types under `modifiers` in the current keyboard layout.
@MainActor
public protocol LayoutTranslator: AnyObject {
    func characters(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> String?
}

/// Asks AppKit: `charactersByApplyingModifiers:` "uses [self keyCode], the new modifiers and the
/// current keyboard input source's layout data".
@MainActor
public final class EventLayoutTranslator: LayoutTranslator {
    public init() {}

    public func characters(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> String? {
        let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: modifiers, timestamp: 0, windowNumber: 0, context: nil,
            characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: keyCode)
        return event?.characters(byApplyingModifiers: modifiers)
    }
}

/// Reads the layout's 'uchr' data directly. The header calls this route "discouraged ... use the
/// NSEvent method charactersByApplyingModifiers: in its place", so it is only the fallback.
@MainActor
public final class UnicodeLayoutTranslator: LayoutTranslator {
    public init() {}

    /// The header's "modifierKeyState = ((EventRecord.modifiers) >> 8) & 0xFF", for the modifiers
    /// a shortcut lookup uses.
    public nonisolated static func modifierKeyState(_ modifiers: NSEvent.ModifierFlags) -> UInt32 {
        var record = 0
        if modifiers.contains(.command) { record |= cmdKey }
        if modifiers.contains(.shift) { record |= shiftKey }
        if modifiers.contains(.option) { record |= optionKey }
        if modifiers.contains(.control) { record |= controlKey }
        return UInt32((record >> 8) & 0xFF)
    }

    public func characters(keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> String? {
        guard let layout = KeyboardLayoutBytes.current() else { return nil }
        var deadKeys: UInt32 = 0
        let units = layout.translate(
            keyCode: keyCode, action: UInt16(kUCKeyActionDisplay), modifierState: Self.modifierKeyState(modifiers),
            options: OptionBits(kUCKeyTranslateNoDeadKeysMask), deadKeys: &deadKeys)
        guard units.count > 0 else { return nil }
        return String(utf16CodeUnits: (0..<units.count).map { units[$0] }, count: units.count)
    }
}

/// Finds the key that types a character in the current layout. Main actor only: "TextInputSources
/// API is not thread safe. If you are a UI application, you must call TextInputSources API on the
/// main thread." Computed per call (at most 128 tiny events), so a layout switch needs no cache to
/// be told about.
@MainActor
public final class KeyLayout {
    private let primary: LayoutTranslator
    private let fallback: LayoutTranslator

    public init(
        primary: LayoutTranslator = EventLayoutTranslator(), fallback: LayoutTranslator = UnicodeLayoutTranslator()
    ) {
        self.primary = primary
        self.fallback = fallback
    }

    /// Number of ANSI/ADB virtual key codes scanned when locating a shortcut key.
    public static let virtualKeyCodeCount = 128

    /// Shortcuts resolve under Command: a "Dvorak - QWERTY ⌘" layout switches to QWERTY while
    /// Command is held, so the key for ⌘V is looked up there, not in the typing layout.
    public static let shortcutModifiers: NSEvent.ModifierFlags = .command

    /// The key for `character`: the ANSI key first, then every other code, through AppKit, then
    /// through the layout data, and finally the ANSI key itself.
    public func keyCode(for character: Character, ansi: UInt16) -> UInt16 {
        let wanted = String(character).lowercased()
        let order = [ansi] + (0..<Self.virtualKeyCodeCount).map(UInt16.init).filter { $0 != ansi }
        for translator in [primary, fallback] {
            if let found = order.first(where: {
                translator.characters(keyCode: $0, modifiers: Self.shortcutModifiers)?.lowercased() == wanted
            }) {
                return found
            }
        }
        return ansi
    }

    /// The key for ⌘V.
    public func pasteKey() -> UInt16 {
        keyCode(for: "v", ansi: UInt16(kVK_ANSI_V))
    }

    /// The key for ⌘C.
    public func copyKey() -> UInt16 {
        keyCode(for: "c", ansi: UInt16(kVK_ANSI_C))
    }

    /// The key for ⌃⌘Q. Looked up under Command alone: Control would turn the result into a
    /// control character instead of "q".
    public func lockKey() -> UInt16 {
        keyCode(for: "q", ansi: UInt16(kVK_ANSI_Q))
    }
}

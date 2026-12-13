import AppKit
import Carbon.HIToolbox
import FlashCore

extension NSEvent.ModifierFlags {
    /// The four chord modifier keys, stripping Caps Lock and arrow/keypad function bits.
    public static let chordModifiers: NSEvent.ModifierFlags = [.command, .shift, .option, .control]
}

/// An edit or window command the panel answers itself: Flash is an accessory app with no main
/// menu, so no Edit menu supplies these key equivalents.
public enum PanelCommand: Equatable, Sendable {
    case cut, copy, paste, selectAll, undo, redo
    /// Cmd+W and Cmd+H hide the panel.
    case hide
    /// Cmd+Q does nothing in the panel: quitting is only "Quit Flash" in the menu.
    case ignore
    /// Cmd+K: the action list.
    case actions
    /// Cmd+,: the settings window.
    case settings
    /// Cmd+Enter: the selected row's alternate action.
    case alternate
    /// Cmd+P: open the clipboard kind filter menu (in the clipboard scope only).
    case kindFilter
    /// Any other modified shortcut with ⌘ or ⌃, matched against the selected row's own list.
    case rowShortcut(Shortcut)
    /// Cmd+1 … Cmd+9: open row N of the list.
    case openRow(Int)
    /// Option+Cmd+1 … Option+Cmd+9: activate slot N of the opt-in Root Search widget strip.
    case openWidget(Int)
    /// Cmd+Up: jump to the start of this section or the previous section.
    case sectionUp
    /// Cmd+Down: jump to the next section (or the last row of the last section).
    case sectionDown
    /// Ctrl+J when Vim navigation keys are on: move selection down.
    case selectNext
    /// Ctrl+K when Vim navigation keys are on: move selection up.
    case selectPrevious

    /// The number-row keys 1-9 by position (`Events.h`; the codes are not contiguous), so the
    /// digit is the same on ABC, AZERTY and Turkish F whatever character the key types.
    static let digitKeys: [UInt16: Int] = [
        UInt16(kVK_ANSI_1): 1, UInt16(kVK_ANSI_2): 2, UInt16(kVK_ANSI_3): 3, UInt16(kVK_ANSI_4): 4,
        UInt16(kVK_ANSI_5): 5, UInt16(kVK_ANSI_6): 6, UInt16(kVK_ANSI_7): 7, UInt16(kVK_ANSI_8): 8,
        UInt16(kVK_ANSI_9): 9,
    ]

    /// The command for a key equivalent, or nil when the panel leaves it alone. Only the four
    /// modifier keys count: Caps Lock, and the keypad and function bits an arrow key carries,
    /// would otherwise make "exactly Command" false. `keyCode` decides the digit keys.
    public static func forKey(
        characters: String?, modifiers: NSEvent.ModifierFlags, keyCode: UInt16? = nil, vimKeys: Bool = false
    ) -> PanelCommand? {
        let flags = modifiers.intersection(.chordModifiers)
        if flags == .command, let keyCode, let digit = digitKeys[keyCode] {
            return .openRow(digit)
        }
        if flags == [.command, .option], let keyCode, let digit = digitKeys[keyCode] {
            return .openWidget(digit)
        }
        if flags == .command, Self.isArrowUp(characters: characters, keyCode: keyCode) {
            return .sectionUp
        }
        if flags == .command, Self.isArrowDown(characters: characters, keyCode: keyCode) {
            return .sectionDown
        }
        let lower = characters?.lowercased()
        if vimKeys, flags == .control {
            if lower == "j" { return .selectNext }
            if lower == "k" { return .selectPrevious }
        }
        if flags == [.command, .shift], lower == "z" {
            return .redo
        }
        if flags == .command, let key = lower {
            switch key {
            case "x": return .cut
            case "c": return .copy
            case "v": return .paste
            case "a": return .selectAll
            case "z": return .undo
            case "w", "h": return .hide
            case "q": return .ignore
            case "k": return .actions
            case ",": return .settings
            case "p": return .kindFilter
            case "\r", "\u{3}": return .alternate
            default: break
            }
        }
        // Function keys (F1..F12) may fire with or without modifiers; other row shortcuts carry ⌘ or ⌃.
        if let fKey = Self.functionKey(characters: characters) {
            return .rowShortcut(
                Shortcut(
                    fKey,
                    hasPrimary: flags.contains(.command),
                    hasShift: flags.contains(.shift),
                    hasAlt: flags.contains(.option),
                    hasControl: flags.contains(.control)))
        }
        // Every other row-entry shortcut carries ⌘ or ⌃; bare keys and ⌥/⇧-only keys stay with the field.
        guard flags.contains(.command) || flags.contains(.control) else { return nil }
        guard let shortcutKey = Self.shortcutKey(characters: characters, keyCode: keyCode) else { return nil }
        // Never swallow macOS system screenshot chords (⌘⇧3, ⌘⇧4, ⌘⇧5).
        if flags == [.command, .shift], case .digit(let d) = shortcutKey, d == 3 || d == 4 || d == 5 {
            return nil
        }
        return .rowShortcut(
            Shortcut(
                shortcutKey,
                hasPrimary: flags.contains(.command),
                hasShift: flags.contains(.shift),
                hasAlt: flags.contains(.option),
                hasControl: flags.contains(.control)))
    }

    private static func isArrowUp(characters: String?, keyCode: UInt16?) -> Bool {
        if let keyCode { return Int(keyCode) == kVK_UpArrow }
        return characters == "\u{F700}"
    }

    private static func isArrowDown(characters: String?, keyCode: UInt16?) -> Bool {
        if let keyCode { return Int(keyCode) == kVK_DownArrow }
        return characters == "\u{F701}"
    }

    private static func shortcutKey(characters: String?, keyCode: UInt16?) -> ShortcutKey? {
        if let keyCode {
            switch Int(keyCode) {
            case kVK_Return, kVK_ANSI_KeypadEnter: return .enter
            case kVK_Delete: return .backspace
            case kVK_UpArrow: return .arrowUp
            case kVK_DownArrow: return .arrowDown
            case kVK_LeftArrow: return .arrowLeft
            case kVK_RightArrow: return .arrowRight
            case kVK_ANSI_LeftBracket: return .bracketLeft
            case kVK_ANSI_RightBracket: return .bracketRight
            default: break
            }
        }
        guard let characters, !characters.isEmpty else { return nil }
        switch characters {
        case "\r", "\u{3}": return .enter
        case "\u{7F}", "\u{8}": return .backspace
        case "\u{F700}": return .arrowUp
        case "\u{F701}": return .arrowDown
        case "\u{F702}": return .arrowLeft
        case "\u{F703}": return .arrowRight
        case "[": return .bracketLeft
        case "]": return .bracketRight
        case "\t": return .tab
        case " ": return .space
        default:
            if let fKey = Self.functionKey(characters: characters) {
                return fKey
            }
            let upper = characters.uppercased()
            guard upper.count == 1, let ch = upper.first, let scalar = upper.unicodeScalars.first else {
                return nil
            }
            if scalar.value >= UInt32(UInt8(ascii: "A")), scalar.value <= UInt32(UInt8(ascii: "Z")) {
                return .letter(ch)
            }
            if scalar.value >= UInt32(UInt8(ascii: "0")), scalar.value <= UInt32(UInt8(ascii: "9")) {
                return .digit(UInt8(scalar.value - UInt32(UInt8(ascii: "0"))))
            }
            return nil
        }
    }

    private static func functionKey(characters: String?) -> ShortcutKey? {
        guard let characters, characters.unicodeScalars.count == 1,
            let scalar = characters.unicodeScalars.first
        else { return nil }
        let code = Int(scalar.value)
        guard code >= NSF1FunctionKey, code <= NSF12FunctionKey else { return nil }
        return .function(UInt8(code - NSF1FunctionKey + 1))
    }

    var selector: Selector? {
        switch self {
        case .cut: return #selector(NSText.cut(_:))
        case .copy: return #selector(NSText.copy(_:))
        case .paste: return #selector(NSText.paste(_:))
        case .selectAll: return #selector(NSText.selectAll(_:))
        case .undo: return Selector(("undo:"))
        case .redo: return Selector(("redo:"))
        default: return nil
        }
    }
}

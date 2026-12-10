import Carbon.HIToolbox

/// What a W3C `KeyboardEvent.code` is on a Mac keyboard.
public enum MacKey: Equatable, Sendable {
    /// A virtual key code (`kVK_*`, Events.h).
    case key(UInt32)
    /// The core accepts the code, but no Mac key has it (F21-F24, Insert).
    case unsupported
}

/// The W3C physical key codes of `core/flash-core/src/hotkey.rs` mapped to Mac virtual key codes.
/// Both name physical keys by their position on a US ANSI keyboard (Events.h: the codes "identify
/// physical keys on a keyboard"), so a combo means the same key on every layout.
public enum KeyCodes {
    public static func macKey(for code: String) -> MacKey? {
        if let key = named[code] { return key }
        if let letter = code.suffix(afterPrefix: "Key"), letter.count == 1, let key = letters[letter] {
            return .key(UInt32(key))
        }
        if let digit = code.suffix(afterPrefix: "Digit"), digit.count == 1, let key = digits[digit] {
            return .key(UInt32(key))
        }
        if let digit = code.suffix(afterPrefix: "Numpad"), digit.count == 1, let key = keypadDigits[digit] {
            return .key(UInt32(key))
        }
        if let number = code.suffix(afterPrefix: "F"), !number.hasPrefix("0"), let n = Int(number) {
            if let key = functionKeys[n] { return .key(UInt32(key)) }
            // The SDK stops at kVK_F20; the core accepts up to F24.
            if (21...24).contains(n) { return .unsupported }
        }
        return nil
    }

    /// The W3C code of a Mac key code, for the shortcut recorder; nil for a key the core has no
    /// code for.
    public static func code(forKeyCode keyCode: UInt32) -> String? {
        reverse[keyCode]
    }

    private static let reverse: [UInt32: String] = {
        var out: [UInt32: String] = [:]
        for (code, key) in named {
            if case .key(let value) = key { out[value] = code }
        }
        for (letter, value) in letters { out[UInt32(value)] = "Key\(letter)" }
        for (digit, value) in digits { out[UInt32(value)] = "Digit\(digit)" }
        for (digit, value) in keypadDigits { out[UInt32(value)] = "Numpad\(digit)" }
        for (number, value) in functionKeys { out[UInt32(value)] = "F\(number)" }
        return out
    }()

    private static let named: [String: MacKey] = [
        "Space": .key(UInt32(kVK_Space)),
        "Enter": .key(UInt32(kVK_Return)),
        "Tab": .key(UInt32(kVK_Tab)),
        "Escape": .key(UInt32(kVK_Escape)),
        // W3C "Backspace" is the Mac Delete key; W3C "Delete" is forward delete.
        "Backspace": .key(UInt32(kVK_Delete)),
        "Delete": .key(UInt32(kVK_ForwardDelete)),
        // Mac keyboards have no Insert key (the Help key sits there on old ones, and is not it).
        "Insert": .unsupported,
        "Home": .key(UInt32(kVK_Home)),
        "End": .key(UInt32(kVK_End)),
        "PageUp": .key(UInt32(kVK_PageUp)),
        "PageDown": .key(UInt32(kVK_PageDown)),
        "ArrowUp": .key(UInt32(kVK_UpArrow)),
        "ArrowDown": .key(UInt32(kVK_DownArrow)),
        "ArrowLeft": .key(UInt32(kVK_LeftArrow)),
        "ArrowRight": .key(UInt32(kVK_RightArrow)),
        "Minus": .key(UInt32(kVK_ANSI_Minus)),
        "Equal": .key(UInt32(kVK_ANSI_Equal)),
        "BracketLeft": .key(UInt32(kVK_ANSI_LeftBracket)),
        "BracketRight": .key(UInt32(kVK_ANSI_RightBracket)),
        "Backslash": .key(UInt32(kVK_ANSI_Backslash)),
        "Semicolon": .key(UInt32(kVK_ANSI_Semicolon)),
        "Quote": .key(UInt32(kVK_ANSI_Quote)),
        "Backquote": .key(UInt32(kVK_ANSI_Grave)),
        "Comma": .key(UInt32(kVK_ANSI_Comma)),
        "Period": .key(UInt32(kVK_ANSI_Period)),
        "Slash": .key(UInt32(kVK_ANSI_Slash)),
        "IntlBackslash": .key(UInt32(kVK_ISO_Section)),
        "NumpadAdd": .key(UInt32(kVK_ANSI_KeypadPlus)),
        "NumpadSubtract": .key(UInt32(kVK_ANSI_KeypadMinus)),
        "NumpadMultiply": .key(UInt32(kVK_ANSI_KeypadMultiply)),
        "NumpadDivide": .key(UInt32(kVK_ANSI_KeypadDivide)),
        "NumpadDecimal": .key(UInt32(kVK_ANSI_KeypadDecimal)),
        "NumpadEnter": .key(UInt32(kVK_ANSI_KeypadEnter)),
    ]

    private static let letters: [Substring: Int] = [
        "A": kVK_ANSI_A, "B": kVK_ANSI_B, "C": kVK_ANSI_C, "D": kVK_ANSI_D, "E": kVK_ANSI_E,
        "F": kVK_ANSI_F, "G": kVK_ANSI_G, "H": kVK_ANSI_H, "I": kVK_ANSI_I, "J": kVK_ANSI_J,
        "K": kVK_ANSI_K, "L": kVK_ANSI_L, "M": kVK_ANSI_M, "N": kVK_ANSI_N, "O": kVK_ANSI_O,
        "P": kVK_ANSI_P, "Q": kVK_ANSI_Q, "R": kVK_ANSI_R, "S": kVK_ANSI_S, "T": kVK_ANSI_T,
        "U": kVK_ANSI_U, "V": kVK_ANSI_V, "W": kVK_ANSI_W, "X": kVK_ANSI_X, "Y": kVK_ANSI_Y,
        "Z": kVK_ANSI_Z,
    ]

    private static let digits: [Substring: Int] = [
        "0": kVK_ANSI_0, "1": kVK_ANSI_1, "2": kVK_ANSI_2, "3": kVK_ANSI_3, "4": kVK_ANSI_4,
        "5": kVK_ANSI_5, "6": kVK_ANSI_6, "7": kVK_ANSI_7, "8": kVK_ANSI_8, "9": kVK_ANSI_9,
    ]

    private static let keypadDigits: [Substring: Int] = [
        "0": kVK_ANSI_Keypad0, "1": kVK_ANSI_Keypad1, "2": kVK_ANSI_Keypad2, "3": kVK_ANSI_Keypad3,
        "4": kVK_ANSI_Keypad4, "5": kVK_ANSI_Keypad5, "6": kVK_ANSI_Keypad6, "7": kVK_ANSI_Keypad7,
        "8": kVK_ANSI_Keypad8, "9": kVK_ANSI_Keypad9,
    ]

    private static let functionKeys: [Int: Int] = [
        1: kVK_F1, 2: kVK_F2, 3: kVK_F3, 4: kVK_F4, 5: kVK_F5, 6: kVK_F6, 7: kVK_F7, 8: kVK_F8,
        9: kVK_F9, 10: kVK_F10, 11: kVK_F11, 12: kVK_F12, 13: kVK_F13, 14: kVK_F14, 15: kVK_F15,
        16: kVK_F16, 17: kVK_F17, 18: kVK_F18, 19: kVK_F19, 20: kVK_F20,
    ]
}

extension String {
    func suffix(afterPrefix prefix: String) -> Substring? {
        hasPrefix(prefix) ? dropFirst(prefix.count) : nil
    }
}

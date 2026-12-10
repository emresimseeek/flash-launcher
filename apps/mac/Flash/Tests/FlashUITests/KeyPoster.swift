import Carbon.HIToolbox
import CoreGraphics
import Darwin
import Foundation

/// Real key events at the HID tap, as a keyboard would send them. That Carbon hotkeys match events
/// posted there is not documented (CGEvent.h only says the event goes "immediately before any event
/// taps"); step 2 is the proof on this Mac.
enum KeyPoster {
    // One source per event: CGEventSource is not Sendable, so it is not kept in a static.
    private static var source: CGEventSource? { CGEventSource(stateID: .hidSystemState) }

    /// Letters by ANSI key position; the preflight checks for the ABC or US layout, because
    /// `CGEventKeyboardSetUnicodeString` may be ignored by "application frameworks" (CGEvent.h).
    static let letters: [Character: Int] = [
        "a": kVK_ANSI_A, "b": kVK_ANSI_B, "c": kVK_ANSI_C, "d": kVK_ANSI_D, "e": kVK_ANSI_E, "f": kVK_ANSI_F,
        "g": kVK_ANSI_G, "h": kVK_ANSI_H, "i": kVK_ANSI_I, "j": kVK_ANSI_J, "k": kVK_ANSI_K, "l": kVK_ANSI_L,
        "m": kVK_ANSI_M, "n": kVK_ANSI_N, "o": kVK_ANSI_O, "p": kVK_ANSI_P, "q": kVK_ANSI_Q, "r": kVK_ANSI_R,
        "s": kVK_ANSI_S, "t": kVK_ANSI_T, "u": kVK_ANSI_U, "v": kVK_ANSI_V, "w": kVK_ANSI_W, "x": kVK_ANSI_X,
        "y": kVK_ANSI_Y, "z": kVK_ANSI_Z,
    ]

    static func key(_ code: Int, down: Bool, flags: CGEventFlags = []) {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down) else {
            return
        }
        event.flags = flags
        event.post(tap: .cghidEventTap)
    }

    static func tap(_ code: Int, flags: CGEventFlags = []) {
        key(code, down: true, flags: flags)
        key(code, down: false, flags: flags)
    }

    /// Modifier keys down in order, the key, then the modifiers up in reverse; every modifier key is
    /// posted, as CGEvent.h asks. Returns CLOCK_UPTIME_RAW right before the key goes down.
    @discardableResult
    static func combo(_ code: Int, modifiers: [(key: Int, flag: CGEventFlags)], keyFlags: CGEventFlags = []) -> UInt64 {
        var flags: CGEventFlags = []
        for modifier in modifiers {
            flags.insert(modifier.flag)
            key(modifier.key, down: true, flags: flags)
        }
        let posted = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        key(code, down: true, flags: flags.union(keyFlags))
        key(code, down: false, flags: flags.union(keyFlags))
        for modifier in modifiers.reversed() {
            flags.remove(modifier.flag)
            key(modifier.key, down: false, flags: flags)
        }
        return posted
    }

    /// Option+Space, the default launcher hotkey.
    @discardableResult
    static func optionSpace() -> UInt64 {
        combo(kVK_Space, modifiers: [(kVK_Option, .maskAlternate)])
    }

    /// The other keys a title, a sum or a file URL needs, by ANSI position, and whether Shift is
    /// held for them (ABC and U.S. place these the same).
    static let symbols: [Character: (code: Int, shift: Bool)] = [
        " ": (kVK_Space, false), "0": (kVK_ANSI_0, false), "1": (kVK_ANSI_1, false), "2": (kVK_ANSI_2, false),
        "3": (kVK_ANSI_3, false), "4": (kVK_ANSI_4, false), "5": (kVK_ANSI_5, false), "6": (kVK_ANSI_6, false),
        "7": (kVK_ANSI_7, false), "8": (kVK_ANSI_8, false), "9": (kVK_ANSI_9, false), ".": (kVK_ANSI_Period, false),
        "/": (kVK_ANSI_Slash, false), "-": (kVK_ANSI_Minus, false), "=": (kVK_ANSI_Equal, false),
        ",": (kVK_ANSI_Comma, false), "+": (kVK_ANSI_Equal, true), "*": (kVK_ANSI_8, true),
        ":": (kVK_ANSI_Semicolon, true), "_": (kVK_ANSI_Minus, true), "'": (kVK_ANSI_Quote, false),
        "\"": (kVK_ANSI_Quote, true), "#": (kVK_ANSI_3, true), "[": (kVK_ANSI_LeftBracket, false),
        "]": (kVK_ANSI_RightBracket, false), "{": (kVK_ANSI_LeftBracket, true),
        "}": (kVK_ANSI_RightBracket, true), "<": (kVK_ANSI_Comma, true), ">": (kVK_ANSI_Period, true),
    ]

    /// Types letters (capitals with Shift), digits, spaces and the symbols above; anything else is
    /// a test bug, so it stops the step.
    static func text(_ text: String) throws {
        for character in text {
            if let code = letters[character] {
                tap(code)
            } else if character.isUppercase, let lower = character.lowercased().first, let code = letters[lower] {
                combo(code, modifiers: [(kVK_Shift, .maskShift)])
            } else if let symbol = symbols[character] {
                if symbol.shift {
                    combo(symbol.code, modifiers: [(kVK_Shift, .maskShift)])
                } else {
                    tap(symbol.code)
                }
            } else {
                throw UIFailure("KeyPoster cannot type \"\(character)\"")
            }
        }
    }

    /// Command plus one key.
    static func command(_ code: Int, shift: Bool = false) {
        var modifiers: [(key: Int, flag: CGEventFlags)] = [(kVK_Command, .maskCommand)]
        if shift { modifiers.append((kVK_Shift, .maskShift)) }
        combo(code, modifiers: modifiers)
    }

    /// Control+Option+Shift+Command and a function key, with the Fn flag a keyboard sets on it.
    @discardableResult
    static func hyper(_ code: Int) -> UInt64 {
        combo(
            code,
            modifiers: [
                (kVK_Control, .maskControl), (kVK_Option, .maskAlternate), (kVK_Shift, .maskShift),
                (kVK_Command, .maskCommand),
            ], keyFlags: .maskSecondaryFn)
    }

    static func escape() { tap(kVK_Escape) }
    static func enter() { tap(kVK_Return) }
    static func down() { tap(kVK_DownArrow) }
    static func backspace() { tap(kVK_Delete) }
    static func commandBackspace() { combo(kVK_Delete, modifiers: [(kVK_Command, .maskCommand)]) }

    /// Types `text` by the key that carries each character in the current layout (the layout's
    /// own data, read on the main thread), so it types the same letters under any layout.
    static func typeInLayout(_ text: String) throws {
        let codes = try onMain { () throws -> [(Int, Bool)] in
            try text.map { character in
                if let code = layoutKey(for: character, shift: false) { return (code, false) }
                if let code = layoutKey(for: character, shift: true) { return (code, true) }
                throw UIFailure("the current layout has no key for \"\(character)\"")
            }
        }
        for (code, shift) in codes {
            if shift {
                combo(code, modifiers: [(kVK_Shift, .maskShift)])
            } else {
                tap(code)
            }
        }
    }

    /// The key that types `character` in the current layout, by the layout's `uchr` data.
    @MainActor
    static func layoutKey(for character: Character, shift: Bool, command: Bool = false) -> Int? {
        let wanted = String(character)
        return (0..<128).first { translate(UInt16($0), shift: shift, command: command) == wanted }
    }

    @MainActor
    static func translate(_ code: UInt16, shift: Bool, command: Bool) -> String? {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
            let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        var modifiers = 0
        if shift { modifiers |= shiftKey }
        if command { modifiers |= cmdKey }
        var dead: UInt32 = 0
        var length = 0
        var buffer = [UniChar](repeating: 0, count: 4)
        let status = data.withUnsafeBytes { bytes -> OSStatus in
            guard let layout = bytes.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else { return -1 }
            return UCKeyTranslate(
                layout, code, UInt16(kUCKeyActionDown), UInt32((modifiers >> 8) & 0xFF), UInt32(LMGetKbdType()),
                OptionBits(kUCKeyTranslateNoDeadKeysMask), &dead, buffer.count, &length, &buffer)
        }
        guard status == noErr, length > 0 else { return nil }
        return String(utf16CodeUnits: buffer, count: length)
    }

    /// The key whose ⌘-modified character is "v", as Flash's own layout lookup finds it.
    @MainActor
    static func commandVKey() -> Int? {
        layoutKey(for: "v", shift: false, command: true)
    }

    /// Option+E then E: the dead key and its composed letter on ABC.
    static func deadKeyE() {
        combo(kVK_ANSI_E, modifiers: [(kVK_Option, .maskAlternate)])
        tap(kVK_ANSI_E)
    }

    /// `text` plus "é" (Option+E then E on ABC).
    static func textWithAccents(_ text: String) throws {
        for character in text {
            if character == "é" {
                deadKeyE()
            } else {
                try self.text(String(character))
            }
        }
    }
}

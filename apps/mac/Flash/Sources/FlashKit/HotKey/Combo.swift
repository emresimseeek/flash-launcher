import AppKit
import Carbon.HIToolbox
import Foundation

/// Why a combo could not be used. The reason never contains the combo itself (logs stay clean).
public enum ComboError: Error, Equatable, Sendable {
    /// The setting is not a TOML basic string.
    case notAString
    case empty
    case whitespace
    case unknownModifier
    case repeatedModifier
    case unknownCode
}

/// A launcher combo in the core's canonical text: modifiers `ctrl`, `alt`, `shift`, `cmd`,
/// then one W3C `KeyboardEvent.code`.
public struct Combo: Equatable, Sendable {
    /// The text as the user wrote it, for messages only (never logged).
    public let text: String
    /// Carbon modifier masks (`controlKey`, `optionKey`, `shiftKey`, `cmdKey`).
    public let carbonModifiers: UInt32
    /// The W3C code after the last `+`.
    public let code: String
    /// The Mac key, or `.unsupported` when the core knows the code but no Mac key has it.
    public let key: MacKey

    static let modifierOrder: [(name: String, mask: Int, flag: NSEvent.ModifierFlags, display: String)] = [
        ("ctrl", controlKey, .control, "Control"),
        ("alt", optionKey, .option, "Option"),
        ("shift", shiftKey, .shift, "Shift"),
        ("cmd", cmdKey, .command, "Command"),
    ]

    public init(parsing text: String) throws(ComboError) {
        guard !text.isEmpty else { throw .empty }
        guard !text.contains(where: \.isWhitespace) else { throw .whitespace }
        var parts = text.split(separator: "+", omittingEmptySubsequences: false).map(String.init)
        let code = parts.removeLast()
        guard let key = KeyCodes.macKey(for: code) else { throw .unknownCode }
        var mask = 0
        for name in parts {
            guard let modifier = Combo.modifierOrder.first(where: { $0.name == name }) else {
                throw .unknownModifier
            }
            guard mask & modifier.mask == 0 else { throw .repeatedModifier }
            mask |= modifier.mask
        }
        self.text = text
        self.carbonModifiers = UInt32(mask)
        self.code = code
        self.key = key
    }

    /// Reads the core's setting fragment, a TOML basic string such as `"alt+Space"`.
    public static func fromSettingFragment(_ fragment: String) throws(ComboError) -> Combo {
        try Combo(parsing: unquoteBasicString(fragment))
    }

    /// The inside of a TOML string fragment (basic or literal).
    static func unquoteBasicString(_ fragment: String) throws(ComboError) -> String {
        guard let decoded = TomlList.decodeString(fragment) else { throw .notAString }
        return decoded
    }

    /// The menu text, for example "Option+Space".
    public var display: String {
        let mask = Int(carbonModifiers)
        let names = Combo.modifierOrder.filter { mask & $0.mask != 0 }.map(\.display)
        return (names + [Combo.keyDisplay(code)]).joined(separator: "+")
    }

    /// The key alone, as `display` ends ("Space", "K").
    public var keyDisplayName: String { Combo.keyDisplay(code) }

    /// True when the modifiers are exactly `hyperMask`, the set an active Hyper key sends.
    public func isHyper(mask hyperMask: UInt32?) -> Bool {
        guard let hyperMask else { return false }
        return carbonModifiers == hyperMask
    }

    private static func keyDisplay(_ code: String) -> String {
        if let rest = code.suffix(afterPrefix: "Key") ?? code.suffix(afterPrefix: "Digit") {
            return String(rest)
        }
        if let rest = code.suffix(afterPrefix: "Numpad"), rest.count == 1 {
            return "Keypad " + rest
        }
        return code
    }
}

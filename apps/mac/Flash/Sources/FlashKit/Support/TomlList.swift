import Foundation

/// A TOML string or string-array fragment, as the core reads and writes string and string-list
/// settings.
public enum TomlList {
    /// One TOML basic string (`"..."`), escaping backslashes, double quotes and control characters
    /// that TOML forbids unescaped inside basic strings.
    public static func encodeString(_ value: String) -> String {
        var out = "\""
        for scalar in value.unicodeScalars {
            switch scalar {
            case "\\": out.append("\\\\")
            case "\"": out.append("\\\"")
            case "\u{08}": out.append("\\b")
            case "\t": out.append("\\t")
            case "\n": out.append("\\n")
            case "\u{0C}": out.append("\\f")
            case "\r": out.append("\\r")
            default:
                if scalar.value < 0x20 || scalar.value == 0x7F {
                    out.append(String(format: "\\u%04X", scalar.value))
                } else {
                    out.unicodeScalars.append(scalar)
                }
            }
        }
        out.append("\"")
        return out
    }

    /// Encodes a boolean as a TOML value fragment.
    public static func encodeBool(_ value: Bool) -> String {
        value ? "true" : "false"
    }

    /// Parses a TOML bool fragment (`true` / `false`), trimming whitespace; malformed text returns nil.
    public static func decodeBool(_ fragment: String) -> Bool? {
        switch fragment.trimmingCharacters(in: .whitespacesAndNewlines) {
        case "true": true
        case "false": false
        default: nil
        }
    }

    /// Parses a TOML integer fragment, trimming whitespace; malformed text returns nil.
    public static func decodeInt(_ fragment: String) -> Int? {
        Int(fragment.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    /// `["a", "b"]`, each item escaped as a TOML basic string.
    public static func encode(_ items: [String]) -> String {
        "[" + items.map(encodeString).joined(separator: ", ") + "]"
    }

    /// Decodes one TOML basic (`"..."`) or literal (`'...'`) string fragment, or nil when it is
    /// malformed. Supports every TOML basic-string escape so values the core writes via `toml_edit`
    /// round-trip.
    public static func decodeString(_ fragment: String) -> String? {
        let text = fragment.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.count >= 2 else { return nil }
        var index = text.startIndex
        guard let decoded = parseString(in: text, at: &index), index == text.endIndex else {
            return nil
        }
        return decoded
    }

    /// The strings of an array the core wrote (`["a", 'b']`), or nil when it is not one.
    public static func decode(_ fragment: String) -> [String]? {
        let text = fragment.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.hasPrefix("["), text.hasSuffix("]") else { return nil }
        let inner = text.dropFirst().dropLast()
        var index = inner.startIndex
        var items: [String] = []
        skipWhitespace(in: inner, at: &index)
        while index < inner.endIndex {
            guard let item = parseString(in: inner, at: &index) else { return nil }
            items.append(item)
            skipWhitespace(in: inner, at: &index)
            if index < inner.endIndex {
                guard inner[index] == "," else { return nil }
                inner.formIndex(after: &index)
                skipWhitespace(in: inner, at: &index)
            }
        }
        return items
    }

    private static func skipWhitespace<S: StringProtocol>(in text: S, at index: inout S.Index) {
        while index < text.endIndex, text[index].isWhitespace {
            text.formIndex(after: &index)
        }
    }

    private static func parseString<S: StringProtocol>(in text: S, at index: inout S.Index) -> String? {
        guard index < text.endIndex else { return nil }
        let quote = text[index]
        if quote == "'" {
            return parseLiteralString(in: text, at: &index)
        }
        if quote == "\"" {
            return parseBasicString(in: text, at: &index)
        }
        return nil
    }

    private static func parseLiteralString<S: StringProtocol>(in text: S, at index: inout S.Index) -> String? {
        text.formIndex(after: &index)
        let start = index
        while index < text.endIndex {
            if text[index] == "'" {
                let value = String(text[start..<index])
                text.formIndex(after: &index)
                return value
            }
            text.formIndex(after: &index)
        }
        return nil
    }

    private static func parseBasicString<S: StringProtocol>(in text: S, at index: inout S.Index) -> String? {
        text.formIndex(after: &index)
        var out = ""
        while index < text.endIndex {
            let character = text[index]
            text.formIndex(after: &index)
            if character == "\"" {
                return out
            }
            if character == "\\" {
                guard let escaped = parseEscape(in: text, at: &index) else { return nil }
                out.append(escaped)
            } else {
                out.append(character)
            }
        }
        return nil
    }

    private static func parseEscape<S: StringProtocol>(in text: S, at index: inout S.Index) -> Character? {
        guard index < text.endIndex else { return nil }
        let code = text[index]
        text.formIndex(after: &index)
        switch code {
        case "b": return "\u{08}"
        case "t": return "\t"
        case "n": return "\n"
        case "f": return "\u{0C}"
        case "r": return "\r"
        case "\"": return "\""
        case "\\": return "\\"
        case "u": return parseHexScalar(in: text, at: &index, digits: 4)
        case "U": return parseHexScalar(in: text, at: &index, digits: 8)
        default: return nil
        }
    }

    private static func parseHexScalar<S: StringProtocol>(
        in text: S, at index: inout S.Index, digits: Int
    ) -> Character? {
        let start = index
        for _ in 0..<digits {
            guard index < text.endIndex else { return nil }
            text.formIndex(after: &index)
        }
        guard let value = UInt32(text[start..<index], radix: 16), let scalar = Unicode.Scalar(value) else {
            return nil
        }
        return Character(scalar)
    }
}

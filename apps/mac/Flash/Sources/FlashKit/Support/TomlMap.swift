import Foundation

/// TOML inline tables of strings, the fragment form the core uses for StringMap settings
/// (`{ "com.apple.Terminal" = "ctrl_shift_v", Safari = "type" }`).
public enum TomlMap {
    /// Keys sorted, so the written config line stays stable between saves.
    public static func encode(_ map: [String: String]) -> String {
        guard !map.isEmpty else { return "{}" }
        let pairs = map.keys.sorted().map { key in
            "\(TomlList.encodeString(key)) = \(TomlList.encodeString(map[key] ?? ""))"
        }
        return "{ " + pairs.joined(separator: ", ") + " }"
    }

    /// The pairs of an inline table the core wrote, or nil when the fragment is not one. Keys may be
    /// bare (`a-b_c`), quoted, or dotted (`a.b = "x"`, read back as the key `a.b`).
    public static func decode(_ fragment: String) -> [String: String]? {
        let text = fragment.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.hasPrefix("{"), text.hasSuffix("}") else { return nil }
        let inner = String(text.dropFirst().dropLast())
        var scanner = Scanner(text: inner)
        var out: [String: String] = [:]
        scanner.skipWhitespace()
        while !scanner.isAtEnd {
            guard let key = scanner.readKey() else { return nil }
            scanner.skipWhitespace()
            guard scanner.consume("=") else { return nil }
            scanner.skipWhitespace()
            guard let value = scanner.readQuoted() else { return nil }
            out[key] = value
            scanner.skipWhitespace()
            if !scanner.isAtEnd {
                guard scanner.consume(",") else { return nil }
                scanner.skipWhitespace()
            }
        }
        return out
    }

    private struct Scanner {
        let chars: [Character]
        var index = 0

        init(text: String) { chars = Array(text) }

        var isAtEnd: Bool { index >= chars.count }

        mutating func skipWhitespace() {
            while index < chars.count, chars[index].isWhitespace { index += 1 }
        }

        mutating func consume(_ character: Character) -> Bool {
            guard index < chars.count, chars[index] == character else { return false }
            index += 1
            return true
        }

        /// One key, joining dotted parts with `.` so a dotted bundle id survives either spelling.
        mutating func readKey() -> String? {
            var parts: [String] = []
            while true {
                skipWhitespace()
                guard let part = readQuoted() ?? readBare() else { return nil }
                parts.append(part)
                skipWhitespace()
                guard consume(".") else { break }
            }
            return parts.joined(separator: ".")
        }

        mutating func readBare() -> String? {
            let start = index
            while index < chars.count, chars[index].isASCII,
                chars[index].isLetter || chars[index].isNumber || chars[index] == "_" || chars[index] == "-"
            {
                index += 1
            }
            return index > start ? String(chars[start..<index]) : nil
        }

        /// A basic or literal string, decoded with the list codec so escapes match the core's writer.
        mutating func readQuoted() -> String? {
            guard index < chars.count, chars[index] == "\"" || chars[index] == "'" else { return nil }
            let quote = chars[index]
            var end = index + 1
            while end < chars.count {
                if quote == "\"", chars[end] == "\\" {
                    end += 2
                    continue
                }
                if chars[end] == quote { break }
                end += 1
            }
            guard end < chars.count else { return nil }
            let raw = String(chars[index...end])
            guard let decoded = TomlList.decodeString(raw) else { return nil }
            index = end + 1
            return decoded
        }
    }
}

extension CoreClient {
    /// A StringMap setting, or an empty map when it is missing or malformed.
    public func stringMapSetting(_ key: String) -> [String: String] {
        guard let raw = try? setting(key) else { return [:] }
        return TomlMap.decode(raw) ?? [:]
    }

    /// A StringList setting, or an empty list when it is missing or malformed.
    public func stringListSetting(_ key: String) -> [String] {
        guard let raw = try? setting(key) else { return [] }
        return TomlList.decode(raw) ?? []
    }
}

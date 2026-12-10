import Foundation

/// Pure language-pair resolution and line-splitting helpers for Translate and Define Word.
public enum LanguageChoice {
    /// Fixed English locale so language display names match the English core copy on every Mac.
    public static let languageNameLocale = Locale(identifier: "en")
    /// Maximum UTF-8 bytes sent to Apple Translation in one batch (~3,000 words).
    public static let maxTranslateInputBytes = 16_384
    /// Maximum trimmed UTF-8 bytes accepted by Define Word.
    public static let maxDefineInputBytes = 1024
    /// Prior probability hint for the user's primary target language in `NLLanguageRecognizer`.
    public static let targetLanguageHint = 0.5
    /// Prior probability hint for the user's secondary language in `NLLanguageRecognizer`.
    public static let secondaryLanguageHint = 0.25

    public enum TargetResolution: Equatable, Sendable {
        case pair(source: Locale.Language, target: Locale.Language)
        case sameLanguage(Locale.Language)
    }

    /// Resolves the primary target language from settings or `preferredLanguages`.
    public static func primaryTarget(
        settings: LanguageSettings,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> Locale.Language {
        if !settings.targetCode.isEmpty {
            return Locale.Language(identifier: settings.targetCode)
        }
        if let first = preferredLanguages.first, !first.isEmpty {
            return Locale.Language(identifier: first)
        }
        return Locale.Language(identifier: "en")
    }

    /// Resolves the secondary language used when the input is already in the primary target.
    public static func secondaryTarget(
        settings: LanguageSettings,
        primary: Locale.Language,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> Locale.Language? {
        if !settings.secondaryCode.isEmpty {
            let configured = Locale.Language(identifier: settings.secondaryCode)
            return isSameLanguage(configured, primary) ? nil : configured
        }
        let english = Locale.Language(identifier: "en")
        if !isSameLanguage(primary, english) {
            return english
        }
        for code in preferredLanguages.dropFirst() {
            let candidate = Locale.Language(identifier: code)
            if !isSameLanguage(candidate, primary) {
                return candidate
            }
        }
        return nil
    }

    /// Picks the target language for a detected `source` language.
    public static func resolvePair(
        detectedSource: Locale.Language,
        settings: LanguageSettings,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> TargetResolution {
        let primary = primaryTarget(settings: settings, preferredLanguages: preferredLanguages)
        if !isSameLanguage(detectedSource, primary) {
            return .pair(source: detectedSource, target: primary)
        }
        if let secondary = secondaryTarget(
            settings: settings,
            primary: primary,
            preferredLanguages: preferredLanguages
        ), !isSameLanguage(detectedSource, secondary) {
            return .pair(source: detectedSource, target: secondary)
        }
        return .sameLanguage(primary)
    }

    /// Compares two languages by language code and script, ignoring region so `en-US` and `en-GB`
    /// are treated as the same language.
    public static func isSameLanguage(_ lhs: Locale.Language, _ rhs: Locale.Language) -> Bool {
        guard let lc = lhs.languageCode?.identifier.lowercased(),
            let rc = rhs.languageCode?.identifier.lowercased(),
            lc == rc
        else { return false }
        let ls = lhs.script?.identifier.lowercased()
        let rs = rhs.script?.identifier.lowercased()
        if let ls, let rs {
            return ls == rs
        }
        return true
    }

    /// English display name for a language (never reads `Locale.current`).
    public static func englishName(for language: Locale.Language) -> String {
        let code = language.minimalIdentifier
        if let name = languageNameLocale.localizedString(forLanguageCode: code), !name.isEmpty {
            return name
        }
        if let base = language.languageCode?.identifier,
            let name = languageNameLocale.localizedString(forLanguageCode: base), !name.isEmpty
        {
            return name
        }
        return code
    }

    /// One line piece from splitting text for line-by-line batch translation.
    public struct LinePart: Equatable, Sendable {
        public let text: String
        public let lineBreak: String
        public let needsTranslation: Bool
    }

    /// Splits `text` on LF while preserving any preceding CR with the break. Lines containing only
    /// whitespace are kept intact and never sent to the translator.
    public static func splitLines(_ text: String) -> [LinePart] {
        var parts: [LinePart] = []
        let scalars = text.unicodeScalars
        var lineStart = scalars.startIndex
        var idx = scalars.startIndex
        while idx < scalars.endIndex {
            if scalars[idx] == "\n" {
                let hasCR = idx > lineStart && scalars[scalars.index(before: idx)] == "\r"
                let contentEnd = hasCR ? scalars.index(before: idx) : idx
                let content = String(scalars[lineStart..<contentEnd])
                let brk = hasCR ? "\r\n" : "\n"
                let nonEmpty = !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                parts.append(LinePart(text: content, lineBreak: brk, needsTranslation: nonEmpty))
                idx = scalars.index(after: idx)
                lineStart = idx
            } else {
                idx = scalars.index(after: idx)
            }
        }
        if lineStart < scalars.endIndex || parts.isEmpty {
            let content = String(scalars[lineStart..<scalars.endIndex])
            let nonEmpty = !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            parts.append(LinePart(text: content, lineBreak: "", needsTranslation: nonEmpty))
        }
        return parts
    }

    /// Rejoins translated line outputs with the untouched whitespace lines and original breaks.
    public static func joinLines(_ parts: [LinePart], translated: [String]) -> String {
        var out = ""
        var tIdx = 0
        for part in parts {
            if part.needsTranslation, tIdx < translated.count {
                out.append(translated[tIdx])
                tIdx += 1
            } else {
                out.append(part.text)
            }
            out.append(part.lineBreak)
        }
        return out
    }
}

import CoreServices
import FlashCore
import Foundation

/// Runs macOS Dictionary Services lookups on a dedicated serial `.utility` queue.
public final class DefinitionLookup: @unchecked Sendable {
    private let queue = DispatchQueue(label: "flash.define", qos: .utility)

    public init() {}

    /// Pure UTF-16 slice helper matching `CFRange` units returned by `DCSGetTermRangeInString`.
    public static func sliceTerm(in text: String, location: Int, length: Int) -> String? {
        guard location >= 0, length > 0 else { return nil }
        let nsRange = NSRange(location: location, length: length)
        guard let swiftRange = Range(nsRange, in: text) else { return nil }
        return String(text[swiftRange])
    }

    /// Looks up `text` in all active system dictionaries off the main thread.
    public func define(_ text: String) async -> LookupOutcome {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return LookupOutcome(status: .noResult)
        }
        if trimmed.utf8.count > LanguageChoice.maxDefineInputBytes {
            return LookupOutcome(status: .tooLong)
        }
        return await withCheckedContinuation { continuation in
            queue.async {
                let outcome = Self.runSync(trimmed)
                continuation.resume(returning: outcome)
            }
        }
    }

    private static func runSync(_ trimmed: String) -> LookupOutcome {
        let cfText = trimmed as CFString
        let range = DCSGetTermRangeInString(nil, cfText, 0)
        if range.location == kCFNotFound || range.length <= 0 {
            return LookupOutcome(status: .noResult)
        }
        guard let rawDef = DCSCopyTextDefinition(nil, cfText, range) else {
            return LookupOutcome(status: .noResult)
        }
        let definition = rawDef.takeRetainedValue() as String
        guard let term = sliceTerm(in: trimmed, location: range.location, length: range.length) else {
            return LookupOutcome(status: .noResult)
        }
        return LookupOutcome(status: .ok, result: definition, term: term, lines: 1)
    }
}

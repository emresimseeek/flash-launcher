import FlashCore
import Foundation

/// User's language configuration from `[translate]` settings.
public struct LanguageSettings: Equatable, Sendable {
    public var targetCode: String
    public var secondaryCode: String

    public init(targetCode: String = "", secondaryCode: String = "") {
        self.targetCode = targetCode
        self.secondaryCode = secondaryCode
    }
}

/// Outcome returned by a `LookupServices` call before handing to the core.
public struct LookupOutcome: Equatable, Sendable {
    public var status: LookupStatus
    public var result: String
    public var term: String
    public var fromName: String
    public var toName: String
    /// Number of non-empty lines sent to the translation batch (1 for define or status rows).
    public var lines: Int
    /// True when the OS session was cancelled on leave/hide and this outcome should be dropped.
    public var isCancelled: Bool

    public init(
        status: LookupStatus,
        result: String = "",
        term: String = "",
        fromName: String = "",
        toName: String = "",
        lines: Int = 0,
        isCancelled: Bool = false
    ) {
        self.status = status
        self.result = result
        self.term = term
        self.fromName = fromName
        self.toName = toName
        self.lines = lines
        self.isCancelled = isCancelled
    }
}

/// Abstraction over OS translation and dictionary lookups so unit tests and `--system-runner record`
/// never touch Translation, NaturalLanguage, or Dictionary Services.
public protocol LookupServices: AnyObject, Sendable {
    func translate(_ text: String, languages: LanguageSettings) async -> LookupOutcome
    func define(_ text: String) async -> LookupOutcome
    func release()
}

/// Recording twin chosen by `--system-runner record` (timing mode only). Answers from a fixed
/// table without loading Translation, NaturalLanguage, or Dictionary Services.
public final class RecordedLookups: LookupServices, @unchecked Sendable {
    public static let maxResultBytes = 65_536

    private let onRecordShowDefinition: (@Sendable () -> Void)?

    public init(onRecordShowDefinition: (@Sendable () -> Void)? = nil) {
        self.onRecordShowDefinition = onRecordShowDefinition
    }

    public func translate(_ text: String, languages: LanguageSettings) async -> LookupOutcome {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.utf8.count > LanguageChoice.maxTranslateInputBytes {
            return LookupOutcome(status: .tooLong)
        }
        if let statusOutcome = parseStatusCommand(trimmed, isTranslate: true) {
            return statusOutcome
        }
        if trimmed == "hello world" {
            return LookupOutcome(
                status: .ok,
                result: "merhaba dünya",
                fromName: "English",
                toName: "Turkish",
                lines: 1
            )
        }
        if trimmed.hasPrefix("long") {
            let repeated = String(repeating: "a", count: Self.maxResultBytes)
            return LookupOutcome(
                status: .ok,
                result: repeated,
                fromName: "English",
                toName: "Turkish",
                lines: 1
            )
        }
        return LookupOutcome(
            status: .ok,
            result: "çeviri",
            fromName: "English",
            toName: "Turkish",
            lines: max(1, text.split(separator: "\n", omittingEmptySubsequences: false).count)
        )
    }

    public func define(_ text: String) async -> LookupOutcome {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.utf8.count > LanguageChoice.maxDefineInputBytes {
            return LookupOutcome(status: .tooLong)
        }
        if let statusOutcome = parseStatusCommand(trimmed, isTranslate: false) {
            return statusOutcome
        }
        if trimmed.lowercased() == "serendipity" {
            return LookupOutcome(
                status: .ok,
                result:
                    "serendipity | noun | the occurrence and development of events by chance in a happy or beneficial way.",
                term: "serendipity",
                lines: 1
            )
        }
        return LookupOutcome(status: .noResult)
    }

    public func release() {}

    public func recordShowDefinition() {
        onRecordShowDefinition?()
    }

    private func parseStatusCommand(_ trimmed: String, isTranslate: Bool) -> LookupOutcome? {
        guard trimmed.hasPrefix("status:") else { return nil }
        let name = String(trimmed.dropFirst("status:".count))
        switch name {
        case "not_installed" where isTranslate:
            return LookupOutcome(status: .notInstalled, fromName: "English", toName: "Turkish")
        case "unsupported" where isTranslate:
            return LookupOutcome(status: .unsupported, fromName: "English", toName: "Turkish")
        case "same_language" where isTranslate:
            return LookupOutcome(status: .sameLanguage, fromName: "English", toName: "English")
        case "undetected" where isTranslate:
            return LookupOutcome(status: .undetected)
        case "no_result" where !isTranslate:
            return LookupOutcome(status: .noResult)
        case "too_long":
            return LookupOutcome(status: .tooLong)
        case "failed":
            return LookupOutcome(status: .failed)
        default:
            return nil
        }
    }
}

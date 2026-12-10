import FlashCore
import Foundation
import NaturalLanguage
import Translation

/// Real macOS on-device translation and dictionary lookup implementation.
/// Created lazily on first use and releases all OS objects on `release()`.
public final class AppleLookups: LookupServices, @unchecked Sendable {
    private let detectQueue = DispatchQueue(label: "flash.translate", qos: .userInitiated)
    private let definition = DefinitionLookup()
    private let lock = NSLock()

    // Protected by `lock` (and `recognizer` is only touched on `detectQueue`).
    private var recognizer: NLLanguageRecognizer?
    private var availability: LanguageAvailability?
    private var supportedLanguagesCache: [Locale.Language]?
    private var activeSession: TranslationSession?
    private var activePair: (Locale.Language, Locale.Language)?

    public init() {}

    /// Pure mapping from `LanguageAvailability.Status` to `LookupStatus` (nil means `.installed`).
    public static func mapAvailabilityStatus(
        _ status: LanguageAvailability.Status,
        fromName: String,
        toName: String
    ) -> LookupOutcome? {
        switch status {
        case .installed:
            return nil
        case .supported:
            return LookupOutcome(status: .notInstalled, fromName: fromName, toName: toName)
        case .unsupported:
            return LookupOutcome(status: .unsupported, fromName: fromName, toName: toName)
        @unknown default:
            return LookupOutcome(status: .failed)
        }
    }

    /// Pure mapping from `TranslationError` (or arbitrary `Error`) to `LookupOutcome`.
    public static func mapTranslationError(
        _ error: Error,
        fromName: String,
        toName: String
    ) -> LookupOutcome {
        if TranslationError.alreadyCancelled ~= error {
            return LookupOutcome(status: .failed, isCancelled: true)
        }
        if TranslationError.notInstalled ~= error {
            return LookupOutcome(status: .notInstalled, fromName: fromName, toName: toName)
        }
        if TranslationError.unsupportedSourceLanguage ~= error
            || TranslationError.unsupportedTargetLanguage ~= error
            || TranslationError.unsupportedLanguagePairing ~= error
        {
            return LookupOutcome(status: .unsupported, fromName: fromName, toName: toName)
        }
        if TranslationError.unableToIdentifyLanguage ~= error {
            return LookupOutcome(status: .undetected)
        }
        return LookupOutcome(status: .failed)
    }

    /// Creates a `LanguageAvailability` with `.lowLatency` on macOS 26.4+ so traditional models
    /// are used explicitly.
    public static func makeAvailability() -> LanguageAvailability {
        if #available(macOS 26.4, *) {
            return LanguageAvailability(preferredStrategy: .lowLatency)
        }
        return LanguageAvailability()
    }

    /// Creates a `TranslationSession` with `.lowLatency` on macOS 26.4+.
    private static func makeSession(
        source: Locale.Language,
        target: Locale.Language
    ) -> TranslationSession {
        if #available(macOS 26.4, *) {
            return TranslationSession(
                installedSource: source,
                target: target,
                preferredStrategy: .lowLatency
            )
        }
        return TranslationSession(installedSource: source, target: target)
    }

    public func translate(_ text: String, languages: LanguageSettings) async -> LookupOutcome {
        if text.utf8.count > LanguageChoice.maxTranslateInputBytes {
            return LookupOutcome(status: .tooLong)
        }
        let supported = await loadSupportedLanguages()
        let primary = LanguageChoice.primaryTarget(settings: languages)
        let secondary = LanguageChoice.secondaryTarget(settings: languages, primary: primary)

        guard
            let detected = await detectLanguage(
                text: text,
                supported: supported,
                primary: primary,
                secondary: secondary
            )
        else {
            return LookupOutcome(status: .undetected)
        }

        let source: Locale.Language
        let target: Locale.Language
        switch LanguageChoice.resolvePair(detectedSource: detected, settings: languages) {
        case .sameLanguage(let lang):
            let name = LanguageChoice.englishName(for: lang)
            return LookupOutcome(status: .sameLanguage, fromName: name, toName: name)
        case .pair(let s, let t):
            source = s
            target = t
        }

        let fromName = LanguageChoice.englishName(for: source)
        let toName = LanguageChoice.englishName(for: target)

        let avail = getOrCreateAvailability()
        let pairStatus = await avail.status(from: source, to: target)
        if let mapped = Self.mapAvailabilityStatus(pairStatus, fromName: fromName, toName: toName) {
            return mapped
        }

        let parts = LanguageChoice.splitLines(text)
        let requests: [TranslationSession.Request] = parts.enumerated().compactMap { idx, part in
            guard part.needsTranslation else { return nil }
            return TranslationSession.Request(sourceText: part.text, clientIdentifier: String(idx))
        }
        guard !requests.isEmpty else {
            return LookupOutcome(status: .failed)
        }

        let session = sessionFor(source: source, target: target)
        do {
            let responses = try await session.translations(from: requests)
            let joined = LanguageChoice.joinLines(parts, translated: responses.map(\.targetText))
            return LookupOutcome(
                status: .ok,
                result: joined,
                fromName: fromName,
                toName: toName,
                lines: requests.count
            )
        } catch {
            return Self.mapTranslationError(error, fromName: fromName, toName: toName)
        }
    }

    public func define(_ text: String) async -> LookupOutcome {
        await definition.define(text)
    }

    public func release() {
        let sessionToCancel: TranslationSession? = lock.withLock {
            let s = activeSession
            activeSession = nil
            activePair = nil
            availability = nil
            supportedLanguagesCache = nil
            return s
        }
        sessionToCancel?.cancel()
        detectQueue.async { [weak self] in
            self?.recognizer = nil
        }
    }

    /// Number of currently live OS objects (for timing diagnostics).
    public var liveObjectCount: Int {
        lock.withLock {
            (availability == nil ? 0 : 1) + (activeSession == nil ? 0 : 1)
        }
    }

    /// Queries the Mac's supported Translation languages off the MainActor and drops the checker.
    public static func supportedLanguages() async -> [Locale.Language] {
        await Self.makeAvailability().supportedLanguages
    }

    /// Checks availability of a single pair off the MainActor and drops the checker.
    public static func availabilityStatus(
        from source: Locale.Language,
        to target: Locale.Language
    ) async -> LanguageAvailability.Status {
        await Self.makeAvailability().status(from: source, to: target)
    }

    private func getOrCreateAvailability() -> LanguageAvailability {
        lock.withLock {
            if let existing = availability { return existing }
            let created = Self.makeAvailability()
            availability = created
            return created
        }
    }

    private func loadSupportedLanguages() async -> [Locale.Language] {
        if let cached = lock.withLock({ supportedLanguagesCache }) {
            return cached
        }
        let avail = getOrCreateAvailability()
        let langs = await avail.supportedLanguages
        lock.withLock { supportedLanguagesCache = langs }
        return langs
    }

    private func sessionFor(source: Locale.Language, target: Locale.Language) -> TranslationSession {
        lock.withLock {
            if let existing = activeSession,
                let pair = activePair,
                pair.0 == source,
                pair.1 == target
            {
                return existing
            }
            let created = Self.makeSession(source: source, target: target)
            activeSession = created
            activePair = (source, target)
            return created
        }
    }

    private func detectLanguage(
        text: String,
        supported: [Locale.Language],
        primary: Locale.Language,
        secondary: Locale.Language?
    ) async -> Locale.Language? {
        let constraints = supported.map { NLLanguage(rawValue: $0.minimalIdentifier) }
        var hints: [NLLanguage: Double] = [
            NLLanguage(rawValue: primary.minimalIdentifier): LanguageChoice.targetLanguageHint
        ]
        if let secondary {
            hints[NLLanguage(rawValue: secondary.minimalIdentifier)] = LanguageChoice.secondaryLanguageHint
        }
        let fixedHints = hints
        return await withCheckedContinuation { continuation in
            detectQueue.async { [weak self] in
                guard let self else {
                    continuation.resume(returning: nil)
                    return
                }
                let rec = self.recognizer ?? NLLanguageRecognizer()
                self.recognizer = rec
                rec.reset()
                if !constraints.isEmpty {
                    rec.languageConstraints = constraints
                }
                rec.languageHints = fixedHints
                rec.processString(text)
                let dominant = rec.dominantLanguage
                rec.reset()
                guard let dominant, dominant != .undetermined else {
                    continuation.resume(returning: nil)
                    return
                }
                continuation.resume(returning: Locale.Language(identifier: dominant.rawValue))
            }
        }
    }
}

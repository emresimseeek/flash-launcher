import AppKit
import FlashCore
import Foundation
import Testing
import Translation

@testable import FlashKit

@Suite("Lookups logic")
struct LookupsTests {
    @Test func languageChoiceCoversPreferredAndSecondaryRules() {
        let turkishPrefs = ["tr-TR", "en-US"]
        let englishPrefs = ["en-US", "de-DE"]
        let onlyEnglish = ["en-US"]

        // Turkish text on Turkish-first Mac goes into English (default secondary).
        let trOut = LanguageChoice.resolvePair(
            detectedSource: Locale.Language(identifier: "tr"),
            settings: LanguageSettings(),
            preferredLanguages: turkishPrefs
        )
        #expect(trOut == .pair(source: Locale.Language(identifier: "tr"), target: Locale.Language(identifier: "en")))

        // English text on Turkish-first Mac goes into Turkish.
        let enOut = LanguageChoice.resolvePair(
            detectedSource: Locale.Language(identifier: "en"),
            settings: LanguageSettings(),
            preferredLanguages: turkishPrefs
        )
        #expect(enOut == .pair(source: Locale.Language(identifier: "en"), target: Locale.Language(identifier: "tr-TR")))

        // English-first Mac falls back to second preferred language (German).
        let deOut = LanguageChoice.resolvePair(
            detectedSource: Locale.Language(identifier: "en-GB"),
            settings: LanguageSettings(),
            preferredLanguages: englishPrefs
        )
        #expect(
            deOut == .pair(source: Locale.Language(identifier: "en-GB"), target: Locale.Language(identifier: "de-DE")))

        // No second language -> sameLanguage.
        let sameOut = LanguageChoice.resolvePair(
            detectedSource: Locale.Language(identifier: "en"),
            settings: LanguageSettings(),
            preferredLanguages: onlyEnglish
        )
        #expect(sameOut == .sameLanguage(Locale.Language(identifier: "en-US")))

        // Region does not make a language different.
        #expect(
            LanguageChoice.isSameLanguage(
                Locale.Language(identifier: "en-US"),
                Locale.Language(identifier: "en-GB")
            )
        )

        // Display names are always English.
        #expect(LanguageChoice.englishName(for: Locale.Language(identifier: "en")) == "English")
        #expect(LanguageChoice.englishName(for: Locale.Language(identifier: "tr")) == "Turkish")
    }

    @Test func linesAreSplitAndJoinedPreservingBreaksAndWhitespace() {
        let input = "hello\r\n   \nworld\n"
        let parts = LanguageChoice.splitLines(input)
        #expect(parts.count == 3)
        #expect(parts[0].needsTranslation == true)
        #expect(parts[0].lineBreak == "\r\n")
        #expect(parts[1].needsTranslation == false)
        #expect(parts[1].lineBreak == "\n")
        #expect(parts[2].needsTranslation == true)
        #expect(parts[2].lineBreak == "\n")

        let joined = LanguageChoice.joinLines(parts, translated: ["merhaba", "dünya"])
        #expect(joined == "merhaba\r\n   \ndünya\n")

        // Bare CR-only line is skipped rather than sent to the translator.
        let crParts = LanguageChoice.splitLines("\r\nhello")
        #expect(crParts.count == 2)
        #expect(crParts[0].needsTranslation == false)
        #expect(crParts[1].needsTranslation == true)
        let bareCR = LanguageChoice.splitLines("\r")
        #expect(bareCR.count == 1)
        #expect(bareCR[0].needsTranslation == false)
    }

    @Test func termIsSlicedInUTF16Units() {
        let text = "😀 serendipity"
        // 😀 is 2 UTF-16 code units, space is 1 -> "serendipity" starts at UTF-16 offset 3, length 11.
        #expect(DefinitionLookup.sliceTerm(in: text, location: 3, length: 11) == "serendipity")
        #expect(DefinitionLookup.sliceTerm(in: text, location: 99, length: 5) == nil)
        #expect(DefinitionLookup.sliceTerm(in: text, location: -1, length: 5) == nil)
    }

    @Test func availabilityAndTranslationErrorsMapToExpectedOutcomes() {
        #expect(AppleLookups.mapAvailabilityStatus(.installed, fromName: "English", toName: "Turkish") == nil)
        #expect(
            AppleLookups.mapAvailabilityStatus(.supported, fromName: "English", toName: "Turkish")?.status
                == .notInstalled
        )
        #expect(
            AppleLookups.mapAvailabilityStatus(.unsupported, fromName: "English", toName: "Turkish")?.status
                == .unsupported
        )
        #expect(
            AppleLookups.mapTranslationError(TranslationError.notInstalled, fromName: "English", toName: "Turkish")
                .status == .notInstalled
        )
        #expect(
            AppleLookups.mapTranslationError(
                TranslationError.unsupportedLanguagePairing, fromName: "English", toName: "Turkish"
            ).status == .unsupported
        )
        #expect(
            AppleLookups.mapTranslationError(
                TranslationError.unableToIdentifyLanguage, fromName: "English", toName: "Turkish"
            ).status == .undetected
        )
        #expect(
            AppleLookups.mapTranslationError(
                TranslationError.alreadyCancelled, fromName: "English", toName: "Turkish"
            ).isCancelled == true
        )
        #expect(
            AppleLookups.mapTranslationError(
                TranslationError.nothingToTranslate, fromName: "English", toName: "Turkish"
            ).status == .failed
        )
    }

    @MainActor
    @Test func hotkeyFilterOmitsAbsentCommandsOnly() {
        let all: [(combo: String, itemKey: String)] = [
            (combo: "alt+t", itemKey: "commands:absent.command"),
            (combo: "alt+s", itemKey: "commands:flash.settings"),
            (combo: "alt+a", itemKey: "apps:com.apple.Safari"),
        ]
        let filtered = AppDelegate.filterHotkeys(all, presentCommandKeys: ["commands:flash.settings"])
        #expect(filtered.map(\.itemKey) == ["commands:flash.settings", "apps:com.apple.Safari"])
    }
}

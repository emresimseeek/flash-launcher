import Foundation

/// The speech-to-text engine (`[dictation] engine`).
public enum DictationEngineKind: String, Sendable, Equatable, CaseIterable {
    /// Uses Apple on-device speech when installed, and seamlessly falls back to Apple Speech online
    /// when a language pack is not installed locally.
    case appleSpeech = "apple_speech"
    /// Strictly offline Apple Speech (`requiresOnDeviceRecognition = true` always).
    case appleOnDevice = "apple_on_device"
    /// Live OS speech partials refined on stop by local whisper.cpp (best bilingual accuracy).
    case hybridWhisper = "hybrid_whisper"
    /// Offline multilingual `whisper.cpp` running locally on CPU / Metal.
    case whisperLocal = "whisper_local"

    public var title: String {
        switch self {
        case .appleSpeech: "Apple Speech"
        case .appleOnDevice: "Apple Offline Only"
        case .hybridWhisper: "Smart Hybrid (Apple + Whisper Turbo)"
        case .whisperLocal: "Local whisper.cpp"
        }
    }

    public var subtitle: String {
        switch self {
        case .appleSpeech: "On-device when installed; automatic Apple Speech fallback if language pack is missing"
        case .appleOnDevice: "Strictly offline on this Mac; requires a downloaded macOS Dictation language pack"
        case .hybridWhisper: "Live Apple Speech preview refined locally with whisper.cpp Large v3 Turbo (Metal)"
        case .whisperLocal: "100% offline multilingual transcription powered by local whisper.cpp (Metal)"
        }
    }

    /// Whether this engine streams live partial hypotheses while speaking.
    public var supportsLivePartials: Bool {
        switch self {
        case .appleSpeech, .appleOnDevice, .hybridWhisper: true
        case .whisperLocal: false
        }
    }
}

/// Post-transcription AI cleanup mode (`[dictation_smart] ai_cleanup`).
public enum DictationAICleanupMode: String, Sendable, Equatable, CaseIterable {
    case auto
    case onDevice = "on_device"
    case flashAI = "flash_ai"
    case off

    public var title: String {
        switch self {
        case .auto: "Auto (On-Device)"
        case .onDevice: "On-Device Only"
        case .flashAI: "Flash AI"
        case .off: "Off"
        }
    }
}

/// Live availability status of a dictation locale in Apple's Speech framework.
public enum DictationLocaleStatus: String, Sendable, Equatable {
    case installedOnDevice
    case onlineOnly
    case unsupported

    public var badgeTitle: String {
        switch self {
        case .installedOnDevice: "On-Device Ready"
        case .onlineOnly: "Online Fallback"
        case .unsupported: "Unsupported"
        }
    }
}

/// One selectable dictation language in Settings > Dictation (`[dictation_locale] language`).
public struct DictationLocaleOption: Identifiable, Equatable, Sendable {
    public let id: String
    public let label: String
    public let status: DictationLocaleStatus

    public init(id: String, label: String, status: DictationLocaleStatus) {
        self.id = id
        self.label = label
        self.status = status
    }
}

/// How the Dictate hotkey starts and stops a recording (`[dictation] hotkey_mode`).
public enum DictationTriggerMode: String, Sendable, Equatable, CaseIterable {
    case toggle
    case hold
    case doubleTap = "double_tap"

    public var title: String {
        switch self {
        case .toggle: "Toggle"
        case .hold: "Hold"
        case .doubleTap: "Double-Tap"
        }
    }
}

/// What happens to the Mac's sound while the microphone listens (`[dictation] duck_audio`).
public enum DictationDuckMode: String, Sendable, Equatable, CaseIterable {
    case off, duck, mute

    public var title: String {
        switch self {
        case .off: "Off"
        case .duck: "Duck"
        case .mute: "Mute"
        }
    }
}

/// The text style the core applies after transcription.
public enum DictationStyle: String, Sendable, Equatable, CaseIterable, Codable {
    case formal, casual, code, raw

    public var title: String {
        switch self {
        case .formal: "Formal"
        case .casual: "Casual"
        case .code: "Code"
        case .raw: "Raw"
        }
    }
}

/// Where the text of one dictation goes.
public enum DictationTarget: Equatable, Sendable {
    /// Pasted at the cursor of the app that was in front when dictation started.
    case cursor(bundleID: String?)
    /// Appended to today's Flash Note.
    case note
    /// Handed to another Flash surface (Quick AI, AI Chat) through `DictationController.onHandoff`.
    case handoff
}

/// The whisper.cpp model sizes Flash offers, each a file from the whisper.cpp project's model
/// repository with the SHA-1 its `models/README.md` lists.
public enum WhisperModelSize: String, Sendable, Equatable, CaseIterable {
    case tiny, base, small, turbo

    public var fileName: String {
        switch self {
        case .tiny: "ggml-tiny.en.bin"
        case .base: "ggml-base.bin"
        case .small: "ggml-small.bin"
        case .turbo: "ggml-large-v3-turbo-q5_0.bin"
        }
    }

    public var sha1: String {
        switch self {
        case .tiny: "c78c86eb1a8faa21b369bcd33207cc90d64ae9df"
        case .base: "465707469ff3a37a2b9b8d8f89f2f99de7299dac"
        case .small: "55356645c2b361a969dfd0ef2c5a50d530afd8d5"
        case .turbo: "e050f7970618a659205450ad97eb95a18d69c9ee"
        }
    }

    public var downloadURL: URL {
        URL(string: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/\(fileName)")
            ?? URL(fileURLWithPath: "/")
    }

    public var title: String {
        switch self {
        case .tiny: "Tiny (English, 75 MB)"
        case .base: "Base (Multilingual, 142 MB)"
        case .small: "Small (Multilingual, 466 MB)"
        case .turbo: "Large v3 Turbo (Multilingual · Best Tech, 547 MB)"
        }
    }
}

/// One saved dictation as the core lists it (camelCase).
public struct DictationHistoryItem: Codable, Sendable, Equatable, Identifiable {
    public var id: String
    public var text: String
    public var appId: String
    public var style: String
    public var durationMs: Int64
    public var createdAtMs: Int64

    public init(id: String, text: String, appId: String, style: String, durationMs: Int64, createdAtMs: Int64) {
        self.id = id
        self.text = text
        self.appId = appId
        self.style = style
        self.durationMs = durationMs
        self.createdAtMs = createdAtMs
    }

    public var createdAt: Date { Date(timeIntervalSince1970: TimeInterval(createdAtMs) / DictationMetrics.msPerSecond) }
}

/// The core's `format_text` reply.
public struct DictationFormatted: Codable, Sendable, Equatable {
    public var text: String
    public var style: String

    public var parsedStyle: DictationStyle { DictationStyle(rawValue: style) ?? .raw }
}

/// The core's `resolve_hints` reply.
public struct DictationResolvedHints: Codable, Sendable, Equatable {
    public var contextualStrings: [String]
    public var whisperPrompt: String
    public var effectiveTerms: [String]
}

/// The core's `ai_cleanup_prompt` reply.
public struct DictationCleanupPrompts: Codable, Sendable, Equatable {
    public var systemPrompt: String
    public var userPrompt: String
}

/// The core's `ai_cleanup_validate` reply.
public struct DictationCleanupValidation: Codable, Sendable, Equatable {
    public var accepted: Bool
    public var text: String
    public var style: String

    public var parsedStyle: DictationStyle { DictationStyle(rawValue: style) ?? .raw }
}

/// The core's `ai_cleanup_run` reply.
public struct DictationAICleanupResult: Codable, Sendable, Equatable {
    public var usedAi: Bool
    public var provider: String
    public var text: String
    public var style: String

    public var parsedStyle: DictationStyle { DictationStyle(rawValue: style) ?? .raw }
}

/// The core's `smart_status` reply.
public struct DictationSmartStatus: Codable, Sendable, Equatable {
    public var phoneticCorrection: Bool
    public var autoContext: Bool
    public var aiCleanup: String
    public var autoDownloadTurbo: Bool
    public var replacementCount: Int
    public var localAiAvailable: Bool
    public var flashAiAvailable: Bool
}

/// What the waveform pill shows.
public struct DictationPillState: Equatable, Sendable {
    public enum Phase: Equatable, Sendable {
        case listening, transcribing
    }

    public var phase: Phase
    public var level: Double
    public var partial: String
    public var style: DictationStyle
    public var languageBadge: String
    public var target: DictationTarget

    public init(
        phase: Phase = .listening, level: Double = 0, partial: String = "", style: DictationStyle = .raw,
        languageBadge: String = "EN", target: DictationTarget = .cursor(bundleID: nil)
    ) {
        self.phase = phase
        self.level = level
        self.partial = partial
        self.style = style
        self.languageBadge = languageBadge
        self.target = target
    }
}

/// Builds dictation command JSON for the core.
public enum DictationJSON {
    public static func formatText(
        _ text: String, appID: String, style: DictationStyle? = nil,
        language: String? = nil, contextTerms: [String] = [], alternatives: [[String]] = []
    ) -> String {
        var fields: [String: Any] = ["text": text, "app_id": appID]
        if let style { fields["style_override"] = style.rawValue }
        if let language, !language.isEmpty { fields["language"] = language }
        if !contextTerms.isEmpty { fields["context_terms"] = contextTerms }
        if !alternatives.isEmpty { fields["alternatives"] = alternatives }
        return FocusJSON.command("format_text", fields)
    }

    public static func resolveHints(appID: String, language: String, contextTerms: [String]) -> String {
        FocusJSON.command(
            "resolve_hints", ["app_id": appID, "language": language, "context_terms": contextTerms])
    }

    public static func aiCleanupPrompt(
        text: String, appID: String, language: String, style: DictationStyle? = nil, contextTerms: [String] = []
    ) -> String {
        var fields: [String: Any] = [
            "text": text, "app_id": appID, "language": language, "context_terms": contextTerms,
        ]
        if let style { fields["style"] = style.rawValue }
        return FocusJSON.command("ai_cleanup_prompt", fields)
    }

    public static func aiCleanupValidate(
        original: String, candidate: String, appID: String, language: String, contextTerms: [String] = []
    ) -> String {
        FocusJSON.command(
            "ai_cleanup_validate",
            [
                "original": original, "candidate": candidate, "app_id": appID,
                "language": language, "context_terms": contextTerms,
            ])
    }

    public static func aiCleanupRun(
        text: String, appID: String, language: String, style: DictationStyle? = nil,
        contextTerms: [String] = [], localOnly: Bool
    ) -> String {
        var fields: [String: Any] = [
            "text": text, "app_id": appID, "language": language,
            "context_terms": contextTerms, "local_only": localOnly,
        ]
        if let style { fields["style"] = style.rawValue }
        return FocusJSON.command("ai_cleanup_run", fields)
    }

    public static func smartStatus() -> String {
        FocusJSON.command("smart_status")
    }

    public static func historyAdd(text: String, appID: String, style: DictationStyle, durationMs: Int64) -> String {
        FocusJSON.command(
            "history_add", ["text": text, "app_id": appID, "style": style.rawValue, "duration_ms": durationMs])
    }
}

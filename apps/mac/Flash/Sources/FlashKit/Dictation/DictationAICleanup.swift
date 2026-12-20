import Foundation

#if canImport(FoundationModels)
    import FoundationModels
#endif

/// Readiness snapshot surfaced in Settings > Dictation for Tier 2 AI Cleanup.
public struct DictationCleanupAvailability: Equatable, Sendable {
    public let onDeviceFoundationReady: Bool
    public let onDeviceFoundationReason: String
    public let localAiAvailable: Bool
    public let flashAiAvailable: Bool

    public init(
        onDeviceFoundationReady: Bool, onDeviceFoundationReason: String,
        localAiAvailable: Bool, flashAiAvailable: Bool
    ) {
        self.onDeviceFoundationReady = onDeviceFoundationReady
        self.onDeviceFoundationReason = onDeviceFoundationReason
        self.localAiAvailable = localAiAvailable
        self.flashAiAvailable = flashAiAvailable
    }

    public func badgeText(for mode: DictationAICleanupMode) -> String {
        switch mode {
        case .off:
            return "Off"
        case .auto:
            if onDeviceFoundationReady { return "Apple AI Ready" }
            if localAiAvailable { return "Local AI Ready" }
            return "Fallback: Tier 1"
        case .onDevice:
            if onDeviceFoundationReady { return "Apple AI Ready" }
            if localAiAvailable { return "Local AI Ready" }
            return "Unavailable"
        case .flashAI:
            return flashAiAvailable ? "Flash AI Ready" : "No Provider"
        }
    }
}

/// Optional Tier 2 post-transcription cleanup seam (faked cleanly in unit tests).
@MainActor
public protocol DictationCleanupService: AnyObject {
    func cleanup(
        tier1: DictationFormatted,
        rawText: String,
        appID: String,
        language: String,
        contextTerms: [String],
        mode: DictationAICleanupMode
    ) async -> DictationFormatted

    func availability(core: CoreClient, language: String) -> DictationCleanupAvailability
}

/// Production Tier 2 cleanup service:
/// 1. Uses macOS 26 `FoundationModels` (`SystemLanguageModel.default`) completely on-device when
///    available for the active locale (zero download, zero config).
/// 2. Falls back to already-running local AI (Ollama/LM Studio/MLX) via Rust core when configured.
/// 3. Uses configured Flash AI quick provider only when the user picks `.flashAI`.
/// 4. Returns Tier 1 text untouched on timeout, unavailability, or rejected model output.
///
/// Spoken text, prompts, and model replies are never logged.
@MainActor
public final class SmartDictationCleanupService: DictationCleanupService {
    private static let foundationTimeout: Duration = .milliseconds(2_500)

    private let coreProvider: @MainActor () -> CoreClient?

    public init(coreProvider: @escaping @MainActor () -> CoreClient?) {
        self.coreProvider = coreProvider
    }

    public func availability(core: CoreClient, language: String) -> DictationCleanupAvailability {
        let status = decodeSmartStatus(core: core)
        let (fmReady, fmReason) = Self.probeFoundationModels(language: language)
        return DictationCleanupAvailability(
            onDeviceFoundationReady: fmReady,
            onDeviceFoundationReason: fmReason,
            localAiAvailable: status?.localAiAvailable ?? false,
            flashAiAvailable: status?.flashAiAvailable ?? false)
    }

    public func cleanup(
        tier1: DictationFormatted,
        rawText: String,
        appID: String,
        language: String,
        contextTerms: [String],
        mode: DictationAICleanupMode
    ) async -> DictationFormatted {
        guard mode != .off,
            !tier1.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
            let core = coreProvider()
        else {
            return tier1
        }
        _ = rawText

        if mode == .auto || mode == .onDevice {
            let (fmReady, _) = Self.probeFoundationModels(language: language)
            if fmReady,
                let promptJSON = try? core.dictationCommandJSON(
                    DictationJSON.aiCleanupPrompt(
                        text: tier1.text, appID: appID, language: language,
                        style: tier1.parsedStyle, contextTerms: contextTerms)),
                let prompts = FocusJSON.decode(DictationCleanupPrompts.self, promptJSON),
                let candidate = await Self.runFoundationCleanup(
                    systemPrompt: prompts.systemPrompt, userPrompt: prompts.userPrompt),
                let validatedJSON = try? core.dictationCommandJSON(
                    DictationJSON.aiCleanupValidate(
                        original: tier1.text, candidate: candidate, appID: appID,
                        language: language, contextTerms: contextTerms)),
                let validated = FocusJSON.decode(DictationCleanupValidation.self, validatedJSON),
                validated.accepted
            {
                return DictationFormatted(text: validated.text, style: validated.style)
            }
        }

        guard let status = decodeSmartStatus(core: core) else { return tier1 }
        let useLocalOnly = mode != .flashAI
        if useLocalOnly && !status.localAiAvailable { return tier1 }
        if !useLocalOnly && !status.flashAiAvailable { return tier1 }

        let command = DictationJSON.aiCleanupRun(
            text: tier1.text, appID: appID, language: language,
            style: tier1.parsedStyle, contextTerms: contextTerms, localOnly: useLocalOnly)
        let replyJSON = await Task.detached { [core] () -> String? in
            try? core.dictationCommandJSON(command)
        }.value
        guard let replyJSON,
            let result = FocusJSON.decode(DictationAICleanupResult.self, replyJSON),
            result.usedAi
        else {
            return tier1
        }
        return DictationFormatted(text: result.text, style: result.style)
    }

    private func decodeSmartStatus(core: CoreClient) -> DictationSmartStatus? {
        guard let json = try? core.dictationCommandJSON(DictationJSON.smartStatus()) else { return nil }
        return FocusJSON.decode(DictationSmartStatus.self, json)
    }

    public static func probeFoundationModels(language: String) -> (ready: Bool, reason: String) {
        #if canImport(FoundationModels)
            let model = SystemLanguageModel.default
            let locale = DictationLocaleCapabilities.resolvedLocale(for: language)
            guard model.supportsLocale(locale) else {
                return (false, "Locale not supported by Apple Intelligence")
            }
            switch model.availability {
            case .available:
                return (true, "Apple Intelligence ready on-device")
            case .unavailable(.deviceNotEligible):
                return (false, "Mac does not support Apple Intelligence")
            case .unavailable(.appleIntelligenceNotEnabled):
                return (false, "Apple Intelligence is turned off")
            case .unavailable(.modelNotReady):
                return (false, "Apple Intelligence model is still preparing")
            case .unavailable:
                return (false, "Apple Intelligence unavailable")
            }
        #else
            _ = language
            return (false, "FoundationModels not available")
        #endif
    }

    private nonisolated static func runFoundationCleanup(
        systemPrompt: String, userPrompt: String
    ) async -> String? {
        #if canImport(FoundationModels)
            let gate = OneShotCleanupGate()
            let worker = Task.detached {
                defer { gate.finish(with: nil) }
                do {
                    let session = LanguageModelSession(model: SystemLanguageModel.default, instructions: systemPrompt)
                    let response = try await session.respond(to: userPrompt)
                    let text = response.content
                    gate.finish(with: text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text)
                } catch {
                    gate.finish(with: nil)
                }
            }
            let timeoutTask = Task.detached {
                try? await Task.sleep(for: foundationTimeout)
                worker.cancel()
                gate.finish(with: nil)
            }
            let result = await withTaskCancellationHandler {
                await withCheckedContinuation { (cont: CheckedContinuation<String?, Never>) in
                    gate.attach(cont)
                }
            } onCancel: {
                worker.cancel()
                timeoutTask.cancel()
                gate.finish(with: nil)
            }
            timeoutTask.cancel()
            return result
        #else
            _ = systemPrompt
            _ = userPrompt
            return nil
        #endif
    }
}

private final class OneShotCleanupGate: @unchecked Sendable {
    private let lock = NSLock()
    private var resolved = false
    private var result: String?
    private var continuation: CheckedContinuation<String?, Never>?

    func attach(_ cont: CheckedContinuation<String?, Never>) {
        let ready: (Bool, String?) = lock.withLock {
            if resolved {
                return (true, result)
            }
            continuation = cont
            return (false, nil)
        }
        if ready.0 {
            cont.resume(returning: ready.1)
        }
    }

    func finish(with value: String?) {
        let cont: CheckedContinuation<String?, Never>? = lock.withLock {
            guard !resolved else { return nil }
            resolved = true
            result = value
            let pending = continuation
            continuation = nil
            return pending
        }
        cont?.resume(returning: value)
    }
}

/// Deterministic no-op cleanup service used in tests and `--system-runner record`.
@MainActor
public final class NoOpDictationCleanupService: DictationCleanupService {
    public init() {}

    public func cleanup(
        tier1: DictationFormatted, rawText: String, appID: String,
        language: String, contextTerms: [String], mode: DictationAICleanupMode
    ) async -> DictationFormatted {
        _ = (rawText, appID, language, contextTerms, mode)
        return tier1
    }

    public func availability(core: CoreClient, language: String) -> DictationCleanupAvailability {
        _ = (core, language)
        return DictationCleanupAvailability(
            onDeviceFoundationReady: false,
            onDeviceFoundationReason: "Disabled in recording mode",
            localAiAvailable: false,
            flashAiAvailable: false)
    }
}

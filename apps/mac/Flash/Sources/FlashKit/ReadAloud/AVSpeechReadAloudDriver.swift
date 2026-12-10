import AVFAudio
import Foundation

/// Live macOS offline speech driver backed by `AVSpeechSynthesizer` (`AVFAudio`).
///
/// The synthesizer is created lazily on the first `speak` call so `-delay_framework AVFAudio`
/// keeps `AVFAudio` unloaded at launch until Read Aloud is actually used.
@MainActor
public final class AVSpeechReadAloudDriver: ReadAloudDriver {
    private var synthesizer: AVSpeechSynthesizer?
    private var delegateProxy: SpeechDelegateProxy?
    private var activeUtteranceID: ObjectIdentifier?
    private var onCompleteHandler: (@MainActor () -> Void)?
    private let voiceLanguage: String?

    /// True only after the first `speak` call has lazily created `AVSpeechSynthesizer`.
    public var isSynthesizerLoaded: Bool {
        synthesizer != nil
    }

    public init(voiceLanguage: String? = nil) {
        self.voiceLanguage = voiceLanguage
    }

    /// Maps a user-facing speed multiplier (`ReadAloudMetrics.minRate ... ReadAloudMetrics.maxRate`)
    /// onto Apple's `AVSpeechUtterance` rate scale centered on `defaultRate`.
    public static func mapSpeechRate(
        multiplier: Double,
        minRate: Float,
        defaultRate: Float,
        maxRate: Float
    ) -> Float {
        let clamped = ReadAloudModel.clampRate(multiplier)
        let baseline = ReadAloudMetrics.defaultRate
        let mapped: Float
        if clamped < baseline {
            mapped = defaultRate * Float(clamped)
        } else if clamped > baseline {
            let span = ReadAloudMetrics.maxRate - baseline
            let progress = Float((clamped - baseline) / span)
            mapped = defaultRate + progress * (maxRate - defaultRate) * ReadAloudMetrics.avUpperSpanFraction
        } else {
            mapped = defaultRate
        }
        return min(max(mapped, minRate), maxRate)
    }

    @discardableResult
    public func speak(
        text: String,
        rate: Double,
        onComplete: @escaping @MainActor () -> Void
    ) -> Bool {
        guard !text.isEmpty else { return false }
        let synth = ensureSynthesizer()
        if synth.isSpeaking || synth.isPaused {
            activeUtteranceID = nil
            onCompleteHandler = nil
            _ = synth.stopSpeaking(at: .immediate)
        }

        let utterance = AVSpeechUtterance(string: text)
        utterance.rate = Self.mapSpeechRate(
            multiplier: rate,
            minRate: AVSpeechUtteranceMinimumSpeechRate,
            defaultRate: AVSpeechUtteranceDefaultSpeechRate,
            maxRate: AVSpeechUtteranceMaximumSpeechRate
        )
        if let voiceLanguage, !voiceLanguage.isEmpty {
            utterance.voice = AVSpeechSynthesisVoice(language: voiceLanguage)
        }

        activeUtteranceID = ObjectIdentifier(utterance)
        onCompleteHandler = onComplete
        synth.speak(utterance)
        return true
    }

    @discardableResult
    public func pause() -> Bool {
        guard let synthesizer, synthesizer.isSpeaking else { return false }
        return synthesizer.pauseSpeaking(at: .immediate)
    }

    @discardableResult
    public func resume() -> Bool {
        guard let synthesizer, synthesizer.isPaused else { return false }
        return synthesizer.continueSpeaking()
    }

    public func stop() {
        activeUtteranceID = nil
        onCompleteHandler = nil
        guard let synthesizer else { return }
        _ = synthesizer.stopSpeaking(at: .immediate)
    }

    private func ensureSynthesizer() -> AVSpeechSynthesizer {
        if let synthesizer {
            return synthesizer
        }
        let created = AVSpeechSynthesizer()
        let proxy = SpeechDelegateProxy { [weak self] finishedID in
            Task { @MainActor [weak self] in
                self?.handleUtteranceEnded(utteranceID: finishedID)
            }
        }
        created.delegate = proxy
        delegateProxy = proxy
        synthesizer = created
        return created
    }

    private func handleUtteranceEnded(utteranceID: ObjectIdentifier) {
        guard activeUtteranceID == utteranceID else { return }
        activeUtteranceID = nil
        let done = onCompleteHandler
        onCompleteHandler = nil
        done?()
    }
}

/// Bridges `nonisolated` `AVSpeechSynthesizerDelegate` callbacks using only `Sendable` `ObjectIdentifier`.
private final class SpeechDelegateProxy: NSObject, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    private let onEnded: @Sendable (ObjectIdentifier) -> Void

    init(onEnded: @escaping @Sendable (ObjectIdentifier) -> Void) {
        self.onEnded = onEnded
        super.init()
    }

    nonisolated func speechSynthesizer(
        _ synthesizer: AVSpeechSynthesizer,
        didFinish utterance: AVSpeechUtterance
    ) {
        onEnded(ObjectIdentifier(utterance))
    }

    nonisolated func speechSynthesizer(
        _ synthesizer: AVSpeechSynthesizer,
        didCancel utterance: AVSpeechUtterance
    ) {
        onEnded(ObjectIdentifier(utterance))
    }
}

/// Headless recording speech driver used in logic tests and `--system-runner record`.
@MainActor
public final class RecordingReadAloudDriver: ReadAloudDriver {
    public struct SpeakCall: Equatable, Sendable {
        public let characterCount: Int
        public let rate: Double
    }

    public var shouldFailSpeak = false
    public private(set) var speakCalls: [SpeakCall] = []
    public private(set) var lastSpokenText: String?
    public private(set) var pauseCount = 0
    public private(set) var resumeCount = 0
    public private(set) var stopCount = 0
    public private(set) var isSpeaking = false
    public private(set) var isPaused = false
    private var completion: (@MainActor () -> Void)?

    public init() {}

    @discardableResult
    public func speak(
        text: String,
        rate: Double,
        onComplete: @escaping @MainActor () -> Void
    ) -> Bool {
        speakCalls.append(SpeakCall(characterCount: text.count, rate: rate))
        if shouldFailSpeak {
            isSpeaking = false
            isPaused = false
            completion = nil
            return false
        }
        lastSpokenText = text
        isSpeaking = true
        isPaused = false
        completion = onComplete
        return true
    }

    @discardableResult
    public func pause() -> Bool {
        guard isSpeaking else { return false }
        isSpeaking = false
        isPaused = true
        pauseCount += 1
        return true
    }

    @discardableResult
    public func resume() -> Bool {
        guard isPaused else { return false }
        isPaused = false
        isSpeaking = true
        resumeCount += 1
        return true
    }

    public func stop() {
        stopCount += 1
        isSpeaking = false
        isPaused = false
        completion = nil
    }

    /// Simulates `AVSpeechSynthesizerDelegate.speechSynthesizer(_:didFinish:)` in headless tests.
    public func simulateFinish() {
        isSpeaking = false
        isPaused = false
        let done = completion
        completion = nil
        done?()
    }

    /// Simulates `AVSpeechSynthesizerDelegate.speechSynthesizer(_:didCancel:)` in headless tests.
    public func simulateCancel() {
        isSpeaking = false
        isPaused = false
        let done = completion
        completion = nil
        done?()
    }
}

import AVFAudio
import AVFoundation
import Foundation
import Speech

/// Why a dictation could not start or finish; `message` is what the pill or launcher shows.
public struct DictationEngineError: Error, Equatable, Sendable {
    public var message: String

    public init(_ message: String) {
        self.message = message
    }

    public static let microphoneDenied = DictationEngineError(
        "Flash needs microphone access: System Settings > Privacy & Security > Microphone")
    public static let speechDenied = DictationEngineError(
        "Flash needs speech recognition access: System Settings > Privacy & Security > Speech Recognition")
    public static let onDeviceUnavailable = DictationEngineError(
        "On-device speech pack is not installed for this language; switch to Apple Speech (auto fallback), Local whisper.cpp, or download it in System Settings > Keyboard > Dictation"
    )
    public static let speechUnavailable = DictationEngineError(
        "Apple Speech recognition is currently unavailable for this language; choose another language or Local whisper.cpp in Settings > Dictation"
    )
    public static let noInput = DictationEngineError("No microphone input is available")
    public static let routeChanged = DictationEngineError("The audio device changed; dictation stopped")
}

/// Probes macOS Speech locale support and maps `[dictation_locale] language` settings cleanly.
public enum DictationLocaleCapabilities {
    /// Curated BCP-47 tags always surfaced in the language picker (filtered/probed live).
    public static let curatedTags: [(tag: String, name: String)] = [
        ("en-US", "English (US)"),
        ("en-GB", "English (UK)"),
        ("tr-TR", "Turkish (T\u{00FC}rk\u{00E7}e)"),
        ("de-DE", "German (Deutsch)"),
        ("fr-FR", "French (Fran\u{00E7}ais)"),
        ("es-ES", "Spanish (Espa\u{00F1}ol)"),
        ("it-IT", "Italian (Italiano)"),
        ("pt-BR", "Portuguese (Brasil)"),
        ("nl-NL", "Dutch (Nederlands)"),
        ("pl-PL", "Polish (Polski)"),
        ("ja-JP", "Japanese (\u{65E5}\u{672C}\u{8A9E})"),
        ("ko-KR", "Korean (\u{D55C}\u{AD6D}\u{C5B4})"),
        ("zh-CN", "Chinese (Simplified)"),
        ("ar-SA", "Arabic (\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629})"),
    ]

    /// Resolves `"auto"` or a BCP-47 tag into a concrete `Locale`.
    public static func resolvedLocale(for setting: String) -> Locale {
        let trimmed = setting.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed.caseInsensitiveCompare("auto") == .orderedSame {
            return Locale.autoupdatingCurrent
        }
        return Locale(identifier: trimmed)
    }

    /// Short uppercase language code shown on the floating dictation pill (`EN`, `TR`, `DE`, ...).
    public static func shortLanguageBadge(for setting: String) -> String {
        let locale = resolvedLocale(for: setting)
        if let code = locale.language.languageCode?.identifier, !code.isEmpty {
            return code.uppercased()
        }
        let prefix = locale.identifier.split(whereSeparator: { $0 == "-" || $0 == "_" }).first
        return prefix.map { String($0).uppercased() } ?? "EN"
    }

    /// Maps `[dictation_locale] language` to whisper.cpp `-l` ISO-639-1 code (`"auto"`, `"tr"`, `"en"`).
    public static func whisperLanguageCode(for setting: String) -> String {
        let trimmed = setting.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed.caseInsensitiveCompare("auto") == .orderedSame {
            return "auto"
        }
        let parts = trimmed.split(whereSeparator: { $0 == "-" || $0 == "_" })
        return parts.first.map { String($0).lowercased() } ?? "auto"
    }

    /// Probes whether Apple Speech supports `setting` on-device, online-only, or not at all.
    public static func probe(setting: String) -> DictationLocaleStatus {
        let locale = resolvedLocale(for: setting)
        guard let recognizer = SFSpeechRecognizer(locale: locale) else {
            return .unsupported
        }
        if recognizer.supportsOnDeviceRecognition {
            return .installedOnDevice
        }
        return .onlineOnly
    }

    /// Human-readable display label for a language setting.
    public static func displayLabel(for setting: String) -> String {
        let trimmed = setting.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed.caseInsensitiveCompare("auto") == .orderedSame {
            let sysCode = shortLanguageBadge(for: "auto")
            return "Auto (System \u{00B7} \(sysCode))"
        }
        if let curated = curatedTags.first(where: { $0.tag.caseInsensitiveCompare(trimmed) == .orderedSame }) {
            return curated.name
        }
        return Locale.current.localizedString(forIdentifier: trimmed) ?? trimmed
    }

    /// Fast zero-IPC options list (safe during Settings init & tests without probing Speech XPC).
    public static func staticOptions() -> [DictationLocaleOption] {
        var result: [DictationLocaleOption] = [
            DictationLocaleOption(id: "auto", label: displayLabel(for: "auto"), status: .onlineOnly)
        ]
        for entry in curatedTags {
            result.append(DictationLocaleOption(id: entry.tag, label: entry.name, status: .onlineOnly))
        }
        return result
    }

    /// Returns the picker options with live on-device/online availability probed from Apple Speech.
    public static func options() -> [DictationLocaleOption] {
        var result: [DictationLocaleOption] = [
            DictationLocaleOption(
                id: "auto",
                label: displayLabel(for: "auto"),
                status: probe(setting: "auto"))
        ]
        for entry in curatedTags {
            result.append(
                DictationLocaleOption(
                    id: entry.tag,
                    label: entry.name,
                    status: probe(setting: entry.tag)))
        }
        return result
    }
}

/// One speech-to-text engine. It holds no microphone, tap or task between dictations.
@MainActor
public protocol DictationEngine: AnyObject {
    /// The input level, `0...1`, about every tap buffer.
    var onLevel: (@MainActor (Double) -> Void)? { get set }
    /// Words heard so far, for the pill's live preview (engines that cannot stream never call it).
    var onPartial: (@MainActor (String) -> Void)? { get set }
    /// Clean refined cumulative transcript for live typing (Smart Hybrid pause segments).
    var onRefinedPartial: (@MainActor (String) -> Void)? { get set }
    /// The engine stopped by itself (route change, recognizer failure).
    var onFailure: (@MainActor (DictationEngineError) -> Void)? { get set }
    /// Asks for permissions where needed, then starts listening.
    func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void)
    /// Optional N-best segment alternatives from the last recognition result (never logged).
    var latestSegmentAlternatives: [[String]] { get }
    /// Starts listening with optional Whisper prompt string for bilingual biasing.
    func start(
        vocabulary: [String], whisperPrompt: String?,
        completion: @escaping @MainActor (DictationEngineError?) -> Void)
    /// Stops listening and hands over the final transcript.
    func finish(completion: @escaping @MainActor (Result<String, DictationEngineError>) -> Void)
    /// Stops listening and drops what was heard.
    func cancel()
    /// Starts a fresh utterance after Return/Enter sends the current message mid-dictation.
    func resetUtterance()
}

extension DictationEngine {
    public var latestSegmentAlternatives: [[String]] { [] }

    public func start(
        vocabulary: [String], whisperPrompt: String?,
        completion: @escaping @MainActor (DictationEngineError?) -> Void
    ) {
        _ = whisperPrompt
        start(vocabulary: vocabulary, completion: completion)
    }

    public func resetUtterance() {}
}

/// Strips text already sent by a mid-session Return so Apple Speech's cumulative partials start
/// fresh for the next utterance.
enum DictationUtteranceText {
    static func visible(_ raw: String, baseline: String) -> String {
        guard !baseline.isEmpty else { return raw }
        if raw.hasPrefix(baseline) {
            return String(raw.dropFirst(baseline.count))
                .trimmingCharacters(in: .whitespacesAndNewlines)
        }
        if let range = raw.range(of: baseline) {
            return String(raw[range.upperBound...])
                .trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return raw
    }
}

/// Maps a tap buffer's RMS to the pill's `0...1` level.
public enum DictationLevel {
    public nonisolated static func rms(_ buffer: AVAudioPCMBuffer) -> Float {
        guard let channels = buffer.floatChannelData, buffer.frameLength > 0 else { return 0 }
        let count = Int(buffer.frameLength)
        let samples = channels[0]
        var sum: Float = 0
        for index in 0..<count {
            sum += samples[index] * samples[index]
        }
        return (sum / Float(count)).squareRoot()
    }

    public nonisolated static func normalized(rms: Float) -> Double {
        let share = max(0, rms) / DictationMetrics.rmsFullScale
        return min(1, Double(share.squareRoot()))
    }
}

/// The microphone and speech permission checks shared by both engines, outside the main actor so the
/// framework's callbacks on other queues never trip Swift 6's isolation checks.
enum DictationPermissions {
    nonisolated static var isMicrophoneAuthorized: Bool {
        AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
    }

    nonisolated static var isSpeechAuthorized: Bool {
        SFSpeechRecognizer.authorizationStatus() == .authorized
    }

    nonisolated static func microphone(_ done: @escaping @Sendable (Bool) -> Void) {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: done(true)
        case .notDetermined: AVCaptureDevice.requestAccess(for: .audio, completionHandler: done)
        default: done(false)
        }
    }

    nonisolated static func speech(_ done: @escaping @Sendable (Bool) -> Void) {
        switch SFSpeechRecognizer.authorizationStatus() {
        case .authorized: done(true)
        case .notDetermined: SFSpeechRecognizer.requestAuthorization { done($0 == .authorized) }
        default: done(false)
        }
    }

    /// Installs the input tap; `sink` and `level` run on the audio thread.
    nonisolated static func installTap(
        on node: AVAudioInputNode, format: AVAudioFormat, sink: @escaping @Sendable (AVAudioPCMBuffer) -> Void,
        level: @escaping @Sendable (Double) -> Void
    ) {
        node.installTap(onBus: DictationMetrics.inputBus, bufferSize: DictationMetrics.tapBufferFrames, format: format)
        { buffer, _ in
            sink(buffer)
            level(DictationLevel.normalized(rms: DictationLevel.rms(buffer)))
        }
    }

    nonisolated static func observeRouteChange(
        engine: AVAudioEngine, onChange: @escaping @Sendable () -> Void
    ) -> any NSObjectProtocol {
        NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil
        ) { _ in onChange() }
    }
}

/// `AVAudioEngine` + `SFSpeechRecognizer`.
///
/// - When `strictlyOnDevice == false` (`apple_speech`): uses on-device recognition whenever the
///   selected locale has a downloaded pack, and seamlessly falls back to Apple Speech online when
///   the on-device pack is missing (preventing `"bu dil yüklü değil"` dead-ends).
/// - When `strictlyOnDevice == true` (`apple_on_device`): strictly enforces on-device recognition.
@MainActor
public final class AppleSpeechDictationEngine: DictationEngine {
    public var onLevel: (@MainActor (Double) -> Void)?
    public var onPartial: (@MainActor (String) -> Void)?
    public var onRefinedPartial: (@MainActor (String) -> Void)?
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?

    private var audioEngine: AVAudioEngine?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var routeObserver: (any NSObjectProtocol)?
    private var latest = ""
    private var rawLatest = ""
    private var utteranceBaseline = ""
    public private(set) var latestSegmentAlternatives: [[String]] = []
    private var lastVocabulary: [String] = []
    private var didRetryOnlineFallback = false
    private var finishing: (@MainActor (Result<String, DictationEngineError>) -> Void)?
    private var finalWait: (any ScheduledWork)?
    private var token: UInt64 = 0
    private let scheduler: Scheduler
    private let strictlyOnDevice: Bool
    private let languageProvider: @MainActor () -> String

    public init(
        scheduler: Scheduler,
        strictlyOnDevice: Bool = false,
        languageProvider: @escaping @MainActor () -> String = { "auto" }
    ) {
        self.scheduler = scheduler
        self.strictlyOnDevice = strictlyOnDevice
        self.languageProvider = languageProvider
    }

    public func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void) {
        // A cancel while the permission prompt is up moves the token on, so the late answer
        // never opens the microphone.
        token &+= 1
        let requested = token
        lastVocabulary = vocabulary
        didRetryOnlineFallback = false
        DictationPermissions.microphone { [weak self] micOK in
            DictationPermissions.speech { [weak self] speechOK in
                Task { @MainActor [weak self] in
                    guard let self, self.token == requested else { return }
                    guard micOK else { return completion(.microphoneDenied) }
                    guard speechOK else { return completion(.speechDenied) }
                    completion(self.begin(vocabulary: vocabulary, forceOnline: false))
                }
            }
        }
    }

    private func begin(vocabulary: [String], forceOnline: Bool) -> DictationEngineError? {
        tearDown()
        let setting = languageProvider()
        let locale = DictationLocaleCapabilities.resolvedLocale(for: setting)
        guard let recognizer = SFSpeechRecognizer(locale: locale) ?? SFSpeechRecognizer(),
            recognizer.isAvailable
        else {
            return .speechUnavailable
        }

        let useOnDevice: Bool
        if forceOnline {
            useOnDevice = false
        } else if recognizer.supportsOnDeviceRecognition {
            useOnDevice = true
        } else if !strictlyOnDevice {
            useOnDevice = false
        } else {
            let label = DictationLocaleCapabilities.displayLabel(for: setting)
            return DictationEngineError(
                "On-device speech pack is not installed for \(label); switch to Apple Speech (auto fallback), Local whisper.cpp, or install it in System Settings > Keyboard > Dictation"
            )
        }

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = useOnDevice
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        // Apple asks for no more than 100 phrases; custom terms come first, so those are kept.
        request.contextualStrings = Array(vocabulary.prefix(DictationMetrics.contextualStringLimit))
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: DictationMetrics.inputBus)
        guard format.channelCount > 0, format.sampleRate > 0 else { return .noInput }
        token &+= 1
        let current = token
        Self.installSpeechTap(
            on: input, format: format, request: request,
            level: { [weak self] value in Task { @MainActor [weak self] in self?.level(value, token: current) } })
        engine.prepare()
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: DictationMetrics.inputBus)
            return .noInput
        }
        routeObserver = DictationPermissions.observeRouteChange(engine: engine) { [weak self] in
            Task { @MainActor [weak self] in self?.fail(.routeChanged, token: current) }
        }
        task = Self.recognize(
            recognizer: recognizer, request: request,
            onText: { [weak self] text, alternatives, isFinal in
                Task { @MainActor [weak self] in
                    self?.heard(text, alternatives: alternatives, isFinal: isFinal, token: current)
                }
            },
            onError: { [weak self] message in
                Task { @MainActor [weak self] in self?.recognizerEnded(errorMessage: message, token: current) }
            })
        self.request = request
        audioEngine = engine
        latest = ""
        rawLatest = ""
        utteranceBaseline = ""
        latestSegmentAlternatives = []
        return nil
    }

    /// The tap feeds the request directly; built here, outside the main actor, so the audio thread
    /// never runs main-actor code.
    private nonisolated static func installSpeechTap(
        on node: AVAudioInputNode, format: AVAudioFormat, request: SFSpeechAudioBufferRecognitionRequest,
        level: @escaping @Sendable (Double) -> Void
    ) {
        node.installTap(onBus: DictationMetrics.inputBus, bufferSize: DictationMetrics.tapBufferFrames, format: format)
        { buffer, _ in
            request.append(buffer)
            level(DictationLevel.normalized(rms: DictationLevel.rms(buffer)))
        }
    }

    private nonisolated static func recognize(
        recognizer: SFSpeechRecognizer, request: SFSpeechAudioBufferRecognitionRequest,
        onText: @escaping @Sendable (String, [[String]], Bool) -> Void,
        onError: @escaping @Sendable (String?) -> Void
    ) -> SFSpeechRecognitionTask {
        recognizer.recognitionTask(with: request) { result, error in
            if let result {
                let alts = result.bestTranscription.segments.map { segment in
                    [segment.substring] + Array(segment.alternativeSubstrings.prefix(4))
                }
                onText(result.bestTranscription.formattedString, alts, result.isFinal)
            } else if let error {
                onError(error.localizedDescription)
            }
        }
    }

    private func level(_ value: Double, token: UInt64) {
        guard token == self.token, audioEngine != nil else { return }
        onLevel?(value)
    }

    private func heard(_ text: String, alternatives: [[String]], isFinal: Bool, token: UInt64) {
        guard token == self.token else { return }
        rawLatest = text
        let visible = DictationUtteranceText.visible(text, baseline: utteranceBaseline)
        latest = visible
        latestSegmentAlternatives = alternatives
        if isFinal {
            deliverFinal()
        } else {
            onPartial?(visible)
        }
    }

    /// Starts typing a fresh utterance after Return/Enter (Apple's partials are cumulative).
    public func resetUtterance() {
        utteranceBaseline = rawLatest
        latest = ""
        latestSegmentAlternatives = []
    }

    private func recognizerEnded(errorMessage: String?, token: UInt64) {
        guard token == self.token else { return }
        if finishing != nil {
            deliverFinal()
            return
        }
        // If macOS reported `supportsOnDeviceRecognition == true` even though the local language
        // pack isn't installed and failed before hearing any speech, seamlessly retry using Apple
        // Speech online when `apple_speech` (non-strict) is selected.
        if !strictlyOnDevice, !didRetryOnlineFallback, request?.requiresOnDeviceRecognition == true, latest.isEmpty {
            didRetryOnlineFallback = true
            if let retryError = begin(vocabulary: lastVocabulary, forceOnline: true) {
                fail(retryError, token: self.token)
            }
            return
        }
        if strictlyOnDevice {
            fail(.onDeviceUnavailable, token: token)
        } else if let errorMessage, !errorMessage.isEmpty {
            fail(DictationEngineError(errorMessage), token: token)
        } else {
            fail(.speechUnavailable, token: token)
        }
    }

    private func fail(_ error: DictationEngineError, token: UInt64) {
        guard token == self.token, audioEngine != nil || finishing != nil else { return }
        let pending = finishing
        tearDown()
        if let pending {
            pending(.failure(error))
        } else {
            onFailure?(error)
        }
    }

    public func finish(completion: @escaping @MainActor (Result<String, DictationEngineError>) -> Void) {
        guard audioEngine != nil else { return completion(.success(latest)) }
        finishing = completion
        stopAudio()
        request?.endAudio()
        // The recognizer normally answers with a final result at once; if it does not, what was
        // heard so far is the transcript.
        finalWait = scheduler.schedule(after: DictationMetrics.finalResultTimeout) { [weak self] in
            self?.deliverFinal()
        }
    }

    private func deliverFinal() {
        guard let done = finishing else { return }
        let text = latest
        tearDown()
        done(.success(text))
    }

    public func cancel() {
        tearDown()
    }

    private func stopAudio() {
        if let routeObserver {
            NotificationCenter.default.removeObserver(routeObserver)
            self.routeObserver = nil
        }
        if let audioEngine {
            audioEngine.inputNode.removeTap(onBus: DictationMetrics.inputBus)
            audioEngine.stop()
        }
        audioEngine = nil
    }

    private func tearDown() {
        token &+= 1
        stopAudio()
        finalWait?.cancel()
        finalWait = nil
        task?.cancel()
        task = nil
        request = nil
        finishing = nil
    }
}

/// A scripted engine for tests and `--system-runner record` launches: no microphone, no speech.
@MainActor
public final class RecordingDictationEngine: DictationEngine {
    public var onLevel: (@MainActor (Double) -> Void)?
    public var onPartial: (@MainActor (String) -> Void)?
    public var onRefinedPartial: (@MainActor (String) -> Void)?
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?
    public var startError: DictationEngineError?
    public var transcript: Result<String, DictationEngineError> = .success("")
    public private(set) var starts = 0
    public private(set) var finishes = 0
    public private(set) var cancels = 0
    public private(set) var utteranceResets = 0
    public private(set) var lastVocabulary: [String] = []
    public private(set) var isListening = false
    /// Holds the start answer back, as a permission prompt would, until `completePendingStart()`.
    public var defersStart = false
    private var pendingStart: (@MainActor (DictationEngineError?) -> Void)?

    public func completePendingStart() {
        let done = pendingStart
        pendingStart = nil
        isListening = startError == nil
        done?(startError)
    }

    public init() {}

    public func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void) {
        starts += 1
        lastVocabulary = vocabulary
        if defersStart {
            pendingStart = completion
            return
        }
        isListening = startError == nil
        completion(startError)
    }

    public func finish(completion: @escaping @MainActor (Result<String, DictationEngineError>) -> Void) {
        finishes += 1
        isListening = false
        completion(transcript)
    }

    public func cancel() {
        cancels += 1
        isListening = false
    }

    public func resetUtterance() {
        utteranceResets += 1
    }

    /// Plays a level and a partial as the live engine would.
    public func emit(level: Double, partial: String? = nil) {
        onLevel?(level)
        if let partial { onPartial?(partial) }
    }

    /// Plays a clean pause-refined partial as Smart Hybrid would.
    public func emitRefined(_ text: String) {
        onRefinedPartial?(text)
    }
}

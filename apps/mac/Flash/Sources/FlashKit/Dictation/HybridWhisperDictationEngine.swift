import AVFAudio
import AVFoundation
import Foundation
import Speech

/// Captures 16 kHz mono 16-bit PCM up to a bounded byte cap (`5 min` = `9.6 MB`) so long hybrid
/// sessions never grow unbounded memory.
final class BoundedWhisperPCMAccumulator: @unchecked Sendable {
    static let maxPCMBytes = DictationMetrics.hybridMaxPCMBytes

    private let lock = NSLock()
    private var pcm = Data()
    private let converter: AVAudioConverter
    private let output: AVAudioFormat
    private var overflowed = false

    init?(input: AVAudioFormat) {
        guard
            let output = AVAudioFormat(
                commonFormat: .pcmFormatInt16, sampleRate: DictationMetrics.whisperSampleRate, channels: 1,
                interleaved: true),
            let converter = AVAudioConverter(from: input, to: output)
        else { return nil }
        self.output = output
        self.converter = converter
    }

    func append(_ buffer: AVAudioPCMBuffer) {
        let alreadyFull = lock.withLock { overflowed }
        if alreadyFull { return }
        let ratio = output.sampleRate / buffer.format.sampleRate
        let capacity = AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 1
        guard let converted = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: capacity) else { return }
        let source = HybridOneShotSource(buffer)
        var error: NSError?
        converter.convert(to: converted, error: &error) { _, status in
            source.next(status)
        }
        guard error == nil, let channels = converted.int16ChannelData else { return }
        let byteCount = Int(converted.frameLength) * MemoryLayout<Int16>.size
        guard byteCount > 0 else { return }
        let bytes = Data(bytes: channels[0], count: byteCount)
        lock.withLock {
            if pcm.count + bytes.count > Self.maxPCMBytes {
                overflowed = true
            } else {
                pcm.append(bytes)
            }
        }
    }

    func take() -> Data? {
        lock.withLock {
            let out = overflowed || pcm.isEmpty ? nil : pcm
            pcm = Data()
            overflowed = false
            return out
        }
    }
}

private final class HybridOneShotSource: @unchecked Sendable {
    private var buffer: AVAudioPCMBuffer?

    init(_ buffer: AVAudioPCMBuffer) {
        self.buffer = buffer
    }

    func next(_ status: UnsafeMutablePointer<AVAudioConverterInputStatus>) -> AVAudioBuffer? {
        guard let buffer else {
            status.pointee = .noDataNow
            return nil
        }
        self.buffer = nil
        status.pointee = .haveData
        return buffer
    }
}

/// Zero-touch hybrid engine: streams live partials and N-best alternatives via Apple Speech on a
/// single `AVAudioEngine` tap while simultaneously buffering 16 kHz PCM for local `whisper.cpp`
/// (`Large v3 Turbo` by default when ready) to refine the final transcript on stop.
///
/// If the Whisper model is not downloaded yet (and `autoDownloadTurbo` is on), it kicks off a
/// quiet single-flight background download while immediately answering with Apple Speech so
/// dictation never blocks or fails.
@MainActor
public final class HybridWhisperDictationEngine: DictationEngine {
    public var onLevel: (@MainActor (Double) -> Void)?
    public var onPartial: (@MainActor (String) -> Void)?
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?
    public private(set) var latestSegmentAlternatives: [[String]] = []

    private let models: WhisperModelManager
    private let modelSize: @MainActor () -> WhisperModelSize
    private let languageProvider: @MainActor () -> String
    private let autoDownloadTurbo: @MainActor () -> Bool
    private let scheduler: Scheduler
    private let scratch: URL

    private var audioEngine: AVAudioEngine?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var accumulator: BoundedWhisperPCMAccumulator?
    private var routeObserver: (any NSObjectProtocol)?
    private var latestAppleText = ""
    private var lastVocabulary: [String] = []
    private var lastWhisperPrompt: String?
    private var didRetryOnlineFallback = false
    private var finishing: (@MainActor (Result<String, DictationEngineError>) -> Void)?
    private var finalWait: (any ScheduledWork)?
    private var appleDone = false
    private var whisperStarted = false
    private var currentRun: WhisperRun?
    private var token: UInt64 = 0

    public init(
        models: WhisperModelManager,
        modelSize: @escaping @MainActor () -> WhisperModelSize,
        scheduler: Scheduler,
        languageProvider: @escaping @MainActor () -> String = { "auto" },
        autoDownloadTurbo: @escaping @MainActor () -> Bool = { true },
        scratch: URL = FileManager.default.temporaryDirectory
    ) {
        self.models = models
        self.modelSize = modelSize
        self.scheduler = scheduler
        self.languageProvider = languageProvider
        self.autoDownloadTurbo = autoDownloadTurbo
        self.scratch = scratch
    }

    /// Resolves the best ready multilingual model (`turbo` preferred in Hybrid mode when installed).
    public func resolvedReadyModel() -> WhisperModelSize? {
        let configured = modelSize()
        if configured == .turbo, models.isInstalled(.turbo) { return .turbo }
        if models.isInstalled(.turbo) { return .turbo }
        if models.isInstalled(configured) { return configured }
        if models.isInstalled(.small) { return .small }
        if models.isInstalled(.base) { return .base }
        return nil
    }

    public func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void) {
        start(vocabulary: vocabulary, whisperPrompt: nil, completion: completion)
    }

    public func start(
        vocabulary: [String], whisperPrompt: String?,
        completion: @escaping @MainActor (DictationEngineError?) -> Void
    ) {
        token &+= 1
        let requested = token
        lastVocabulary = vocabulary
        lastWhisperPrompt = whisperPrompt
        didRetryOnlineFallback = false

        // Trigger zero-touch Turbo download silently only when helper binary exists and model is missing.
        if models.binaryURL() != nil, !models.isInstalled(.turbo), autoDownloadTurbo() {
            models.ensureAutoDownload(.turbo)
        }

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

        let useOnDevice = !forceOnline && recognizer.supportsOnDeviceRecognition
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = useOnDevice
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        request.contextualStrings = Array(vocabulary.prefix(DictationMetrics.contextualStringLimit))

        let engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: DictationMetrics.inputBus)
        guard format.channelCount > 0, format.sampleRate > 0 else { return .noInput }
        let acc = BoundedWhisperPCMAccumulator(input: format)
        token &+= 1
        let current = token
        Self.installDualTap(
            on: input, format: format, request: request, accumulator: acc,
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
            onText: { [weak self] text, alts, isFinal in
                Task { @MainActor [weak self] in
                    self?.heard(text, alternatives: alts, isFinal: isFinal, token: current)
                }
            },
            onError: { [weak self] message in
                Task { @MainActor [weak self] in self?.recognizerEnded(errorMessage: message, token: current) }
            })
        self.request = request
        self.audioEngine = engine
        self.accumulator = acc
        latestAppleText = ""
        latestSegmentAlternatives = []
        appleDone = false
        whisperStarted = false
        return nil
    }

    private nonisolated static func installDualTap(
        on node: AVAudioInputNode, format: AVAudioFormat,
        request: SFSpeechAudioBufferRecognitionRequest,
        accumulator: BoundedWhisperPCMAccumulator?,
        level: @escaping @Sendable (Double) -> Void
    ) {
        node.installTap(onBus: DictationMetrics.inputBus, bufferSize: DictationMetrics.tapBufferFrames, format: format)
        { buffer, _ in
            request.append(buffer)
            accumulator?.append(buffer)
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
        latestAppleText = text
        latestSegmentAlternatives = alternatives
        if isFinal {
            appleDone = true
            if finishing != nil {
                completeWithWhisperOrApple()
            }
        } else {
            onPartial?(text)
        }
    }

    private func recognizerEnded(errorMessage: String?, token: UInt64) {
        guard token == self.token else { return }
        if finishing != nil {
            appleDone = true
            completeWithWhisperOrApple()
            return
        }
        if !didRetryOnlineFallback, request?.requiresOnDeviceRecognition == true, latestAppleText.isEmpty {
            didRetryOnlineFallback = true
            if let retryError = begin(vocabulary: lastVocabulary, forceOnline: true) {
                fail(retryError, token: self.token)
            }
            return
        }
        if let errorMessage, !errorMessage.isEmpty {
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
        guard audioEngine != nil else { return completion(.success(latestAppleText)) }
        finishing = completion
        stopAudio()
        request?.endAudio()
        finalWait = scheduler.schedule(after: DictationMetrics.finalResultTimeout) { [weak self] in
            self?.completeWithWhisperOrApple()
        }
        // Wait briefly for Apple's final segment only when Whisper isn't ready; when Apple is
        // already final or Whisper IS ready, proceed right away instead of waiting for timeout.
        if appleDone || (models.binaryURL() != nil && resolvedReadyModel() != nil) {
            completeWithWhisperOrApple()
        }
    }

    private func completeWithWhisperOrApple() {
        guard !whisperStarted, let done = finishing else { return }
        whisperStarted = true
        finalWait?.cancel()
        finalWait = nil
        let appleFallback = latestAppleText
        let pcmData = accumulator?.take()
        accumulator = nil
        task?.cancel()
        task = nil
        request = nil

        guard let binary = models.binaryURL(),
            let readyModel = resolvedReadyModel(),
            let pcmData, !pcmData.isEmpty
        else {
            tearDown()
            done(.success(appleFallback))
            return
        }

        let current = token
        let base = scratch.appending(path: "flash-hybrid-\(UUID().uuidString)")
        let requestedLanguage = DictationLocaleCapabilities.whisperLanguageCode(for: languageProvider())
        let whisperLanguage = readyModel == .tiny ? "en" : requestedLanguage
        let args = WhisperLocalDictationEngine.arguments(
            model: models.modelURL(readyModel),
            wav: base.appendingPathExtension("wav"),
            outputBase: base,
            language: whisperLanguage,
            vocabulary: lastVocabulary,
            promptOverride: lastWhisperPrompt)
        let run = WhisperRun()
        currentRun = run
        Task.detached { [weak self] in
            let result = WhisperLocalDictationEngine.transcribePCM(
                pcm: pcmData, binary: binary, base: base, arguments: args, run: run)
            await MainActor.run { [weak self] in
                guard let self, self.token == current, let activeDone = self.finishing else { return }
                self.tearDown()
                switch result {
                case .success(let text) where !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty:
                    // Whisper produced a clean bilingual transcript; clear stale Apple segment alternatives
                    // so Tier 1 doesn't apply Apple's mismatched indices over Whisper's output.
                    self.latestSegmentAlternatives = []
                    activeDone(.success(text))
                default:
                    activeDone(.success(appleFallback))
                }
            }
        }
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
        currentRun?.cancel()
        currentRun = nil
        task?.cancel()
        task = nil
        request = nil
        accumulator = nil
        whisperStarted = false
        finishing = nil
    }
}

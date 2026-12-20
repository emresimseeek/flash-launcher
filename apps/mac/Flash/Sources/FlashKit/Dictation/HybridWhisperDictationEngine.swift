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

    func byteCount() -> Int {
        lock.withLock { pcm.count }
    }

    func data(from offset: Int) -> Data? {
        lock.withLock {
            guard !overflowed, !pcm.isEmpty else { return nil }
            let start = min(max(0, offset), pcm.count)
            return pcm.subdata(in: start..<pcm.count)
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

/// Zero-touch hybrid engine: Apple Speech provides live partials for the floating pill while the
/// same tap buffers 16 kHz PCM. A ~0.55 s speech pause refines that utterance with warm local
/// `whisper-server` (Base by default) and streams the clean text live; Apple Speech never streams
/// raw garbage into the target text field. Stopping refines any remaining audio.
///
/// If the Base model is not downloaded yet (and `autoDownloadTurbo` is on), it kicks off a quiet
/// single-flight background download while immediately answering with Apple Speech so dictation
/// never blocks or fails.
@MainActor
public final class HybridWhisperDictationEngine: DictationEngine {
    public var onLevel: (@MainActor (Double) -> Void)?
    public var onPartial: (@MainActor (String) -> Void)?
    public var onRefinedPartial: (@MainActor (String) -> Void)?
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?
    public private(set) var latestSegmentAlternatives: [[String]] = []

    private let models: WhisperModelManager
    private let server: WhisperServerManager?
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
    private var rawAppleText = ""
    private var appleBaseline = ""
    private var lastVocabulary: [String] = []
    private var lastWhisperPrompt: String?
    private var didRetryOnlineFallback = false
    private var finishing: (@MainActor (Result<String, DictationEngineError>) -> Void)?
    private var finalWait: (any ScheduledWork)?
    private var pauseWork: (any ScheduledWork)?
    private var appleDone = false
    private var whisperStarted = false
    private var currentRun: WhisperRun?
    private var flushTask: Task<Void, Never>?
    private var refinedText = ""
    private var consumedByteOffset = 0
    private var hadSpeechInSegment = false
    private var utteranceGeneration: UInt64 = 0
    private var token: UInt64 = 0

    public init(
        models: WhisperModelManager,
        modelSize: @escaping @MainActor () -> WhisperModelSize,
        scheduler: Scheduler,
        languageProvider: @escaping @MainActor () -> String = { "auto" },
        autoDownloadTurbo: @escaping @MainActor () -> Bool = { true },
        scratch: URL = FileManager.default.temporaryDirectory,
        server: WhisperServerManager? = nil
    ) {
        self.models = models
        self.server = server
        self.modelSize = modelSize
        self.scheduler = scheduler
        self.languageProvider = languageProvider
        self.autoDownloadTurbo = autoDownloadTurbo
        self.scratch = scratch
    }

    /// Resolves the best ready multilingual model: the configured model when installed, else Base
    /// (the recommended default), then Small, then Tiny.
    public func resolvedReadyModel() -> WhisperModelSize? {
        let configured = modelSize()
        if models.isInstalled(configured) { return configured }
        if models.isInstalled(.base) { return .base }
        if models.isInstalled(.small) { return .small }
        if models.isInstalled(.tiny) { return .tiny }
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

        // Trigger zero-touch Base (142 MB) download silently only when helper exists and model is missing.
        if models.binaryURL() != nil, !models.isInstalled(.base), autoDownloadTurbo() {
            models.ensureAutoDownload(.base)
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
        rawAppleText = ""
        appleBaseline = ""
        latestSegmentAlternatives = []
        refinedText = ""
        consumedByteOffset = 0
        hadSpeechInSegment = false
        utteranceGeneration &+= 1
        appleDone = false
        whisperStarted = false
        if let model = resolvedReadyModel() {
            server?.warmUp(model: model)
        }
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
        rawAppleText = text
        let visible = DictationUtteranceText.visible(text, baseline: appleBaseline)
        let trimmed = visible.trimmingCharacters(in: .whitespacesAndNewlines)
        let changed = visible != latestAppleText && !trimmed.isEmpty
        latestAppleText = visible
        latestSegmentAlternatives = alternatives
        if isFinal {
            appleDone = true
            if finishing != nil {
                completeWithWhisperOrApple()
            } else if changed || hadSpeechInSegment {
                hadSpeechInSegment = true
                pauseWork?.cancel()
                pauseWork = nil
                flushPauseSegment(token: token)
            }
        } else {
            onPartial?(visible)
            if changed {
                hadSpeechInSegment = true
                pauseWork?.cancel()
                pauseWork = scheduler.schedule(after: DictationMetrics.hybridPauseDelay) { [weak self] in
                    guard let self, self.token == token else { return }
                    self.pauseWork = nil
                    self.flushPauseSegment(token: token)
                }
            }
        }
    }

    /// A pause-triggered utterance refinement: warm whisper-server (~250-500 ms) -> clean phrase.
    private func flushPauseSegment(token: UInt64) {
        guard token == self.token, hadSpeechInSegment, let accumulator = self.accumulator,
            let model = resolvedReadyModel()
        else { return }
        let start = consumedByteOffset
        let end = accumulator.byteCount()
        guard end > start, let slice = accumulator.data(from: start), !slice.isEmpty else { return }
        consumedByteOffset = end
        hadSpeechInSegment = false
        let generation = utteranceGeneration
        let requestedLanguage = DictationLocaleCapabilities.whisperLanguageCode(for: languageProvider())
        let language = model == .tiny ? "en" : requestedLanguage
        let vocabulary = lastVocabulary
        let promptOverride = lastWhisperPrompt
        let prompt = WhisperLocalDictationEngine.resolvedPrompt(
            vocabulary: vocabulary, promptOverride: promptOverride)
        let modelURL = models.modelURL(model)
        let binary = models.binaryURL()
        let server = self.server
        let base = scratch.appending(path: "flash-hybrid-segment-\(UUID().uuidString)")
        let run = WhisperRun()
        let previous = flushTask
        flushTask = Task { @MainActor [weak self] in
            _ = await previous?.value
            guard let self, self.token == token, self.utteranceGeneration == generation else { return }
            if let server,
                let text = await server.transcribe(
                    pcm: slice, model: model, language: language, prompt: prompt)
            {
                self.appendRefined(text, generation: generation, token: token)
                return
            }
            guard let binary else { return }
            let args = WhisperLocalDictationEngine.arguments(
                model: modelURL, wav: base.appendingPathExtension("wav"), outputBase: base,
                language: language, vocabulary: vocabulary, promptOverride: promptOverride,
                durationSeconds: WhisperLocalDictationEngine.durationSeconds(pcm: slice))
            let result = await Task.detached {
                WhisperLocalDictationEngine.transcribePCM(
                    pcm: slice, binary: binary, base: base, arguments: args, run: run)
            }.value
            guard self.token == token, self.utteranceGeneration == generation else { return }
            if case .success(let text) = result {
                self.appendRefined(text, generation: generation, token: token)
            }
        }
    }

    private func appendRefined(_ raw: String, generation: UInt64, token: UInt64) {
        guard self.token == token, self.utteranceGeneration == generation else { return }
        let cleaned = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleaned.isEmpty else { return }
        refinedText = refinedText.isEmpty ? cleaned : refinedText + " " + cleaned
        onRefinedPartial?(refinedText)
    }

    /// Starts a fresh utterance after Return/Enter without stopping the session.
    public func resetUtterance() {
        utteranceGeneration &+= 1
        appleBaseline = rawAppleText
        latestAppleText = ""
        latestSegmentAlternatives = []
        refinedText = ""
        consumedByteOffset = accumulator?.byteCount() ?? 0
        hadSpeechInSegment = false
        pauseWork?.cancel()
        pauseWork = nil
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
        pauseWork?.cancel()
        pauseWork = nil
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
        pauseWork?.cancel()
        pauseWork = nil
        let appleFallback = latestAppleText
        let accumulator = self.accumulator
        self.accumulator = nil
        task?.cancel()
        task = nil
        request = nil

        guard let binary = models.binaryURL(),
            let readyModel = resolvedReadyModel(),
            let accumulator
        else {
            tearDown()
            done(.success(appleFallback))
            return
        }

        let current = token
        let pending = accumulator.data(from: consumedByteOffset)
        let requestedLanguage = DictationLocaleCapabilities.whisperLanguageCode(for: languageProvider())
        let language = readyModel == .tiny ? "en" : requestedLanguage
        let vocabulary = lastVocabulary
        let promptOverride = lastWhisperPrompt
        let prompt = WhisperLocalDictationEngine.resolvedPrompt(
            vocabulary: vocabulary, promptOverride: promptOverride)
        let modelURL = models.modelURL(readyModel)
        let server = self.server
        let base = scratch.appending(path: "flash-hybrid-\(UUID().uuidString)")
        let run = WhisperRun()
        currentRun = run
        let priorFlush = flushTask
        flushTask = nil
        Task { @MainActor [weak self] in
            await priorFlush?.value
            guard let self, self.token == current, let activeDone = self.finishing else { return }
            var finalText = self.refinedText
            if let pending, !pending.isEmpty {
                let remaining: String?
                if let server,
                    let text = await server.transcribe(
                        pcm: pending, model: readyModel, language: language, prompt: prompt)
                {
                    remaining = text
                } else {
                    let args = WhisperLocalDictationEngine.arguments(
                        model: modelURL, wav: base.appendingPathExtension("wav"), outputBase: base,
                        language: language, vocabulary: vocabulary, promptOverride: promptOverride,
                        durationSeconds: WhisperLocalDictationEngine.durationSeconds(pcm: pending))
                    let result = await Task.detached {
                        WhisperLocalDictationEngine.transcribePCM(
                            pcm: pending, binary: binary, base: base, arguments: args, run: run)
                    }.value
                    if case .success(let text) = result {
                        remaining = text
                    } else {
                        remaining = nil
                    }
                }
                if let remaining {
                    let cleaned = remaining.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !cleaned.isEmpty {
                        finalText = finalText.isEmpty ? cleaned : finalText + " " + cleaned
                    }
                }
            }
            self.tearDown()
            if !finalText.isEmpty {
                // Whisper produced clean text; clear stale Apple segment alternatives so Tier 1
                // doesn't apply Apple's mismatched indices over Whisper's output.
                self.latestSegmentAlternatives = []
                activeDone(.success(finalText))
            } else {
                activeDone(.success(appleFallback))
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
        pauseWork?.cancel()
        pauseWork = nil
        flushTask?.cancel()
        flushTask = nil
        currentRun?.cancel()
        currentRun = nil
        task?.cancel()
        task = nil
        request = nil
        accumulator = nil
        whisperStarted = false
        finishing = nil
        hadSpeechInSegment = false
    }
}

import AVFAudio
import AVFoundation
import Foundation

/// Collects tap buffers as 16 kHz mono 16-bit PCM on the audio thread.
final class WhisperPCMAccumulator: @unchecked Sendable {
    private let lock = NSLock()
    private var pcm = Data()
    private let converter: AVAudioConverter
    private let output: AVAudioFormat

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
        let ratio = output.sampleRate / buffer.format.sampleRate
        let capacity = AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 1
        guard let converted = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: capacity) else { return }
        let source = OneShotSource(buffer)
        var error: NSError?
        converter.convert(to: converted, error: &error) { _, status in
            source.next(status)
        }
        guard error == nil, let channels = converted.int16ChannelData else { return }
        let bytes = Data(bytes: channels[0], count: Int(converted.frameLength) * MemoryLayout<Int16>.size)
        lock.withLock { pcm.append(bytes) }
    }

    func take() -> Data {
        lock.withLock {
            let out = pcm
            pcm = Data()
            return out
        }
    }
}

/// The running whisper-cli, so Cancel stops it (and its WAV is deleted) instead of letting it run on.
final class WhisperRun: @unchecked Sendable {
    private let lock = NSLock()
    private var process: Process?
    private var cancelled = false

    /// False when Cancel came first; the caller then stops the process it just started.
    func attach(_ process: Process) -> Bool {
        lock.withLock {
            guard !cancelled else { return false }
            self.process = process
            return true
        }
    }

    func cancel() {
        lock.withLock {
            cancelled = true
            if process?.isRunning == true { process?.terminate() }
        }
    }

    var isCancelled: Bool { lock.withLock { cancelled } }
}

/// Hands one buffer to the converter, then says there is nothing more for now.
private final class OneShotSource: @unchecked Sendable {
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

/// Records the microphone to a local WAV file and transcribes it with the user's `whisper-cli`
/// (Metal-accelerated on Apple Silicon builds). Nothing goes over the network; the WAV and the
/// text file are deleted as soon as the text is read.
@MainActor
public final class WhisperLocalDictationEngine: DictationEngine {
    public var onLevel: (@MainActor (Double) -> Void)?
    public var onPartial: (@MainActor (String) -> Void)?
    public var onRefinedPartial: (@MainActor (String) -> Void)?
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?

    private let models: WhisperModelManager
    private let server: WhisperServerManager?
    private let modelSize: @MainActor () -> WhisperModelSize
    private let languageProvider: @MainActor () -> String
    private let scratch: URL
    private var audioEngine: AVAudioEngine?
    private var accumulator: WhisperPCMAccumulator?
    private var routeObserver: (any NSObjectProtocol)?
    private var vocabulary: [String] = []
    private var whisperPrompt: String?
    private var token: UInt64 = 0
    private var currentRun: WhisperRun?

    public init(
        models: WhisperModelManager, modelSize: @escaping @MainActor () -> WhisperModelSize,
        languageProvider: @escaping @MainActor () -> String = { "auto" },
        scratch: URL = FileManager.default.temporaryDirectory,
        server: WhisperServerManager? = nil
    ) {
        self.models = models
        self.server = server
        self.modelSize = modelSize
        self.languageProvider = languageProvider
        self.scratch = scratch
    }

    /// The missing piece, said plainly, before the microphone is opened.
    public func readiness() -> DictationEngineError? {
        let size = modelSize()
        if models.binaryURL() == nil {
            return DictationEngineError(
                "whisper-cli is not installed; install whisper.cpp (brew install whisper-cpp) or switch to Apple Speech"
            )
        }
        if !models.isInstalled(size) {
            return DictationEngineError(
                "The \(size.rawValue) whisper model is not downloaded; download it in Settings > Dictation")
        }
        return nil
    }

    public func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void) {
        start(vocabulary: vocabulary, whisperPrompt: nil, completion: completion)
    }

    public func start(
        vocabulary: [String], whisperPrompt: String?,
        completion: @escaping @MainActor (DictationEngineError?) -> Void
    ) {
        if let missing = readiness() { return completion(missing) }
        self.vocabulary = vocabulary
        self.whisperPrompt = whisperPrompt
        // A cancel while the permission prompt is up moves the token on, so the late answer
        // never opens the microphone.
        token &+= 1
        let requested = token
        DictationPermissions.microphone { granted in
            Task { @MainActor [weak self] in
                guard let self, self.token == requested else { return }
                guard granted else { return completion(.microphoneDenied) }
                completion(self.begin())
            }
        }
    }

    private func begin() -> DictationEngineError? {
        stopAudio()
        let engine = AVAudioEngine()
        let input = engine.inputNode
        let format = input.outputFormat(forBus: DictationMetrics.inputBus)
        guard format.channelCount > 0, format.sampleRate > 0, let accumulator = WhisperPCMAccumulator(input: format)
        else { return .noInput }
        // Lazy warm start: load the model into whisper-server while the user speaks.
        server?.warmUp(model: modelSize())
        token &+= 1
        let current = token
        DictationPermissions.installTap(
            on: input, format: format, sink: { accumulator.append($0) },
            level: { value in Task { @MainActor [weak self] in self?.level(value, token: current) } })
        engine.prepare()
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: DictationMetrics.inputBus)
            return .noInput
        }
        routeObserver = DictationPermissions.observeRouteChange(engine: engine) {
            Task { @MainActor [weak self] in
                guard let self, self.token == current, self.audioEngine != nil else { return }
                self.cancel()
                self.onFailure?(.routeChanged)
            }
        }
        audioEngine = engine
        self.accumulator = accumulator
        return nil
    }

    private func level(_ value: Double, token: UInt64) {
        guard token == self.token, audioEngine != nil else { return }
        onLevel?(value)
    }

    public func finish(completion: @escaping @MainActor (Result<String, DictationEngineError>) -> Void) {
        guard let accumulator, let binary = models.binaryURL() else {
            stopAudio()
            return completion(.failure(readiness() ?? .noInput))
        }
        stopAudio()
        self.accumulator = nil
        let pcm = accumulator.take()
        let size = modelSize()
        let base = scratch.appending(path: "flash-dictation-\(UUID().uuidString)")
        let requestedLanguage = DictationLocaleCapabilities.whisperLanguageCode(for: languageProvider())
        let whisperLanguage = size == .tiny ? "en" : requestedLanguage
        let prompt = Self.resolvedPrompt(vocabulary: vocabulary, promptOverride: whisperPrompt)
        let arguments = Self.arguments(
            model: models.modelURL(size), wav: base.appendingPathExtension("wav"), outputBase: base,
            language: whisperLanguage, vocabulary: vocabulary, promptOverride: whisperPrompt,
            durationSeconds: Self.durationSeconds(pcm: pcm))
        let current = token
        let run = WhisperRun()
        currentRun = run
        let server = self.server
        Task { @MainActor [weak self] in
            if let server,
                let text = await server.transcribe(
                    pcm: pcm, model: size, language: whisperLanguage, prompt: prompt)
            {
                guard let self, self.token == current else { return }
                completion(.success(text))
                return
            }
            let result = await Task.detached {
                Self.transcribe(pcm: pcm, binary: binary, base: base, arguments: arguments, run: run)
            }.value
            await MainActor.run { [weak self] in
                guard let self, self.token == current else { return }
                completion(result)
            }
        }
    }

    /// The prompt text handed to whisper-server (`--prompt` in `whisper-cli`): a core bilingual
    /// prompt override wins, else the vocabulary terms joined.
    public nonisolated static func resolvedPrompt(vocabulary: [String], promptOverride: String? = nil) -> String? {
        let trimmedOverride = promptOverride?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if !trimmedOverride.isEmpty { return trimmedOverride }
        let terms = vocabulary.prefix(DictationMetrics.promptTermLimit).joined(separator: ", ")
        return terms.isEmpty ? nil : terms
    }

    public nonisolated static func durationSeconds(pcm: Data) -> Double {
        Double(pcm.count / 2) / DictationMetrics.whisperSampleRate
    }

    /// The `whisper-cli` arguments: text only (`-nt`, `-np`), greedy decoding (`-bs 1 -bo 1`),
    /// Flash Attention (`-fa`), safe dynamic `-ac` for short clips, written to `<base>.txt`
    /// (`-otxt -of`), with the Core bilingual prompt (or custom vocabulary) as initial prompt so
    /// rare terms spell right.
    public nonisolated static func arguments(
        model: URL, wav: URL, outputBase: URL, language: String, vocabulary: [String],
        promptOverride: String? = nil, durationSeconds: Double = 0
    ) -> [String] {
        var args = [
            "-m", model.path(percentEncoded: false), "-f", wav.path(percentEncoded: false), "-l", language, "-nt",
            "-np", "-bs", "1", "-bo", "1", "-fa",
        ]
        if let frames = WhisperServerManager.audioContextFrames(durationSeconds: durationSeconds) {
            args += ["-ac", String(frames)]
        }
        args += ["-otxt", "-of", outputBase.path(percentEncoded: false)]
        if let prompt = resolvedPrompt(vocabulary: vocabulary, promptOverride: promptOverride) {
            args += ["--prompt", prompt]
        }
        return args
    }

    nonisolated static func transcribePCM(
        pcm: Data, binary: URL, base: URL, arguments: [String], run: WhisperRun
    ) -> Result<String, DictationEngineError> {
        transcribe(pcm: pcm, binary: binary, base: base, arguments: arguments, run: run)
    }

    private nonisolated static func transcribe(
        pcm: Data, binary: URL, base: URL, arguments: [String], run: WhisperRun
    ) -> Result<String, DictationEngineError> {
        let wav = base.appendingPathExtension("wav")
        let text = base.appendingPathExtension("txt")
        defer {
            try? FileManager.default.removeItem(at: wav)
            try? FileManager.default.removeItem(at: text)
        }
        guard !pcm.isEmpty else { return .success("") }
        do {
            try WAVFile.data(pcm16: pcm, sampleRate: Int(DictationMetrics.whisperSampleRate)).write(to: wav)
        } catch {
            return .failure(DictationEngineError("The recording could not be saved for whisper.cpp"))
        }
        let process = Process()
        process.executableURL = binary
        process.arguments = arguments
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        do {
            try process.run()
        } catch {
            return .failure(DictationEngineError("whisper-cli could not be started"))
        }
        guard run.attach(process) else {
            process.terminate()
            process.waitUntilExit()
            return .success("")
        }
        let limit = Double(DictationMetrics.whisperTimeout.components.seconds)
        if exited.wait(timeout: .now() + limit) == .timedOut {
            process.terminate()
            process.waitUntilExit()
            return .failure(DictationEngineError("whisper-cli took too long and was stopped"))
        }
        if run.isCancelled { return .success("") }
        guard process.terminationStatus == 0, let output = try? String(contentsOf: text, encoding: .utf8) else {
            return .failure(DictationEngineError("whisper-cli could not transcribe the recording"))
        }
        return .success(output.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    public func cancel() {
        stopAudio()
        accumulator = nil
        currentRun?.cancel()
        currentRun = nil
        token &+= 1
    }

    public func resetUtterance() {}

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
}

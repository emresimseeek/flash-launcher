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
        "On-device speech is not available for this language; download it in System Settings > Keyboard > Dictation")
    public static let noInput = DictationEngineError("No microphone input is available")
    public static let routeChanged = DictationEngineError("The audio device changed; dictation stopped")
}

/// One offline speech-to-text engine. Nothing it hears leaves the Mac, and it holds no microphone,
/// tap or task between dictations.
@MainActor
public protocol DictationEngine: AnyObject {
    /// The input level, `0...1`, about every tap buffer.
    var onLevel: (@MainActor (Double) -> Void)? { get set }
    /// Words heard so far, for the pill's live preview (engines that cannot stream never call it).
    var onPartial: (@MainActor (String) -> Void)? { get set }
    /// The engine stopped by itself (route change, recognizer failure).
    var onFailure: (@MainActor (DictationEngineError) -> Void)? { get set }
    /// Asks for permissions where needed, then starts listening.
    func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void)
    /// Stops listening and hands over the final transcript.
    func finish(completion: @escaping @MainActor (Result<String, DictationEngineError>) -> Void)
    /// Stops listening and drops what was heard.
    func cancel()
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

/// The microphone permission dance shared by both engines, outside the main actor so the
/// framework's callbacks on other queues never trip Swift 6's isolation checks.
enum DictationPermissions {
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

/// `AVAudioEngine` + `SFSpeechRecognizer` with `requiresOnDeviceRecognition`, so audio never leaves
/// the Mac. Custom vocabulary goes in as `contextualStrings`.
@MainActor
public final class AppleSpeechDictationEngine: DictationEngine {
    public var onLevel: (@MainActor (Double) -> Void)?
    public var onPartial: (@MainActor (String) -> Void)?
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?

    private var audioEngine: AVAudioEngine?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var routeObserver: (any NSObjectProtocol)?
    private var latest = ""
    private var finishing: (@MainActor (Result<String, DictationEngineError>) -> Void)?
    private var finalWait: (any ScheduledWork)?
    private var token: UInt64 = 0
    private let scheduler: Scheduler

    public init(scheduler: Scheduler) {
        self.scheduler = scheduler
    }

    public func start(vocabulary: [String], completion: @escaping @MainActor (DictationEngineError?) -> Void) {
        // A cancel while the permission prompt is up moves the token on, so the late answer
        // never opens the microphone.
        token &+= 1
        let requested = token
        DictationPermissions.microphone { micOK in
            DictationPermissions.speech { speechOK in
                Task { @MainActor [weak self] in
                    guard let self, self.token == requested else { return }
                    guard micOK else { return completion(.microphoneDenied) }
                    guard speechOK else { return completion(.speechDenied) }
                    completion(self.begin(vocabulary: vocabulary))
                }
            }
        }
    }

    private func begin(vocabulary: [String]) -> DictationEngineError? {
        tearDown()
        guard let recognizer = SFSpeechRecognizer(), recognizer.isAvailable, recognizer.supportsOnDeviceRecognition
        else { return .onDeviceUnavailable }
        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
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
            level: { value in Task { @MainActor [weak self] in self?.level(value, token: current) } })
        engine.prepare()
        do {
            try engine.start()
        } catch {
            input.removeTap(onBus: DictationMetrics.inputBus)
            return .noInput
        }
        routeObserver = DictationPermissions.observeRouteChange(engine: engine) {
            Task { @MainActor [weak self] in self?.fail(.routeChanged, token: current) }
        }
        task = Self.recognize(
            recognizer: recognizer, request: request,
            onText: { text, isFinal in
                Task { @MainActor [weak self] in self?.heard(text, isFinal: isFinal, token: current) }
            },
            onError: { Task { @MainActor [weak self] in self?.recognizerEnded(token: current) } })
        self.request = request
        audioEngine = engine
        latest = ""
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
        onText: @escaping @Sendable (String, Bool) -> Void, onError: @escaping @Sendable () -> Void
    ) -> SFSpeechRecognitionTask {
        recognizer.recognitionTask(with: request) { result, error in
            if let result {
                onText(result.bestTranscription.formattedString, result.isFinal)
            } else if error != nil {
                onError()
            }
        }
    }

    private func level(_ value: Double, token: UInt64) {
        guard token == self.token, audioEngine != nil else { return }
        onLevel?(value)
    }

    private func heard(_ text: String, isFinal: Bool, token: UInt64) {
        guard token == self.token else { return }
        latest = text
        if isFinal {
            deliverFinal()
        } else {
            onPartial?(text)
        }
    }

    private func recognizerEnded(token: UInt64) {
        guard token == self.token else { return }
        if finishing != nil {
            deliverFinal()
        } else {
            fail(.onDeviceUnavailable, token: token)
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
    public var onFailure: (@MainActor (DictationEngineError) -> Void)?
    public var startError: DictationEngineError?
    public var transcript: Result<String, DictationEngineError> = .success("")
    public private(set) var starts = 0
    public private(set) var finishes = 0
    public private(set) var cancels = 0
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

    /// Plays a level and a partial as the live engine would.
    public func emit(level: Double, partial: String? = nil) {
        onLevel?(level)
        if let partial { onPartial?(partial) }
    }
}

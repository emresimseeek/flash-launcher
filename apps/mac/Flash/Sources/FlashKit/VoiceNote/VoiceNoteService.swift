import AVFAudio
import AVFoundation
import AppKit
import Foundation
import Speech

/// Preflight result for microphone + on-device Speech availability.
public enum VoiceNoteAvailability: Equatable, Sendable {
    case ready
    case permissionRequired
    case onDeviceUnavailable
}

/// Platform boundary for local on-device dictation, microphone capture, Markdown export,
/// clipboard copy, and the Space Black Matte HUD overlay panel.
@MainActor
public protocol VoiceNoteDriver: AnyObject {
    var isShown: Bool { get }
    var isListeningActive: Bool { get }

    var onToggleListening: (@MainActor () -> Void)? { get set }
    var onCopyText: (@MainActor () -> Void)? { get set }
    var onSaveNote: (@MainActor () -> Void)? { get set }
    var onExportMarkdown: (@MainActor () -> Void)? { get set }
    var onClearTranscript: (@MainActor () -> Void)? { get set }
    var onCopyNote: (@MainActor (UUID) -> Void)? { get set }
    var onDeleteNote: (@MainActor (UUID) -> Void)? { get set }
    var onClearAllNotes: (@MainActor () -> Void)? { get set }
    var onOpenPermissions: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    var onPartialResult: (@MainActor (String) -> Void)? { get set }
    var onFinalResult: (@MainActor (String) -> Void)? { get set }
    var onSessionError: (@MainActor (String) -> Void)? { get set }

    func checkAvailabilityAndPermissions(completion: @escaping @MainActor (VoiceNoteAvailability) -> Void)
    func startListening() -> Bool
    func stopListening()
    func openPrivacySettings()
    func copyToClipboard(_ text: String)
    func exportMarkdown(_ markdown: String) -> URL?
    func showOrUpdate(snapshot: VoiceNoteSnapshot)
    func hideOverlay()
    func tearDown()
}

/// Live macOS driver using lazy `-delay_framework Speech` + `AVAudioEngine` strictly on-device
/// (`request.requiresOnDeviceRecognition = true`). Never sends audio off-device and holds zero
/// active audio taps, zero recognition sessions, zero timers, and zero panels while idle or hidden.
@MainActor
public final class LiveVoiceNoteDriver: VoiceNoteDriver {
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let outputDirectoryProvider: () -> URL
    private let ordersOnScreen: Bool
    private let usesSystemSpeech: Bool

    private var overlay: VoiceNoteOverlayPanel?
    private var audioEngine: AVAudioEngine?
    private var audioConfigObserver: (any NSObjectProtocol)?
    private var recognitionRequest: SFSpeechAudioBufferRecognitionRequest?
    private var recognitionTask: SFSpeechRecognitionTask?
    private var speechRecognizer: SFSpeechRecognizer?
    private var sessionToken: UInt64 = 0
    private var virtualListeningActive = false

    /// Exposes the HUD panel for zero-resource lifecycle checks (`nil` while hidden).
    public var hudPanel: VoiceNoteOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var isListeningActive: Bool {
        if usesSystemSpeech {
            return audioEngine != nil || recognitionTask != nil || recognitionRequest != nil
        }
        return virtualListeningActive
    }

    public var onToggleListening: (@MainActor () -> Void)?
    public var onCopyText: (@MainActor () -> Void)?
    public var onSaveNote: (@MainActor () -> Void)?
    public var onExportMarkdown: (@MainActor () -> Void)?
    public var onClearTranscript: (@MainActor () -> Void)?
    public var onCopyNote: (@MainActor (UUID) -> Void)?
    public var onDeleteNote: (@MainActor (UUID) -> Void)?
    public var onClearAllNotes: (@MainActor () -> Void)?
    public var onOpenPermissions: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var onPartialResult: (@MainActor (String) -> Void)?
    public var onFinalResult: (@MainActor (String) -> Void)?
    public var onSessionError: (@MainActor (String) -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        outputDirectoryProvider: (() -> URL)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemSpeech: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.outputDirectoryProvider = outputDirectoryProvider ?? Self.defaultOutputDirectory
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemSpeech = usesSystemSpeech
    }

    public func checkAvailabilityAndPermissions(completion: @escaping @MainActor (VoiceNoteAvailability) -> Void) {
        guard usesSystemSpeech else {
            completion(.ready)
            return
        }

        let finishWithSpeechAndOnDeviceCheck: @MainActor () -> Void = {
            let speechStatus = SFSpeechRecognizer.authorizationStatus()
            switch speechStatus {
            case .authorized:
                completion(Self.checkOnDeviceSupport())
            case .notDetermined:
                Self.requestSpeechAuthorization { status in
                    Task { @MainActor in
                        if status == .authorized {
                            completion(Self.checkOnDeviceSupport())
                        } else {
                            completion(.permissionRequired)
                        }
                    }
                }
            case .denied, .restricted:
                completion(.permissionRequired)
            @unknown default:
                completion(.permissionRequired)
            }
        }

        let micStatus = AVCaptureDevice.authorizationStatus(for: .audio)
        switch micStatus {
        case .authorized:
            finishWithSpeechAndOnDeviceCheck()
        case .notDetermined:
            Self.requestMicrophoneAccess { granted in
                Task { @MainActor in
                    if granted {
                        finishWithSpeechAndOnDeviceCheck()
                    } else {
                        completion(.permissionRequired)
                    }
                }
            }
        case .denied, .restricted:
            completion(.permissionRequired)
        @unknown default:
            completion(.permissionRequired)
        }
    }

    public func startListening() -> Bool {
        stopListening()
        guard usesSystemSpeech else {
            virtualListeningActive = true
            return true
        }

        guard let recognizer = SFSpeechRecognizer(),
            recognizer.isAvailable,
            recognizer.supportsOnDeviceRecognition
        else {
            return false
        }

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true

        let engine = AVAudioEngine()
        let inputNode = engine.inputNode
        let format = inputNode.outputFormat(forBus: VoiceNoteMetrics.audioInputBus)
        guard format.channelCount > 0, format.sampleRate > 0 else {
            return false
        }

        Self.installAudioTap(on: inputNode, format: format, request: request)
        engine.prepare()
        do {
            try engine.start()
        } catch {
            inputNode.removeTap(onBus: VoiceNoteMetrics.audioInputBus)
            engine.stop()
            return false
        }

        sessionToken &+= 1
        let activeToken = sessionToken
        let observer = Self.observeAudioConfigurationChange(
            for: engine,
            center: NotificationCenter.default
        ) { [weak self] in
            Task { @MainActor [weak self] in
                guard let self, self.sessionToken == activeToken, self.isListeningActive else { return }
                self.stopListening()
                self.onSessionError?("Audio route changed; dictation stopped")
            }
        }
        let task = Self.startRecognitionTask(
            recognizer: recognizer,
            request: request,
            onTranscript: { [weak self] text, isFinal in
                Task { @MainActor [weak self] in
                    guard let self, self.sessionToken == activeToken, self.isListeningActive else { return }
                    if isFinal {
                        self.onFinalResult?(text)
                    } else {
                        self.onPartialResult?(text)
                    }
                }
            },
            onFailure: { [weak self] in
                Task { @MainActor [weak self] in
                    guard let self, self.sessionToken == activeToken, self.isListeningActive else { return }
                    self.stopListening()
                    self.onSessionError?("On-device dictation session ended")
                }
            }
        )

        self.speechRecognizer = recognizer
        self.recognitionRequest = request
        self.audioEngine = engine
        self.audioConfigObserver = observer
        self.recognitionTask = task
        return true
    }

    public func stopListening() {
        sessionToken &+= 1
        virtualListeningActive = false
        if let observer = audioConfigObserver {
            NotificationCenter.default.removeObserver(observer)
            audioConfigObserver = nil
        }
        if let engine = audioEngine {
            engine.inputNode.removeTap(onBus: VoiceNoteMetrics.audioInputBus)
            engine.stop()
        }
        recognitionRequest?.endAudio()
        recognitionTask?.cancel()
        recognitionTask = nil
        recognitionRequest = nil
        audioEngine = nil
        speechRecognizer = nil
    }

    public func openPrivacySettings() {
        guard usesSystemSpeech else { return }
        let micDenied = AVCaptureDevice.authorizationStatus(for: .audio) != .authorized
        let target = micDenied ? VoiceNoteMetrics.microphoneSettingsURL : VoiceNoteMetrics.speechRecognitionSettingsURL
        _ = NSWorkspace.shared.open(target)
    }

    public func copyToClipboard(_ text: String) {
        guard usesSystemSpeech else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(text, forType: .string)
    }

    public func exportMarkdown(_ markdown: String) -> URL? {
        let dir = outputDirectoryProvider()
        let url = VoiceNoteModel.uniqueExportURL(in: dir)
        guard VoiceNoteModel.writeMarkdown(markdown, to: url) else {
            return nil
        }
        return url
    }

    public func showOrUpdate(snapshot: VoiceNoteSnapshot) {
        let hud: VoiceNoteOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = VoiceNoteOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onToggleListening = { [weak self] in self?.onToggleListening?() }
            created.onCopyText = { [weak self] in self?.onCopyText?() }
            created.onSaveNote = { [weak self] in self?.onSaveNote?() }
            created.onExportMarkdown = { [weak self] in self?.onExportMarkdown?() }
            created.onClearTranscript = { [weak self] in self?.onClearTranscript?() }
            created.onCopyNote = { [weak self] id in self?.onCopyNote?(id) }
            created.onDeleteNote = { [weak self] id in self?.onDeleteNote?(id) }
            created.onClearAllNotes = { [weak self] in self?.onClearAllNotes?() }
            created.onOpenPermissions = { [weak self] in self?.onOpenPermissions?() }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
    }

    public func hideOverlay() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        stopListening()
        hideOverlay()
    }

    private static func checkOnDeviceSupport() -> VoiceNoteAvailability {
        guard let recognizer = SFSpeechRecognizer(),
            recognizer.isAvailable,
            recognizer.supportsOnDeviceRecognition
        else {
            return .onDeviceUnavailable
        }
        return .ready
    }

    /// Runs outside `@MainActor` so `SFSpeechRecognizer.requestAuthorization` callbacks on arbitrary
    /// queues never trip Swift 6's `@MainActor` runtime isolation check.
    internal nonisolated static func requestSpeechAuthorization(
        using requester: (@escaping (SFSpeechRecognizerAuthorizationStatus) -> Void) -> Void = {
            SFSpeechRecognizer.requestAuthorization($0)
        },
        completion: @escaping @Sendable (SFSpeechRecognizerAuthorizationStatus) -> Void
    ) {
        requester { status in
            completion(status)
        }
    }

    /// Runs outside `@MainActor` so `AVCaptureDevice.requestAccess` callbacks on arbitrary queues
    /// never trip Swift 6's `@MainActor` runtime isolation check.
    internal nonisolated static func requestMicrophoneAccess(
        using requester: (@escaping @Sendable (Bool) -> Void) -> Void = {
            AVCaptureDevice.requestAccess(for: .audio, completionHandler: $0)
        },
        completion: @escaping @Sendable (Bool) -> Void
    ) {
        requester { granted in
            completion(granted)
        }
    }

    /// Observes `AVAudioEngineConfigurationChange` outside `@MainActor` so headphone/device route
    /// changes delivered off-main never assert main-queue isolation.
    internal nonisolated static func observeAudioConfigurationChange(
        for engine: AnyObject?,
        center: NotificationCenter,
        onChange: @escaping @Sendable () -> Void
    ) -> any NSObjectProtocol {
        center.addObserver(
            forName: .AVAudioEngineConfigurationChange,
            object: engine,
            queue: nil
        ) { _ in
            onChange()
        }
    }

    /// Runs outside `@MainActor` so the real-time audio tap closure never asserts main-queue execution.
    private nonisolated static func installAudioTap(
        on inputNode: AVAudioInputNode,
        format: AVAudioFormat,
        request: SFSpeechAudioBufferRecognitionRequest
    ) {
        inputNode.installTap(
            onBus: VoiceNoteMetrics.audioInputBus,
            bufferSize: VoiceNoteMetrics.audioTapBufferFrames,
            format: format
        ) { buffer, _ in
            request.append(buffer)
        }
    }

    /// Runs outside `@MainActor` so Speech framework callbacks extract plain `String`/`Bool` before hopping.
    private nonisolated static func startRecognitionTask(
        recognizer: SFSpeechRecognizer,
        request: SFSpeechAudioBufferRecognitionRequest,
        onTranscript: @escaping @Sendable (String, Bool) -> Void,
        onFailure: @escaping @Sendable () -> Void
    ) -> SFSpeechRecognitionTask {
        recognizer.recognitionTask(with: request) { result, error in
            if let result {
                onTranscript(result.bestTranscription.formattedString, result.isFinal)
            } else if error != nil {
                onFailure()
            }
        }
    }

    private static func defaultOutputDirectory() -> URL {
        FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never touches real microphone hardware, `SFSpeechRecognizer`, TCC prompts, or disk.
@MainActor
public final class RecordingVoiceNoteDriver: VoiceNoteDriver {
    public var simulatedAvailability: VoiceNoteAvailability = .ready
    public var simulatedStartSucceeds: Bool = true
    public var simulatedExportURL: URL? = URL(fileURLWithPath: "/tmp/flash-voice-note-test.md")
    public var simulatedMicrophoneName: String = "MacBook Pro Studio Microphone"

    public private(set) var isShown: Bool = false
    public private(set) var isListeningActive: Bool = false
    public private(set) var availabilityChecks: Int = 0
    public private(set) var startListeningCalls: Int = 0
    public private(set) var stopListeningCalls: Int = 0
    public private(set) var openSettingsCalls: Int = 0
    public private(set) var copiedTexts: [String] = []
    public private(set) var exportedMarkdowns: [String] = []
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var lastSnapshot: VoiceNoteSnapshot?

    public var onToggleListening: (@MainActor () -> Void)?
    public var onCopyText: (@MainActor () -> Void)?
    public var onSaveNote: (@MainActor () -> Void)?
    public var onExportMarkdown: (@MainActor () -> Void)?
    public var onClearTranscript: (@MainActor () -> Void)?
    public var onCopyNote: (@MainActor (UUID) -> Void)?
    public var onDeleteNote: (@MainActor (UUID) -> Void)?
    public var onClearAllNotes: (@MainActor () -> Void)?
    public var onOpenPermissions: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var onPartialResult: (@MainActor (String) -> Void)?
    public var onFinalResult: (@MainActor (String) -> Void)?
    public var onSessionError: (@MainActor (String) -> Void)?

    public init() {}

    public func checkAvailabilityAndPermissions(completion: @escaping @MainActor (VoiceNoteAvailability) -> Void) {
        availabilityChecks += 1
        completion(simulatedAvailability)
    }

    public func startListening() -> Bool {
        startListeningCalls += 1
        guard simulatedStartSucceeds else {
            isListeningActive = false
            return false
        }
        isListeningActive = true
        return true
    }

    public func stopListening() {
        stopListeningCalls += 1
        isListeningActive = false
    }

    public func openPrivacySettings() {
        openSettingsCalls += 1
    }

    public func copyToClipboard(_ text: String) {
        copiedTexts.append(text)
    }

    public func exportMarkdown(_ markdown: String) -> URL? {
        exportedMarkdowns.append(markdown)
        return simulatedExportURL
    }

    public func simulatePartial(_ text: String) {
        guard isListeningActive else { return }
        onPartialResult?(text)
    }

    public func simulateFinal(_ text: String) {
        guard isListeningActive else { return }
        onFinalResult?(text)
    }

    public func simulateError(_ message: String) {
        isListeningActive = false
        onSessionError?(message)
    }

    public func showOrUpdate(snapshot: VoiceNoteSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hideOverlay() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        stopListening()
        isShown = false
        tearDownCount += 1
    }
}

import CoreAudio
import CryptoKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// One output device with a settable main volume and mute.
private final class DuckAudioOutput: AudioOutput, @unchecked Sendable {
    var level: Float32 = 0.8
    var muted = false
    var volumeSettable = true
    var writes: [Float32] = []

    func defaultOutputDevice() -> AudioObjectID? { 42 }
    func isVolumeSettable(device: AudioObjectID, element: AudioObjectPropertyElement) -> Bool { volumeSettable }
    func volume(device: AudioObjectID, element: AudioObjectPropertyElement) -> Float32? { level }
    func setVolume(_ value: Float32, device: AudioObjectID, element: AudioObjectPropertyElement) -> OSStatus {
        level = value
        writes.append(value)
        return noErr
    }
    func preferredStereoChannels(device: AudioObjectID) -> (AudioObjectPropertyElement, AudioObjectPropertyElement)? {
        nil
    }
    func isMuteSettable(device: AudioObjectID) -> Bool { true }
    func isMuted(device: AudioObjectID) -> Bool? { muted }
    func setMuted(_ muted: Bool, device: AudioObjectID) -> OSStatus {
        self.muted = muted
        return noErr
    }
}

@MainActor
private final class FakePill: DictationPillHosting {
    let model = DictationPillModel()
    private(set) var isShown = false
    private(set) var presents = 0

    func present() {
        isShown = true
        presents += 1
    }

    func dismiss() {
        isShown = false
    }
}

private struct FakeDownloader: WhisperDownloading {
    let file: URL

    func download(_ url: URL) async throws -> URL {
        let copy = FileManager.default.temporaryDirectory.appending(path: "flash-test-\(UUID().uuidString)")
        try FileManager.default.copyItem(at: file, to: copy)
        return copy
    }
}

@MainActor
private final class FakeEscapeMonitor: DictationEscapeMonitoring {
    private(set) var starts = 0
    private(set) var stops = 0
    private(set) var isRunning = false
    private var handler: (@MainActor () -> Void)?

    func start(onEscape: @escaping @MainActor () -> Void) {
        starts += 1
        isRunning = true
        handler = onEscape
    }

    func stop() {
        stops += 1
        isRunning = false
        handler = nil
    }

    func fireEscape() {
        handler?()
    }
}

@MainActor
private final class RecordingLiveTyper: LiveDictationTyping {
    struct Edit: Equatable {
        let eraseCount: Int
        let insertText: String
    }

    var canPostEvents = true
    var isSecureEventInputEnabled = false
    var isSecureTextFieldFocused = false
    var frontApp: (pid: pid_t, bundleID: String?)? = (pid: 500, bundleID: "com.apple.TextEdit")
    var ownProcess: (pid: pid_t, bundleID: String?) = (pid: 100, bundleID: "com.flash.launcher")
    var appsByBundleID: [String: pid_t] = ["com.apple.TextEdit": 500, "com.apple.mail": 600]
    private(set) var activatedBundles: [String] = []
    private(set) var edits: [Edit] = []
    private(set) var buffer = ""
    private(set) var monitorActive = false
    private var onForeignKeyDown: (@MainActor (UInt32) -> Void)?

    func probeSecureTextField(pid: pid_t, done: @escaping @MainActor (Bool) -> Void) {
        done(isSecureTextFieldFocused)
    }

    func frontmostApplication() -> (pid: pid_t, bundleID: String?)? {
        frontApp
    }

    func activateApplication(bundleID: String) -> pid_t? {
        activatedBundles.append(bundleID)
        guard let pid = appsByBundleID[bundleID] else { return nil }
        frontApp = (pid: pid, bundleID: bundleID)
        return pid
    }

    func applyEdit(eraseCount: Int, insertText: String) {
        edits.append(Edit(eraseCount: eraseCount, insertText: insertText))
        if eraseCount > 0 {
            let remove = min(eraseCount, buffer.count)
            buffer.removeLast(remove)
        }
        buffer.append(insertText)
    }

    func startForeignKeyMonitor(_ onForeignKeyDown: @escaping @MainActor (UInt32) -> Void) -> AnyObject? {
        monitorActive = true
        self.onForeignKeyDown = onForeignKeyDown
        return NSObject()
    }

    func stopForeignKeyMonitor(_ token: AnyObject) {
        monitorActive = false
        onForeignKeyDown = nil
    }

    func simulateForeignKeyDown(keyCode: UInt32 = 0) {
        onForeignKeyDown?(keyCode)
    }
}

@MainActor
private struct DictationFixture {
    let core: CoreClient
    let engine = RecordingDictationEngine()
    let output = DuckAudioOutput()
    let pill = FakePill()
    let inserter = RecordingDictationInserter()
    let timers = ManualTimers()
    let scheduler = ManualScheduler()
    let typer = RecordingLiveTyper()
    let liveStreamer: LiveDictationStreamer?
    let clock = Clock()
    let statuses = Lines()
    let dictation: DictationController

    final class Clock { var ms: Int64 = 1_000 }
    final class Lines { var all: [String] = [] }

    init(core: CoreClient = FakeCore(), withLiveStreamer: Bool = false) {
        self.core = core
        let engine = self.engine
        let clock = self.clock
        let streamer = withLiveStreamer ? LiveDictationStreamer(typer: typer, scheduler: scheduler) : nil
        self.liveStreamer = streamer
        dictation = DictationController(
            core: core, engineFor: { _ in engine },
            ducker: DictationAudioDucker(volume: AudioVolumeController(output: output)), pill: pill,
            inserter: inserter, timers: timers, log: RecordingLogSink(), liveStreamer: streamer,
            now: { clock.ms })
        let lines = statuses
        dictation.onStatus = { lines.all.append($0) }
    }
}

@MainActor
@Suite struct DictationTests {
    // MARK: Trigger rules

    @Test func toggleStartsAndStopsOnEachPress() {
        var trigger = DictationTrigger(mode: .toggle)
        #expect(trigger.press(atMs: 0) == .start)
        #expect(trigger.release(atMs: 10) == .none)
        #expect(trigger.press(atMs: 500) == .stop)
        #expect(trigger.phase == .idle)
    }

    @Test func holdStopsOnReleaseAndIgnoresAutoRepeat() {
        var trigger = DictationTrigger(mode: .hold)
        #expect(trigger.press(atMs: 0) == .start)
        #expect(trigger.press(atMs: 30) == .none, "key repeat while held")
        #expect(trigger.release(atMs: 900) == .stop)
        #expect(trigger.release(atMs: 950) == .none)
    }

    @Test func doubleTapNeedsTwoPressesInsideTheWindow() {
        var trigger = DictationTrigger(mode: .doubleTap, doubleTapWindowMs: 400)
        #expect(trigger.press(atMs: 0) == .none)
        #expect(trigger.press(atMs: 900) == .none, "too slow: this press arms again")
        #expect(trigger.press(atMs: 1_200) == .start)
        #expect(trigger.press(atMs: 5_000) == .stop, "one press stops a running dictation")
        #expect(trigger.startDirectly() == .start)
        #expect(trigger.startDirectly() == .none)
    }

    // MARK: Ducking

    @Test func duckLowersAndRestoresTheExactLevel() {
        let output = DuckAudioOutput()
        let ducker = DictationAudioDucker(volume: AudioVolumeController(output: output))
        ducker.begin(.duck)
        #expect(abs(output.level - 0.8 * DictationMetrics.duckFactor) < 0.0001)
        ducker.restore()
        #expect(output.level == 0.8)
        #expect(!output.muted)
        ducker.restore()
        #expect(output.writes.count == 2, "a second restore does nothing")
    }

    @Test func muteRestoresUnmutedAndLeavesAnAlreadyMutedMacAlone() {
        let output = DuckAudioOutput()
        let ducker = DictationAudioDucker(volume: AudioVolumeController(output: output))
        ducker.begin(.mute)
        #expect(output.muted)
        ducker.restore()
        #expect(!output.muted)

        output.muted = true
        ducker.begin(.mute)
        ducker.begin(.duck)
        #expect(!ducker.isHolding)
        ducker.restore()
        #expect(output.muted, "the user's own mute stays")
        #expect(output.writes.isEmpty)
    }

    @Test func offAndUnsettableOutputsChangeNothing() {
        let output = DuckAudioOutput()
        output.volumeSettable = false
        let ducker = DictationAudioDucker(volume: AudioVolumeController(output: output))
        ducker.begin(.off)
        ducker.begin(.duck)
        #expect(!ducker.isHolding)
        ducker.restore()
        #expect(output.level == 0.8)
    }

    // MARK: Controller

    @Test func dictateFormatsInsertsRecordsHistoryAndRestoresSound() {
        let core = FakeCore()
        core.state.withLock {
            $0.dictationReplies["format_text"] = "{\"text\":\"Hello, team.\",\"style\":\"formal\"}"
            $0.settings["dictation.duck_audio"] = "\"duck\""
        }
        let f = DictationFixture(core: core)
        f.engine.transcript = .success("hello team")
        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.mail"), fromHotkey: false)
        #expect(f.dictation.phase == .listening)
        #expect(f.pill.isShown)
        #expect(f.pill.model.state.style == .formal, "the badge shows the target app's style before speech")
        #expect(f.output.level < 0.8, "ducked while listening")
        f.engine.emit(level: 0.9, partial: "hello")
        #expect(f.pill.model.state.partial == "hello")
        #expect((f.pill.model.levels.last ?? 0) > 0)

        f.clock.ms += 2_500
        f.dictation.stop()
        #expect(f.dictation.phase == .idle)
        #expect(!f.pill.isShown)
        #expect(f.output.level == 0.8)
        #expect(f.inserter.inserted.map(\.text) == ["Hello, team."])
        #expect(f.inserter.inserted.first?.bundleID == "com.apple.mail")
        let history = core.state.withLock { $0.dictationCommands.filter { FakeCore.op(of: $0) == "history_add" } }
        #expect(history.count == 1)
        #expect(history.first?.contains("\"duration_ms\":2500") == true)
        #expect(history.first?.contains("\"style\":\"formal\"") == true)
    }

    @Test func cancelDropsTheTextAndRestoresSound() {
        let f = DictationFixture()
        f.engine.transcript = .success("secret words")
        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.Notes"), fromHotkey: false)
        #expect(f.output.level < 0.8)
        f.pill.model.onCancel?()
        #expect(f.engine.cancels == 1)
        #expect(f.inserter.inserted.isEmpty)
        #expect(f.output.level == 0.8)
        #expect(!f.pill.isShown)
        #expect(f.statuses.all.last == "Dictation cancelled")
    }

    @Test func aRefusedStartNeverDucksAndSaysWhy() {
        let f = DictationFixture()
        f.engine.startError = .microphoneDenied
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: false)
        #expect(f.dictation.phase == .idle)
        #expect(f.output.writes.isEmpty)
        #expect(f.statuses.all.last == DictationEngineError.microphoneDenied.message)
        #expect(!f.pill.isShown)
    }

    /// Stop pressed while the permission prompt is still up: nothing is transcribed, and the
    /// microphone the late answer opened is closed again at once.
    @Test func stopWhileStartingNeverLeavesTheMicrophoneOpen() {
        let f = DictationFixture()
        f.engine.defersStart = true
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: false)
        #expect(f.dictation.phase == .starting)
        f.dictation.stop()
        #expect(f.dictation.phase == .idle)
        #expect(!f.pill.isShown)
        #expect(f.engine.finishes == 0)
        f.engine.completePendingStart()
        #expect(f.engine.cancels == 2)
        #expect(!f.engine.isListening)
        #expect(f.output.writes.isEmpty, "never ducked")
    }

    @Test func anEngineFailureMidwayRestoresSound() {
        let f = DictationFixture()
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: false)
        f.engine.onFailure?(.routeChanged)
        #expect(f.dictation.phase == .idle)
        #expect(f.output.level == 0.8)
        #expect(f.statuses.all.last == DictationEngineError.routeChanged.message)
    }

    @Test func holdModeStopsWhenTheKeyComesUp() {
        let core = FakeCore()
        core.state.withLock { $0.settings["dictation.hotkey_mode"] = "\"hold\"" }
        let f = DictationFixture(core: core)
        var held = true
        f.dictation.isTriggerHeld = { held }
        f.engine.transcript = .success("ok")
        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: true)
        #expect(f.timers.live.count == 1)
        f.timers.fire()
        #expect(f.dictation.phase == .listening)
        held = false
        f.timers.fire()
        #expect(f.dictation.phase == .idle)
        #expect(f.timers.live.isEmpty)
        #expect(f.inserter.inserted.count == 1)
    }

    @Test func doubleTapHotkeyArmsThenStarts() {
        let core = FakeCore()
        core.state.withLock { $0.settings["dictation.hotkey_mode"] = "\"double_tap\"" }
        let f = DictationFixture(core: core)
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: true)
        #expect(f.dictation.phase == .idle)
        #expect(f.statuses.all.last == "Press again to dictate")
        f.clock.ms += 200
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: true)
        #expect(f.dictation.phase == .listening)
        #expect(f.engine.starts == 1)
    }

    @Test func disabledDictationDoesNotOpenTheMicrophone() {
        let core = FakeCore()
        core.state.withLock { $0.settings["dictation.enabled"] = "false" }
        let f = DictationFixture(core: core)
        f.dictation.commandInvoked(.note, fromHotkey: false)
        #expect(f.engine.starts == 0)
        #expect(f.statuses.all.last?.hasPrefix("Dictation is off") == true)
    }

    @Test func silenceInsertsNothing() {
        let f = DictationFixture()
        f.engine.transcript = .success("   ")
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: false)
        f.dictation.stop()
        #expect(f.inserter.inserted.isEmpty)
        #expect(f.statuses.all.last == "Nothing was heard")
    }

    // MARK: Real core round trips

    @Test func vocabularyAndAppStylesRoundTripThroughTheRealCore() throws {
        let scratch = Scratch("dictation-style")
        let core = try realCore(scratch, box: SessionBox())
        let model = DictationSettingsModel(core: core)
        #expect(model.defaultVocabulary.count >= 50)
        model.vocabularyInput = "Flashlauncher"
        model.addTerm()
        model.styleBundleInput = "com.example.Chat"
        model.styleInput = .casual
        model.addStyleRule()
        #expect(model.errorText == nil)
        model.reload()
        #expect(model.vocabulary == ["Flashlauncher"])
        #expect(model.styleRules == [DictationStyleRule(bundleID: "com.example.Chat", style: .casual)])

        let f = DictationFixture(core: core)
        let casual = f.dictation.format("hello there", appID: "com.example.Chat")
        #expect(casual.parsedStyle == .casual)
        let formal = f.dictation.format("hello there", appID: "com.apple.mail")
        #expect(formal.parsedStyle == .formal)
        #expect(formal.text != "hello there", "formal styling capitalises and punctuates")
        #expect(f.dictation.vocabulary().first == "Flashlauncher", "custom terms lead the hints")

        model.setAutoStyling(false)
        #expect(f.dictation.format("hello there", appID: "com.apple.mail").parsedStyle == .raw)
        model.removeTerm("Flashlauncher")
        model.removeStyleRule("com.example.Chat")
        #expect(model.vocabulary.isEmpty && model.styleRules.isEmpty)
    }

    @Test func historyCrudThroughTheRealCore() throws {
        let scratch = Scratch("dictation-history")
        let core = try realCore(scratch, box: SessionBox())
        let f = DictationFixture(core: core)
        f.engine.transcript = .success("first note")
        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.dictation.stop()
        f.engine.transcript = .success("second note")
        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.dictation.stop()

        let model = DictationSettingsModel(core: core)
        #expect(model.history.count == 2)
        #expect(model.history.first?.appId == "com.apple.TextEdit")
        let first = try #require(model.history.first)
        model.delete(first)
        #expect(model.history.count == 1)
        model.reloadHistory()
        #expect(model.history.count == 1)
        model.clearHistory()
        model.reloadHistory()
        #expect(model.history.isEmpty)

        model.setKeepHistory(false)
        f.engine.transcript = .success("not kept")
        f.dictation.commandInvoked(.cursor(bundleID: nil), fromHotkey: false)
        f.dictation.stop()
        model.reloadHistory()
        #expect(model.history.isEmpty)
    }

    @Test func dictateToNoteAppendsToOneNote() throws {
        let scratch = Scratch("dictation-note")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), features: [.notes],
            randomKey: Array(repeating: 0x42, count: 32)
        ) { _ in }
        let f = DictationFixture(core: core)
        f.engine.transcript = .success("buy milk")
        f.dictation.commandInvoked(.note, fromHotkey: false)
        f.dictation.stop()
        f.engine.transcript = .success("call mom")
        f.dictation.commandInvoked(.note, fromHotkey: false)
        f.dictation.stop()
        let notes = try core.notesList().filter { $0.title == DictationController.noteTitle }
        #expect(notes.count == 1)
        #expect(notes.first?.body.contains("\n\n") == true)
        #expect(f.inserter.inserted.isEmpty)
        #expect(f.statuses.all.last == "Saved to Flash Notes")
    }

    // MARK: whisper.cpp

    @Test func wavHeaderIsSixteenKilohertzMonoPCM() {
        let pcm = Data(repeating: 0, count: 320)
        let wav = WAVFile.data(pcm16: pcm, sampleRate: 16_000)
        #expect(wav.count == 44 + 320)
        #expect(String(decoding: wav.prefix(4), as: UTF8.self) == "RIFF")
        let rate = wav.subdata(in: 24..<28).withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) }
        #expect(UInt32(littleEndian: rate) == 16_000)
        let channels = wav.subdata(in: 22..<24).withUnsafeBytes { $0.loadUnaligned(as: UInt16.self) }
        #expect(UInt16(littleEndian: channels) == 1)
    }

    @Test func whisperArgumentsAskForPlainTextWithTheVocabularyPrompt() {
        let args = WhisperLocalDictationEngine.arguments(
            model: URL(fileURLWithPath: "/m/ggml-base.bin"), wav: URL(fileURLWithPath: "/t/a.wav"),
            outputBase: URL(fileURLWithPath: "/t/a"), language: "auto", vocabulary: ["Kubernetes", "SwiftUI"])
        #expect(args.starts(with: ["-m", "/m/ggml-base.bin", "-f", "/t/a.wav"]))
        #expect(args.contains("-otxt") && args.contains("-nt") && args.contains("-np"))
        #expect(args.suffix(2) == ["--prompt", "Kubernetes, SwiftUI"])
        let bare = WhisperLocalDictationEngine.arguments(
            model: URL(fileURLWithPath: "/m"), wav: URL(fileURLWithPath: "/w"), outputBase: URL(fileURLWithPath: "/o"),
            language: "en", vocabulary: [])
        #expect(!bare.contains("--prompt"))
    }

    @Test func modelsAreCheckedDeletedAndFoundOnlyUnderTheirRoot() async throws {
        let scratch = Scratch("whisper-models")
        let root = scratch.url.appending(path: "models/whisper")
        let junk = scratch.url.appending(path: "junk.bin")
        try Data("not a model".utf8).write(to: junk)
        let fakeBinary = scratch.url.appending(path: "whisper-cli")
        try Data("#!/bin/sh\n".utf8).write(to: fakeBinary)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: fakeBinary.path)
        let models = WhisperModelManager(
            root: root, downloader: FakeDownloader(file: junk),
            binaryCandidates: [scratch.url.appending(path: "none"), fakeBinary])
        #expect(models.binaryURL() == fakeBinary)
        #expect(models.installed.isEmpty)

        let failure = await models.download(.tiny)
        #expect(failure?.message.contains("checksum") == true, "a file with the wrong SHA-1 is refused")
        #expect(!models.isInstalled(.tiny))

        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try Data("x".utf8).write(to: models.modelURL(.base))
        #expect(models.installed == [.base])
        try models.delete(.base)
        #expect(models.installed.isEmpty)
        let expected = Insecure.SHA1.hash(data: Data("not a model".utf8)).map { String(format: "%02x", $0) }.joined()
        #expect(WhisperModelManager.sha1Hex(of: junk) == expected)
    }

    @Test func whisperEngineExplainsWhatIsMissingBeforeOpeningTheMicrophone() {
        let scratch = Scratch("whisper-missing")
        let models = WhisperModelManager(root: scratch.url, binaryCandidates: [scratch.url.appending(path: "none")])
        let engine = WhisperLocalDictationEngine(models: models) { .base }
        var error: DictationEngineError?
        engine.start(vocabulary: []) { error = $0 }
        #expect(error?.message.contains("whisper-cli is not installed") == true)
    }

    @Test func modelFilesAndChecksumsMatchTheWhisperModelList() {
        #expect(WhisperModelSize.tiny.fileName == "ggml-tiny.en.bin")
        #expect(WhisperModelSize.base.sha1 == "465707469ff3a37a2b9b8d8f89f2f99de7299dac")
        #expect(WhisperModelSize.small.downloadURL.absoluteString.hasSuffix("/resolve/main/ggml-small.bin"))
    }

    @Test func levelMapsRmsIntoTheUnitRange() {
        #expect(DictationLevel.normalized(rms: 0) == 0)
        #expect(DictationLevel.normalized(rms: 10) == 1)
        let quiet = DictationLevel.normalized(rms: 0.01)
        #expect(quiet > 0.1 && quiet < 1, "the square root lifts quiet speech")
    }

    @Test func dictationLocaleAndEngineSettingsWorkEndToEnd() throws {
        #expect(DictationLocaleCapabilities.shortLanguageBadge(for: "tr-TR") == "TR")
        #expect(DictationLocaleCapabilities.shortLanguageBadge(for: "en-US") == "EN")
        #expect(DictationLocaleCapabilities.whisperLanguageCode(for: "tr-TR") == "tr")
        #expect(DictationLocaleCapabilities.whisperLanguageCode(for: "auto") == "auto")
        #expect(DictationEngineKind(rawValue: "apple_speech") == .appleSpeech)
        #expect(DictationEngineKind(rawValue: "apple_on_device") == .appleOnDevice)
        #expect(DictationEngineKind(rawValue: "whisper_local") == .whisperLocal)

        let scratch = Scratch("dictation-locale-settings")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), features: [],
            randomKey: Array(repeating: 0x31, count: 32)
        ) { _ in }
        let model = DictationSettingsModel(core: core)
        defer { model.detach() }
        model.setLanguage("tr-TR")
        model.setEngine(.appleOnDevice)
        #expect(model.language == "tr-TR")
        #expect(model.engine == .appleOnDevice)
        model.reload()
        #expect(model.language == "tr-TR")
        #expect(model.engine == .appleOnDevice)
    }

    @Test func cursorPasteFailureFallsBackToClipboardAndReportsNotice() {
        let f = DictationFixture()
        f.inserter.allowsPaste = false
        var copied: [String] = []
        f.dictation.onClipboardFallback = { copied.append($0) }
        f.engine.transcript = .success("hello from fallback")

        f.dictation.commandInvoked(.cursor(bundleID: "com.example.target"), fromHotkey: false)
        f.dictation.stop()

        #expect(f.inserter.inserted.isEmpty)
        #expect(copied == ["hello from fallback"])
        #expect(f.statuses.all.last?.contains("Copied dictation") == true)
        #expect(f.statuses.all.last?.contains("Accessibility") == true)
    }

    @Test func overlayPanelMountsSwiftUIContentOnlyWhilePresented() {
        let model = DictationPillModel()
        let panel = DictationOverlayPanel(model: model, ordersOnScreen: false) {
            NSRect(x: 0, y: 0, width: 1440, height: 900)
        }
        #expect(!panel.isShown)
        #expect(!panel.hasMountedContent)

        panel.present()
        #expect(panel.isShown)
        #expect(panel.hasMountedContent)
        #expect(panel.hostingViewAcceptsFirstMouse)
        #expect(!panel.isMovableByWindowBackground)

        panel.dismiss()
        #expect(!panel.isShown)
        #expect(!panel.hasMountedContent)
    }

    @Test func overlayPanelInstallsAndRemovesEscapeMonitorAcrossSession() {
        let model = DictationPillModel()
        var cancelled = 0
        model.onCancel = { cancelled += 1 }
        let escape = FakeEscapeMonitor()
        let panel = DictationOverlayPanel(model: model, ordersOnScreen: false, escapeMonitor: escape) {
            NSRect(x: 0, y: 0, width: 1440, height: 900)
        }
        #expect(!escape.isRunning)

        panel.present()
        #expect(escape.isRunning)
        #expect(escape.starts == 1)
        escape.fireEscape()
        #expect(cancelled == 1)

        panel.dismiss()
        #expect(!escape.isRunning)
        #expect(escape.stops >= 1)
    }

    // MARK: Live streaming dictation

    @Test func liveDictationDiffHandlesUnicodeGraphemesAndTurkishDiacritics() {
        #expect(LiveDictationDiff.compute(from: "", to: "") == LiveDictationDiff(eraseCount: 0, insertText: ""))
        #expect(LiveDictationDiff.compute(from: "hello", to: "hello").isEmpty)
        #expect(
            LiveDictationDiff.compute(from: "", to: "hello")
                == LiveDictationDiff(eraseCount: 0, insertText: "hello"))
        #expect(
            LiveDictationDiff.compute(from: "hello", to: "hello world")
                == LiveDictationDiff(eraseCount: 0, insertText: " world"))
        #expect(
            LiveDictationDiff.compute(from: "hello wold", to: "hello world")
                == LiveDictationDiff(eraseCount: 2, insertText: "rld"))
        #expect(
            LiveDictationDiff.compute(from: "hello", to: "")
                == LiveDictationDiff(eraseCount: 5, insertText: ""))
        #expect(
            LiveDictationDiff.compute(from: "merhaba dunya", to: "merhaba d\u{00FC}nya")
                == LiveDictationDiff(eraseCount: 4, insertText: "\u{00FC}nya"))
        #expect(
            LiveDictationDiff.compute(from: "istanbul", to: "\u{0130}stanbul")
                == LiveDictationDiff(eraseCount: 8, insertText: "\u{0130}stanbul"))
        #expect(
            LiveDictationDiff.compute(from: "merhaba du\u{0308}nya", to: "merhaba d\u{00FC}nya").isEmpty,
            "canonically equivalent NFD and NFC Turkish graphemes produce a no-op diff")
        let turkishBefore = "\u{00E7}\u{011F}\u{0131}\u{0130}\u{00F6}\u{015F}u"
        let turkishAfter = "\u{00E7}\u{011F}\u{0131}\u{0130}\u{00F6}\u{015F}\u{00FC}"
        #expect(
            LiveDictationDiff.compute(from: turkishBefore, to: turkishAfter)
                == LiveDictationDiff(eraseCount: 1, insertText: "\u{00FC}"))
    }

    @Test func liveStreamingTypesIncrementallyAndAppliesOnlyMinimalFinalDiffWithZeroDuplication() {
        let core = FakeCore()
        let counter = FormatCallCounter()
        core.state.withLock {
            $0.dictationFormatHandler = { command in
                let text = FixCommand.text(of: command)
                let out: String
                if text.isEmpty {
                    out = text
                } else {
                    out = counter.next() == 4 ? "Hello world." : text
                }
                return FixCommand.formatReply(out)
            }
        }
        let f = DictationFixture(core: core, withLiveStreamer: true)
        f.engine.transcript = .success("Hello world")

        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        #expect(f.typer.monitorActive)

        // Sub-word partials coalesce during the 75 ms debounce window.
        f.engine.emit(level: 0.4, partial: "Hel")
        f.engine.emit(level: 0.5, partial: "Hello")
        #expect(f.typer.edits.isEmpty, "sub-word partials wait for debounce")

        f.scheduler.advance(by: DictationMetrics.liveDebounceInterval)
        #expect(f.typer.buffer == "Hello")
        #expect(f.typer.edits == [.init(eraseCount: 0, insertText: "Hello")])

        // Crossing a word boundary flushes immediately without waiting for debounce.
        f.engine.emit(level: 0.6, partial: "Hello world")
        #expect(f.typer.buffer == "Hello world")
        #expect(f.typer.edits.last == .init(eraseCount: 0, insertText: " world"))

        // Stopping formats to "Hello world." and emits ONLY the trailing "." with zero batch paste.
        f.dictation.stop()
        #expect(f.typer.buffer == "Hello world.")
        #expect(f.typer.edits.last == .init(eraseCount: 0, insertText: "."))
        #expect(f.inserter.inserted.isEmpty, "zero duplicate batch paste after live streaming")
        #expect(!f.typer.monitorActive)
        let history = core.state.withLock { $0.dictationCommands.filter { FakeCore.op(of: $0) == "history_add" } }
        #expect(history.count == 1)
    }

    @Test func liveStreamingDisabledUsesBatchPasteOnlyOnStop() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings["dictation.live_typing"] = "false"
        }
        let f = DictationFixture(core: core, withLiveStreamer: true)
        f.engine.transcript = .success("batch only text")

        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.engine.emit(level: 0.5, partial: "batch only ")
        f.scheduler.advance(by: .milliseconds(200))
        #expect(f.typer.edits.isEmpty)
        #expect(!f.typer.monitorActive)

        f.dictation.stop()
        #expect(f.typer.edits.isEmpty)
        #expect(f.inserter.inserted.map(\.text) == ["batch only text"])
    }

    @Test func whisperLocalNeverLiveStreamsAndBatchPastesOnStop() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings["dictation.engine"] = "\"whisper_local\""
            $0.settings["dictation.live_typing"] = "true"
        }
        let f = DictationFixture(core: core, withLiveStreamer: true)
        f.engine.transcript = .success("whisper batch transcript")

        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.engine.emit(level: 0.5, partial: "whisper ")
        f.scheduler.advance(by: .milliseconds(200))
        #expect(f.typer.edits.isEmpty)
        #expect(!f.typer.monitorActive)

        f.dictation.stop()
        #expect(f.typer.edits.isEmpty)
        #expect(f.inserter.inserted.map(\.text) == ["whisper batch transcript"])
    }

    @Test func focusPIDChangeMidSessionDetachesWithoutBackspacingNewApp() {
        let core = FakeCore()
        core.state.withLock {
            $0.dictationFormatHandler = { command in
                let text = FixCommand.text(of: command)
                let out = text == "merhaba dunya" ? "Merhaba d\u{00FC}nya." : text
                return FixCommand.formatReply(out)
            }
        }
        let f = DictationFixture(core: core, withLiveStreamer: true)
        var copied: [String] = []
        f.dictation.onClipboardFallback = { copied.append($0) }
        f.engine.transcript = .success("merhaba dunya")

        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.engine.emit(level: 0.5, partial: "merhaba ")
        #expect(f.typer.buffer == "merhaba ")
        let editCountBeforeSwitch = f.typer.edits.count

        // User switches to another application mid-session.
        f.typer.frontApp = (pid: 999, bundleID: "com.apple.Safari")
        f.engine.emit(level: 0.5, partial: "merhaba d\u{00FC}nya")
        f.scheduler.advance(by: .milliseconds(200))
        #expect(f.typer.edits.count == editCountBeforeSwitch, "no backspaces or typing into the newly focused app")
        #expect(f.liveStreamer?.isDetached == true)

        f.dictation.stop()
        #expect(f.typer.edits.count == editCountBeforeSwitch, "stop must not backspace or type into the new app")
        #expect(f.inserter.inserted.isEmpty)
        #expect(copied == ["Merhaba d\u{00FC}nya."])
    }

    @Test func foreignUserKeyDownDetachesLiveStreamingCleanly() {
        let f = DictationFixture(withLiveStreamer: true)
        f.engine.transcript = .success("hello world")

        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.engine.emit(level: 0.5, partial: "hello ")
        #expect(f.typer.buffer == "hello ")
        let editCountBeforeUserKey = f.typer.edits.count

        f.typer.simulateForeignKeyDown()
        #expect(f.liveStreamer?.isDetached == true)
        #expect(!f.typer.monitorActive)

        f.engine.emit(level: 0.5, partial: "hello there")
        f.scheduler.advance(by: .milliseconds(200))
        f.dictation.stop()
        #expect(f.typer.edits.count == editCountBeforeUserKey, "never overwrites manual user typing")
        #expect(f.inserter.inserted.isEmpty)
    }

    @Test func noteTargetNeverInjectsLiveKeystrokes() throws {
        let scratch = Scratch("dictation-live-note")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), features: [.notes],
            randomKey: Array(repeating: 0x43, count: 32)
        ) { _ in }
        let f = DictationFixture(core: core, withLiveStreamer: true)
        f.engine.transcript = .success("note body text")

        f.dictation.commandInvoked(.note, fromHotkey: false)
        f.engine.emit(level: 0.5, partial: "note body ")
        f.scheduler.advance(by: .milliseconds(200))
        #expect(f.typer.edits.isEmpty)
        #expect(!f.typer.monitorActive)

        f.dictation.stop()
        #expect(f.typer.edits.isEmpty)
        #expect(f.inserter.inserted.isEmpty)
        #expect(f.statuses.all.last == "Saved to Flash Notes")
    }

    @Test func accessibilityDeniedFallsBackToClipboardWithoutLiveTyping() {
        let f = DictationFixture(withLiveStreamer: true)
        f.typer.canPostEvents = false
        f.inserter.allowsPaste = false
        var copied: [String] = []
        f.dictation.onClipboardFallback = { copied.append($0) }
        f.engine.transcript = .success("no accessibility text")

        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        f.engine.emit(level: 0.5, partial: "no accessibility ")
        f.scheduler.advance(by: .milliseconds(200))
        #expect(f.typer.edits.isEmpty)

        f.dictation.stop()
        #expect(f.typer.edits.isEmpty)
        #expect(f.inserter.inserted.isEmpty)
        #expect(copied == ["no accessibility text"])
        #expect(f.statuses.all.last?.contains("Accessibility") == true)
    }

    @Test func secureInputBlocksLiveStreamingAndFlashFrontmostActivatesTargetBeforeEmitting() {
        // 1) Secure text field blocks live emission.
        let secureFixture = DictationFixture(withLiveStreamer: true)
        secureFixture.typer.isSecureTextFieldFocused = true
        secureFixture.engine.transcript = .success("secret")
        secureFixture.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        secureFixture.engine.emit(level: 0.5, partial: "secret ")
        #expect(secureFixture.typer.edits.isEmpty)

        // 2) When Flash is frontmost at start, streamer activates target bundleID and waits pasteDelay.
        let f = DictationFixture(withLiveStreamer: true)
        f.typer.frontApp = f.typer.ownProcess
        f.engine.transcript = .success("hello from launcher")
        f.dictation.commandInvoked(.cursor(bundleID: "com.apple.mail"), fromHotkey: false)
        #expect(f.typer.activatedBundles == ["com.apple.mail"])

        f.engine.emit(level: 0.5, partial: "hello ")
        #expect(f.typer.edits.isEmpty, "waits pasteDelay before first live emit")

        f.scheduler.advance(by: DictationMetrics.pasteDelay)
        #expect(f.typer.buffer == "hello ")

        f.dictation.stop()
        #expect(f.typer.buffer == "hello from launcher")
        #expect(f.inserter.inserted.isEmpty)
    }

    @Test func liveTypingSettingDefaultsTrueAndRoundTripsThroughRealCore() throws {
        let scratch = Scratch("dictation-live-typing-setting")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), features: [],
            randomKey: Array(repeating: 0x35, count: 32)
        ) { _ in }
        let model = DictationSettingsModel(core: core)
        defer { model.detach() }
        #expect(model.liveTyping == true)

        model.setLiveTyping(false)
        #expect(model.liveTyping == false)
        model.reload()
        #expect(model.liveTyping == false)

        model.setLiveTyping(true)
        model.reload()
        #expect(model.liveTyping == true)
    }

    @Test func smartSettingsAndReplacementsRoundTripThroughRealCore() throws {
        let scratch = Scratch("dictation-smart-settings")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), features: [],
            randomKey: Array(repeating: 0x36, count: 32)
        ) { _ in }
        let model = DictationSettingsModel(core: core)
        defer { model.detach() }
        #expect(model.phoneticCorrection == true)
        #expect(model.autoContext == true)
        #expect(model.aiCleanupMode == .auto)
        #expect(model.autoDownloadTurbo == true)
        #expect(model.replacements.isEmpty)

        model.setPhoneticCorrection(false)
        model.setAutoContext(false)
        model.setAICleanupMode(.flashAI)
        model.setAutoDownloadTurbo(false)
        model.setEngine(.hybridWhisper)
        model.setWhisperModel(.small)
        model.addReplacementRule(heard: "kaneo", replacement: "Kaneo")
        model.reload()

        #expect(model.phoneticCorrection == false)
        #expect(model.autoContext == false)
        #expect(model.aiCleanupMode == .flashAI)
        #expect(model.autoDownloadTurbo == false)
        #expect(model.engine == .hybridWhisper)
        #expect(model.whisperModel == .small)
        #expect(model.replacements == [DictationReplacementRule(heard: "kaneo", replacement: "Kaneo")])

        model.removeReplacement("kaneo")
        model.reload()
        #expect(model.replacements.isEmpty)
    }

    @Test func legacyTurboModelSettingFallsBackToBase() {
        let core = FakeCore()
        core.state.withLock { $0.settings["dictation.whisper_model"] = "\"turbo\"" }
        let model = DictationSettingsModel(core: core)
        model.reload()
        #expect(model.whisperModel == .base)
        #expect(WhisperModelSize(rawValue: "turbo") == nil)
        #expect(WhisperModelSize.allCases == [.tiny, .base, .small])
    }

    @Test func whisperPromptOverrideAndBaseFastFlags() {
        #expect(WhisperModelSize.base.fileName == "ggml-base.bin")
        #expect(WhisperModelSize.base.sha1 == "465707469ff3a37a2b9b8d8f89f2f99de7299dac")
        let args = WhisperLocalDictationEngine.arguments(
            model: URL(fileURLWithPath: "/tmp/model.bin"),
            wav: URL(fileURLWithPath: "/tmp/audio.wav"),
            outputBase: URL(fileURLWithPath: "/tmp/out"),
            language: "tr",
            vocabulary: ["Fallback"],
            promptOverride: "Türkçe ve İngilizce yazılım terimleri: Nginx, cache",
            durationSeconds: 9.78)
        guard let promptIdx = args.firstIndex(of: "--prompt") else {
            Issue.record("missing --prompt argument")
            return
        }
        #expect(args[promptIdx + 1] == "Türkçe ve İngilizce yazılım terimleri: Nginx, cache")
        #expect(args.contains("-bs") && args.contains("-bo") && args.contains("-fa"))
        #expect(args[args.firstIndex(of: "-l")! + 1] == "tr")
        #expect(args[args.firstIndex(of: "-ac")! + 1] == "576")
        let long = WhisperLocalDictationEngine.arguments(
            model: URL(fileURLWithPath: "/tmp/model.bin"), wav: URL(fileURLWithPath: "/tmp/a.wav"),
            outputBase: URL(fileURLWithPath: "/tmp/o"), language: "en", vocabulary: [],
            durationSeconds: 25.0)
        #expect(!long.contains("-ac"), "clips >= 25 s use the full audio context")
    }

    @Test func cleanupServiceRefinesFinalTextAndCancelDiscardsLateDelivery() async throws {
        let scratch = Scratch("dictation-cleanup-race")
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), features: [],
            randomKey: Array(repeating: 0x37, count: 32)
        ) { _ in }
        let fakeCleanup = ScriptedCleanupService()
        let engine = RecordingDictationEngine()
        engine.transcript = .success("lazer bir tarafında enciniks keşi temizlenmiyor")
        let ducker = DictationAudioDucker(volume: AudioVolumeController(output: DuckAudioOutput()))
        let pill = FakePill()
        let inserter = RecordingDictationInserter()
        let controller = DictationController(
            core: core, engineFor: { _ in engine }, ducker: ducker, pill: pill, inserter: inserter,
            timers: ManualTimers(), log: RecordingLogSink(), cleanupService: fakeCleanup)
        controller.contextHarvester = { _, _ in ["Valkey"] }

        // 1) Normal Tier 2 refinement delivers cleaned text.
        fakeCleanup.nextResult = DictationFormatted(
            text: "Layer 1 tarafında Nginx cache'i temizlenmiyor", style: "code")
        controller.commandInvoked(.cursor(bundleID: "com.microsoft.vscode"), fromHotkey: false)
        controller.stop()
        try await Task.sleep(for: .milliseconds(30))
        #expect(inserter.inserted.count == 1)
        #expect(inserter.inserted[0].text == "Layer 1 tarafında Nginx cache'i temizlenmiyor")

        // 2) Cancel during pending cleanup discards late result cleanly.
        fakeCleanup.holdContinuation = true
        controller.commandInvoked(.cursor(bundleID: "com.microsoft.vscode"), fromHotkey: false)
        controller.stop()
        try await Task.sleep(for: .milliseconds(20))
        controller.cancel()
        fakeCleanup.releaseHeld(DictationFormatted(text: "STALE RESULT", style: "code"))
        try await Task.sleep(for: .milliseconds(30))
        #expect(inserter.inserted.count == 1)
        #expect(!controller.isActive)
    }

    @Test func hybridModelResolutionPrefersConfiguredThenBase() throws {
        let scratch = Scratch("dictation-hybrid-model")
        try FileManager.default.createDirectory(at: scratch.url, withIntermediateDirectories: true)
        let manager = WhisperModelManager(root: scratch.url, binaryCandidates: [])
        let engine = HybridWhisperDictationEngine(
            models: manager, modelSize: { .small }, scheduler: ManualScheduler())
        #expect(engine.resolvedReadyModel() == nil)
        try Data("b".utf8).write(to: manager.modelURL(.base))
        #expect(engine.resolvedReadyModel() == .base, "Base is the recommended default")
        try Data("s".utf8).write(to: manager.modelURL(.small))
        #expect(engine.resolvedReadyModel() == .small, "configured installed model wins")
    }

    @Test func whisperServerUsesLoopbackAndSafeDynamicAudioContext() {
        #expect(WhisperServerManager.audioContextFrames(durationSeconds: 9.78) == 576)
        #expect(WhisperServerManager.audioContextFrames(durationSeconds: 0.5) == 128)
        #expect(WhisperServerManager.audioContextFrames(durationSeconds: 24.99) == 1344)
        #expect(WhisperServerManager.audioContextFrames(durationSeconds: 25.0) == nil)
        let args = WhisperServerManager.serverArguments(
            modelURL: URL(fileURLWithPath: "/m/ggml-base.bin"), port: 50555, threads: 4)
        #expect(args[args.firstIndex(of: "--host")! + 1] == "127.0.0.1")
        #expect(!args.contains("0.0.0.0"))
        #expect(args[args.firstIndex(of: "--port")! + 1] == "50555")
        #expect(args.contains("-bs") && args.contains("-bo") && args.contains("-fa"))
        #expect(WhisperServerManager.idleTimeout == .seconds(300))
        let candidates = WhisperServerManager.defaultBinaryCandidates(
            root: URL(fileURLWithPath: "/tmp/models/whisper"))
        #expect(candidates[0].path.hasSuffix("Contents/Helpers/whisper-server"))
        #expect(candidates.contains(URL(fileURLWithPath: "/tmp/models/whisper/whisper-server")))
        #expect(WhisperServerManager.loopbackPort() != nil)
    }

    @Test func liveTypingRunsTier1OnApplePartialsAndIgnoresHybridRawPartials() {
        let core = FakeCore()
        core.state.withLock {
            $0.dictationReplies["format_text"] = "{\"text\":\"Layer 1 cache\",\"style\":\"raw\"}"
        }
        let apple = DictationFixture(core: core, withLiveStreamer: true)
        apple.engine.transcript = .success("lazer bir")
        apple.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        apple.engine.emit(level: 0.5, partial: "lazer bir ")
        #expect(apple.typer.buffer == "Layer 1 cache", "Tier 1 runs before live typing")
        #expect(apple.pill.model.state.partial == "lazer bir ")
        apple.dictation.stop()

        core.state.withLock { $0.settings["dictation.engine"] = "\"hybrid_whisper\"" }
        let hybrid = DictationFixture(core: core, withLiveStreamer: true)
        hybrid.engine.transcript = .success("lazer bir")
        hybrid.dictation.commandInvoked(.cursor(bundleID: "com.apple.TextEdit"), fromHotkey: false)
        hybrid.engine.emit(level: 0.5, partial: "apple garbage ")
        #expect(hybrid.typer.edits.isEmpty, "raw Apple partials never type in Smart Hybrid")
        #expect(hybrid.pill.model.state.partial == "apple garbage ", "pill still shows live feedback")
        hybrid.engine.emitRefined("lazer bir")
        #expect(hybrid.typer.buffer == "Layer 1 cache", "pause-refined Whisper text streams live")
        #expect(hybrid.pill.model.state.partial == "Layer 1 cache")
        hybrid.dictation.stop()
    }

    @Test func hotkeyKeyCodeAndReturnResetPreserveLiveSession() {
        let f = DictationFixture(withLiveStreamer: true)
        f.engine.transcript = .success("hello world")
        f.dictation.commandInvoked(
            .cursor(bundleID: "com.apple.TextEdit"), fromHotkey: true, hotkeyKeyCode: 111)
        #expect(f.typer.monitorActive)
        f.engine.emit(level: 0.5, partial: "hello ")
        #expect(f.typer.buffer == "hello ")

        // F12 (111) is the dictation trigger key: never detach live streaming.
        f.typer.simulateForeignKeyDown(keyCode: 111)
        #expect(f.liveStreamer?.isDetached == false)
        #expect(f.typer.monitorActive)

        // Enter sends immediately without detaching and starts a fresh utterance buffer.
        f.typer.simulateForeignKeyDown(keyCode: 36)
        #expect(f.liveStreamer?.isDetached == false)
        #expect(f.engine.utteranceResets == 1)
        f.engine.emit(level: 0.5, partial: "next ")
        #expect(f.typer.edits.last == .init(eraseCount: 0, insertText: "next "))

        // Another ordinary foreign key still detaches as before.
        f.typer.simulateForeignKeyDown(keyCode: 0)
        #expect(f.liveStreamer?.isDetached == true)
        f.dictation.stop()
    }

    @Test @MainActor func whisperServerStartupTimeoutCoversColdMetalCompile() {
        #expect(DictationMetrics.whisperServerStartupTimeout >= .seconds(20))
        #expect(DictationMetrics.hybridPauseDelay == .milliseconds(550))
    }
}

private final class FormatCallCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0

    func next() -> Int {
        lock.withLock {
            count += 1
            return count
        }
    }
}

private enum FixCommand {
    static func text(of json: String) -> String {
        guard let data = json.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return "" }
        return object["text"] as? String ?? ""
    }

    static func formatReply(_ text: String, style: String = "raw") -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: ["text": text, "style": style]),
            let json = String(data: data, encoding: .utf8)
        else { return "{}" }
        return json
    }
}

@MainActor
private final class ScriptedCleanupService: DictationCleanupService {
    var nextResult: DictationFormatted?
    var holdContinuation = false
    private var pending: CheckedContinuation<DictationFormatted, Never>?

    func cleanup(
        tier1: DictationFormatted, rawText: String, appID: String,
        language: String, contextTerms: [String], mode: DictationAICleanupMode
    ) async -> DictationFormatted {
        _ = (rawText, appID, language, contextTerms, mode)
        if holdContinuation {
            holdContinuation = false
            return await withCheckedContinuation { cont in
                pending = cont
            }
        }
        return nextResult ?? tier1
    }

    func releaseHeld(_ formatted: DictationFormatted) {
        let cont = pending
        pending = nil
        cont?.resume(returning: formatted)
    }

    func availability(core: CoreClient, language: String) -> DictationCleanupAvailability {
        _ = (core, language)
        return DictationCleanupAvailability(
            onDeviceFoundationReady: true, onDeviceFoundationReason: "Ready",
            localAiAvailable: false, flashAiAvailable: false)
    }
}

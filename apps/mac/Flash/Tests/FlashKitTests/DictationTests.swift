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
private struct DictationFixture {
    let core: CoreClient
    let engine = RecordingDictationEngine()
    let output = DuckAudioOutput()
    let pill = FakePill()
    let inserter = RecordingDictationInserter()
    let timers = ManualTimers()
    let clock = Clock()
    let statuses = Lines()
    let dictation: DictationController

    final class Clock { var ms: Int64 = 1_000 }
    final class Lines { var all: [String] = [] }

    init(core: CoreClient = FakeCore()) {
        self.core = core
        let engine = self.engine
        let clock = self.clock
        dictation = DictationController(
            core: core, engineFor: { _ in engine },
            ducker: DictationAudioDucker(volume: AudioVolumeController(output: output)), pill: pill,
            inserter: inserter, timers: timers, log: RecordingLogSink(), now: { clock.ms })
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

        panel.dismiss()
        #expect(!panel.isShown)
        #expect(!panel.hasMountedContent)
    }
}

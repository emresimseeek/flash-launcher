import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite("Native Offline Read Aloud")
@MainActor
struct ReadAloudTests {
    @Test func emptyWhitespaceAndDecorOnlyTextAreRejectedWithoutShowingHUD() {
        let driver = RecordingReadAloudDriver()
        let hud = RecordingReadAloudHUD()
        var statuses: [String] = []

        let controller = ReadAloudController(driver: driver, hud: hud)
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.speak(text: nil))
        #expect(!controller.speak(text: "   \n\t  "))
        #expect(!controller.speak(text: "***###___>>>"))
        #expect(controller.state == .idle)
        #expect(!controller.isActive)
        #expect(controller.model.lastError == "Nothing to read")
        #expect(statuses.last == "Nothing to read")
        #expect(!hud.isShown)
        #expect(hud.showCount == 0)
        #expect(driver.speakCalls.isEmpty)
    }

    @Test func sanitizesMarkdownCodeBlocksURLsWhitespaceAndCapsLength() {
        let raw = """
            # Heading **Bold**
            Visit https://example.com/guide/page for details.
            ```swift
            let hidden = 42
            ```
            And   extra    whitespace.
            """
        let clean = ReadAloudModel.sanitizeForSpeech(raw)
        #expect(clean == "Heading Bold Visit link to example.com for details. code block And extra whitespace.")
        #expect(ReadAloudModel.countWords(clean) == 13)

        // Caps long input cleanly at or below maxCharacters on a word boundary.
        let repeated = Array(repeating: "alpha beta gamma", count: 1_500).joined(separator: " ")
        let capped = ReadAloudModel.sanitizeForSpeech(repeated)
        #expect(capped.count <= ReadAloudMetrics.maxCharacters)
        #expect(capped.count > ReadAloudMetrics.maxCharacters / 2)
        #expect(!capped.hasSuffix(" "))
    }

    @Test func speakPauseResumeStopLifecycleAndDelegateDidFinishCleanup() {
        let driver = RecordingReadAloudDriver()
        let hud = RecordingReadAloudHUD()
        var statuses: [String] = []
        var states: [ReadAloudState] = []

        let controller = ReadAloudController(driver: driver, hud: hud)
        controller.onStatus = { statuses.append($0) }
        controller.onStateChange = { states.append($0.state) }

        // Start speaking.
        #expect(controller.speak(text: "Hello world from Flash offline speech"))
        #expect(controller.state == .speaking)
        #expect(controller.isActive)
        #expect(hud.isShown)
        #expect(hud.showCount == 1)
        #expect(hud.lastSnapshot?.statusText == "Speaking \u{00B7} 1.0x \u{00B7} 6 words")
        #expect(hud.lastSnapshot?.rateLabel == "1.0x")
        #expect(driver.speakCalls.count == 1)
        #expect(driver.isSpeaking)

        // Pause via HUD button callback.
        hud.onTogglePause?()
        #expect(controller.state == .paused)
        #expect(controller.isActive)
        #expect(driver.isPaused)
        #expect(driver.pauseCount == 1)
        #expect(hud.lastSnapshot?.statusText == "Paused \u{00B7} 1.0x \u{00B7} 6 words")
        #expect(hud.lastSnapshot?.isPaused == true)

        // Resume via controller.
        #expect(controller.togglePause())
        #expect(controller.state == .speaking)
        #expect(driver.isSpeaking)
        #expect(driver.resumeCount == 1)
        #expect(hud.lastSnapshot?.statusText == "Speaking \u{00B7} 1.0x \u{00B7} 6 words")

        // Natural finish from AVSpeechSynthesizerDelegate automatically resets state and hides HUD.
        driver.simulateFinish()
        #expect(controller.state == .idle)
        #expect(!controller.isActive)
        #expect(!hud.isShown)
        #expect(hud.hideCount == 1)

        // Speak again, then stop via HUD stop callback.
        #expect(controller.speak(text: "Second utterance"))
        #expect(hud.isShown)
        hud.onStop?()
        #expect(controller.state == .idle)
        #expect(!hud.isShown)
        #expect(statuses.last == "Stopped reading")
        #expect(states.last == .idle)
    }

    @Test func driverFailureAndDelegateCancelHideHUDCleanly() {
        let driver = RecordingReadAloudDriver()
        let hud = RecordingReadAloudHUD()
        let controller = ReadAloudController(driver: driver, hud: hud)

        driver.shouldFailSpeak = true
        #expect(!controller.speak(text: "Will fail"))
        #expect(controller.state == .idle)
        #expect(controller.model.lastError == "Speech synthesis unavailable")
        #expect(!hud.isShown)

        driver.shouldFailSpeak = false
        #expect(controller.speak(text: "Will cancel"))
        #expect(hud.isShown)
        driver.simulateCancel()
        #expect(controller.state == .idle)
        #expect(!hud.isShown)
    }

    @Test func rateClampingFormattingCyclingAndActiveRespeak() {
        #expect(ReadAloudModel.clampRate(0.2) == 0.85)
        #expect(ReadAloudModel.clampRate(3.5) == 2.0)
        #expect(ReadAloudModel.clampRate(.nan) == 1.0)
        #expect(ReadAloudModel.formatRate(0.85) == "0.85x")
        #expect(ReadAloudModel.formatRate(1.0) == "1.0x")
        #expect(ReadAloudModel.formatRate(1.25) == "1.25x")
        #expect(ReadAloudModel.formatRate(1.5) == "1.5x")
        #expect(ReadAloudModel.formatRate(2.0) == "2.0x")

        let driver = RecordingReadAloudDriver()
        let hud = RecordingReadAloudHUD()
        let controller = ReadAloudController(driver: driver, hud: hud)

        #expect(controller.rate == 1.0)
        #expect(controller.speak(text: "Speed cycle test"))
        #expect(driver.speakCalls.last?.rate == 1.0)

        // Cycle through all presets via HUD button callback: 1.0 -> 1.25 -> 1.5 -> 2.0 -> 0.85 -> 1.0.
        let expectedRates = [1.25, 1.5, 2.0, 0.85, 1.0]
        for expected in expectedRates {
            hud.onCycleRate?()
            #expect(controller.rate == expected)
            #expect(driver.speakCalls.last?.rate == expected)
            #expect(controller.state == .speaking)
            #expect(hud.lastSnapshot?.rateLabel == ReadAloudModel.formatRate(expected))
        }
    }

    @Test func avSpeechDriverStaysLazyUntilSpeakAndMapsRatesMonotonically() {
        let driver = AVSpeechReadAloudDriver()
        #expect(!driver.isSynthesizerLoaded)

        // Calling stop/pause/resume before any speak never instantiates AVSpeechSynthesizer.
        driver.stop()
        #expect(!driver.pause())
        #expect(!driver.resume())
        #expect(!driver.isSynthesizerLoaded)

        let minRate: Float = 0.0
        let defaultRate: Float = 0.5
        let maxRate: Float = 1.0
        let mapped = ReadAloudMetrics.ratePresets.map { preset in
            AVSpeechReadAloudDriver.mapSpeechRate(
                multiplier: preset,
                minRate: minRate,
                defaultRate: defaultRate,
                maxRate: maxRate
            )
        }
        #expect(mapped[1] == defaultRate)
        for index in 0..<(mapped.count - 1) {
            #expect(mapped[index] < mapped[index + 1])
            #expect(mapped[index] >= minRate && mapped[index] <= maxRate)
        }
        #expect(mapped.last! <= maxRate)
    }

    @Test func overlayPanelConfiguresFloatingNonActivatingInteractiveHUDAndTopCenterDocking() {
        let visible = CGRect(x: 0, y: 0, width: 1440, height: 900)
        let panel = ReadAloudOverlayPanel(screenFrameProvider: { visible })
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))
        #expect(!panel.isShown)
        #expect(panel.frame.width == ReadAloudMetrics.pillWidth)
        #expect(panel.frame.height == ReadAloudMetrics.pillHeight)

        let docked = ReadAloudOverlayPanel.topCenterFrame(in: visible)
        let expectedX = ((visible.width - ReadAloudMetrics.pillWidth) / 2).rounded()
        let expectedY = (visible.maxY - ReadAloudMetrics.pillHeight - ReadAloudMetrics.screenMargin).rounded()
        #expect(docked.origin.x == expectedX)
        #expect(docked.origin.y == expectedY)
        #expect(docked.width == ReadAloudMetrics.pillWidth)
        #expect(docked.height == ReadAloudMetrics.pillHeight)
    }

    @Test func appDelegateWiresReadAloudCommandClipboardFallbackConcealedGuardAndShutdown() throws {
        let scratch = Scratch("read-aloud-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let pasteboard = ReadAloudTestPasteboard()
        let harness = DelegateHarness(scratch: scratch)
        harness.services.pasteboard = pasteboard
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let speech = try #require(delegate.readAloud)
        #expect(!speech.isActive)
        #expect(!delegate.model.isReadingAloud)

        // Direct selection result starts offline speech.
        delegate.handleReadAloudSelectionResult(.text("Selected text from front app", route: .ax, editable: false))
        #expect(speech.isActive)
        #expect(delegate.model.isReadingAloud)
        #expect(speech.model.wordCount == 5)

        // Stop command ends speech cleanly.
        delegate.runFlashCommand("read_aloud_stop")
        #expect(!speech.isActive)
        #expect(!delegate.model.isReadingAloud)

        // Fallback to plain clipboard when no selection is present.
        pasteboard.copy("Clipboard fallback text works offline")
        delegate.runFlashCommand("read_aloud")
        #expect(speech.isActive)
        #expect(delegate.model.isReadingAloud)
        #expect(speech.model.wordCount == 5)

        // Stop via MenuActions.
        delegate.menuActions.stopReadAloud()
        #expect(!speech.isActive)
        #expect(!delegate.model.isReadingAloud)

        // Concealed password clipboard is never spoken aloud.
        _ = pasteboard.copyConcealed("s3cr3t-p@ssword")
        delegate.model.latestClipboardText = nil
        delegate.menuActions.readAloud()
        #expect(!speech.isActive)
        #expect(!delegate.model.isReadingAloud)
        #expect(speech.model.lastError == "Nothing to read")

        // Secure selection miss refuses to speak and does not fall back to clipboard.
        pasteboard.copy("Non secret fallback")
        delegate.handleReadAloudSelectionResult(.miss(.secure))
        #expect(!speech.isActive)
        #expect(!delegate.model.isReadingAloud)

        // Active speech is cleanly stopped and cleared on shutdown.
        delegate.menuActions.readAloud()
        #expect(speech.isActive)
        delegate.shutdown()
        #expect(delegate.readAloud == nil)
        #expect(!delegate.model.isReadingAloud)
        #expect(!speech.isActive)
    }

    @Test func clipboardFallbackSkipsEveryHistoryMarkerAndForgetsDeletedLatestClip() throws {
        let scratch = Scratch("read-aloud-markers")
        let timingURL = scratch.url.appending(path: "timing.log")
        let pasteboard = ReadAloudTestPasteboard()
        let harness = DelegateHarness(scratch: scratch)
        harness.services.pasteboard = pasteboard
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        // Every privacy marker clipboard history skips keeps the copy from being spoken, not only concealed.
        let markers = [
            ClipMarkers.concealed, ClipMarkers.transient, ClipMarkers.autoGenerated,
            "com.agilebits.onepassword", "de.petermaurer.TransientPasteboardType", "net.antelle.keeweb",
        ]
        for marker in markers {
            _ = pasteboard.write("marked words here", markers: [marker])
            delegate.model.latestClipboardText = "older clip text"
            #expect(delegate.readAloudClipboardFallbackText() == nil, "marker \(marker)")
            // Flash's own marker ahead of it does not hide it.
            _ = pasteboard.write("marked words here", markers: [ClipMarkers.own, marker])
            #expect(delegate.readAloudClipboardFallbackText() == nil, "own then \(marker)")
        }
        // Flash puts its own marker on the user's copy when it writes that copy back after a paste:
        // that copy is still the user's and is read.
        _ = pasteboard.write("restored words here", markers: [ClipMarkers.own])
        #expect(delegate.readAloudClipboardFallbackText() == "restored words here")
        pasteboard.copy("plain words here")
        #expect(delegate.readAloudClipboardFallbackText() == "plain words here")

        // With no text on the pasteboard the latest recorded clip is spoken, until it is deleted.
        _ = pasteboard.clearContents()
        delegate.model.latestClipboardText = "deleted clip text"
        #expect(delegate.readAloudClipboardFallbackText() == "deleted clip text")
        let controller = try #require(delegate.controller)
        controller.onClipHistoryRemoved?(.one(text: "another clip"))
        #expect(delegate.model.latestClipboardText == "deleted clip text")
        controller.onClipHistoryRemoved?(.one(text: "  deleted clip text\n"))
        #expect(delegate.model.latestClipboardText == nil)
        #expect(delegate.readAloudClipboardFallbackText() == nil)

        // A core that cannot name its newest clip forgets the latest text after a bulk removal.
        delegate.model.latestClipboardText = "cleared clip text"
        delegate.clipHistoryRemoved(.many)
        #expect(delegate.model.latestClipboardText == nil)
    }

    @Test func bulkRemovalKeepsTheLatestClipWhileTheCoreStillHoldsIt() throws {
        let scratch = Scratch("read-aloud-bulk-removal")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let randomKey: [UInt8] = Array(0..<32)
        harness.services.makeCore = { (directory, handler) throws(FlashError) -> CoreClient in
            try Core(
                dataDirectory: directory, decimalSeparator: .dot, features: [.snippetTemplates],
                randomKey: randomKey, onEvent: handler)
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let core = try #require(delegate.core as? Core)

        try core.clipboardChanged(.text("kept words"), sourceApp: nil)
        try core.flush(timeout: .seconds(10))
        delegate.model.latestClipboardText = "kept words"
        // A Clear or Delete Recent that left the latest clip in history, as it leaves a pinned one,
        // keeps it on the menu bar card and for Read Aloud.
        delegate.clipHistoryRemoved(.many)
        #expect(delegate.model.latestClipboardText == "kept words")

        let removed = try core.clearClips(.unpinned)
        #expect(removed == 1)
        delegate.clipHistoryRemoved(.many)
        #expect(delegate.model.latestClipboardText == nil)
    }
}

@MainActor
private final class ReadAloudTestPasteboard: PasteboardAccess {
    var accessBehavior: Int { 0 }
    private(set) var changeCount = 0
    private var plainText: String?
    private var types: [String] = []

    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? { [] }

    func write(_ text: String, markers: [String]) -> Int {
        changeCount += 1
        plainText = text
        types = [NSPasteboard.PasteboardType.string.rawValue] + markers
        return changeCount
    }

    func restore(_ items: [SavedItem]) -> Int {
        changeCount += 1
        return changeCount
    }

    func copy(_ text: String) {
        _ = write(text, markers: [])
    }

    func copyConcealed(_ text: String) -> Int {
        write(text, markers: [ClipMarkers.concealed])
    }

    func clearContents() -> Int {
        changeCount += 1
        plainText = nil
        types = []
        return changeCount
    }

    func hasAnyItemWithTypes() -> Bool {
        !types.isEmpty
    }

    func writeClip(_ clip: ClipPayload) -> Int? {
        nil
    }

    func readPlainTextAndTypes() -> (text: String?, types: [String]) {
        (plainText, types)
    }
}

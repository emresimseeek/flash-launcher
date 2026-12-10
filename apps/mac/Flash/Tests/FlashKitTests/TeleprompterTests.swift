import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class StubTeleprompterPasteboard: PasteboardAccess {
    var accessBehavior: Int = 0
    var changeCount: Int = 0
    var nextText: String?
    var nextTypes: [String] = []

    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? { [] }
    func write(_ text: String, markers: [String]) -> Int {
        changeCount += 1
        nextText = text
        nextTypes = markers
        return changeCount
    }
    func restore(_ items: [SavedItem]) -> Int {
        changeCount += 1
        return changeCount
    }
    func copy(_ text: String) {
        changeCount += 1
        nextText = text
        nextTypes = [NSPasteboard.PasteboardType.string.rawValue]
    }
    func writeClip(_ clip: ClipPayload) -> Int? { changeCount }
    func readPlainTextAndTypes() -> (text: String?, types: [String]) {
        (nextText, nextTypes)
    }
}

@Suite("Floating Webcam-Aligned Teleprompter HUD")
@MainActor
struct TeleprompterTests {
    @Test func clampsSpeedFontOpacityAndComputesWordCountAndEstimatedTime() {
        #expect(TeleprompterModel.clampSpeed(5) == 20)
        #expect(TeleprompterModel.clampSpeed(56) == 56)
        #expect(TeleprompterModel.clampSpeed(999) == 200)
        #expect(TeleprompterModel.clampSpeed(CGFloat.nan) == 56)
        #expect(TeleprompterModel.clampSpeed(CGFloat.infinity) == 56)

        #expect(TeleprompterModel.clampFontSize(8) == 14)
        #expect(TeleprompterModel.clampFontSize(20) == 20)
        #expect(TeleprompterModel.clampFontSize(80) == 32)
        #expect(TeleprompterModel.clampFontSize(CGFloat.nan) == 20)

        #expect(TeleprompterModel.clampOpacity(0.1) == 0.65)
        #expect(TeleprompterModel.clampOpacity(0.92) == 0.92)
        #expect(TeleprompterModel.clampOpacity(1.5) == 0.98)
        #expect(TeleprompterModel.clampOpacity(CGFloat.nan) == 0.92)

        let model = TeleprompterModel()
        #expect(model.speedPtPerSec == 56)
        #expect(model.fontSizePt == 20)
        #expect(model.opacity == 0.92)

        model.loadScript("   Welcome everyone to the Flash live demo.\nLet us walk through three features.  ")
        #expect(model.wordCount == 13)
        #expect(model.characterCount == 76)
        #expect(model.estimatedRemainingSeconds > 0)
        #expect(TeleprompterModel.formatTime(seconds: 0) == "00:00")
        #expect(TeleprompterModel.formatTime(seconds: 65) == "01:05")

        #expect(model.adjustSpeed(delta: 200) == 200)
        #expect(model.adjustSpeed(delta: -500) == 20)
        #expect(model.adjustFontSize(delta: 50) == 32)
        #expect(model.adjustFontSize(delta: -50) == 14)
    }

    @Test func monotonicScrollingProgressAndOneShotJustFinishedAtBottom() {
        let model = TeleprompterModel()
        model.loadScript("Line one\nLine two\nLine three\nLine four")
        _ = model.setSpeed(100)
        model.setViewportMetrics(contentHeightPt: 500, viewportHeightPt: 200)
        #expect(model.maxScrollOffsetPt == 300)
        #expect(abs(model.progress01 - 0.0) < 0.0001)
        #expect(model.estimatedRemainingSeconds == 3)

        // Start playback at t = 1_000 ms.
        #expect(model.togglePlayPause(nowMs: 1_000))
        #expect(model.isPlaying)

        // Clock moving backward is ignored monotonically.
        let backward = model.tick(nowMs: 500)
        #expect(backward.scrollOffsetPt == 0)
        #expect(!backward.justFinished)

        // Advance 1.5 s at 100 pt/s -> 150 pt (50% progress).
        let mid = model.tick(nowMs: 2_500)
        #expect(mid.isPlaying)
        #expect(abs(mid.scrollOffsetPt - 150) < 0.01)
        #expect(abs(mid.progress01 - 0.5) < 0.001)
        #expect(!mid.justFinished)

        // Advance past 300 pt bottom -> auto-stops and emits one-shot justFinished.
        let end = model.tick(nowMs: 5_000)
        #expect(!end.isPlaying)
        #expect(end.justFinished)
        #expect(end.scrollOffsetPt == 300)
        #expect(abs(end.progress01 - 1.0) < 0.001)

        // Subsequent tick does NOT re-fire justFinished.
        let afterEnd = model.tick(nowMs: 6_000)
        #expect(!afterEnd.isPlaying)
        #expect(!afterEnd.justFinished)

        // Pressing Play at the bottom automatically rewinds to 0 and resumes.
        #expect(model.togglePlayPause(nowMs: 7_000))
        #expect(model.isPlaying)
        #expect(model.scrollOffsetPt == 0)

        // Reset returns to top and pauses.
        _ = model.tick(nowMs: 8_000)
        #expect(model.scrollOffsetPt > 0)
        model.resetToTop()
        #expect(model.scrollOffsetPt == 0)
        #expect(!model.isPlaying)
    }

    @Test func concealedClipboardProtectionAndPrivacySafeLogging() {
        #expect(TeleprompterModel.isConcealedPasteboard(types: [ClipMarkers.concealed]))
        #expect(TeleprompterModel.isConcealedPasteboard(types: ["org.nspasteboard.ConcealedType"]))
        #expect(
            !TeleprompterModel.isConcealedPasteboard(types: [NSPasteboard.PasteboardType.string.rawValue])
        )

        let driver = RecordingTeleprompterDriver()
        let log = RecordingLogSink()
        var clipText: String? = "SUPER_SECRET_PASSWORD_999"
        var clipTypes: [String] = [NSPasteboard.PasteboardType.string.rawValue, ClipMarkers.concealed]
        var statuses: [String] = []
        var clockMs: Int64 = 1_000

        let controller = TeleprompterController(
            driver: driver,
            readClipboard: { (clipText, clipTypes) },
            nowMs: { clockMs },
            log: log
        )
        controller.onStatus = { statuses.append($0) }

        // Concealed clipboard item is strictly blocked and never loaded or logged.
        #expect(!controller.pasteScriptFromClipboard())
        #expect(controller.model.script.isEmpty)
        #expect(controller.model.wordCount == 0)
        #expect(statuses.last?.contains("concealed") == true)

        // Normal plain text clipboard loads cleanly and shows panel paused (zero active timer).
        clipText = "Hello audience welcome to our confidential roadmap keynote"
        clipTypes = [NSPasteboard.PasteboardType.string.rawValue]
        #expect(controller.pasteScriptFromClipboard())
        #expect(controller.isShown)
        #expect(!controller.isPlaying)
        #expect(!driver.isScrollingTimerRunning)
        #expect(controller.model.wordCount == 8)

        // Start playback -> scrolling timer runs; pause -> timer stops immediately.
        controller.model.setViewportMetrics(contentHeightPt: 400, viewportHeightPt: 160)
        #expect(controller.togglePlayPause())
        #expect(driver.isScrollingTimerRunning)
        clockMs += 1_000
        _ = controller.tick()
        #expect(controller.model.scrollOffsetPt > 0)
        #expect(!controller.togglePlayPause())
        #expect(!driver.isScrollingTimerRunning)

        // Privacy audit: neither secret nor script text ever appears in logs or summary.
        #expect(!controller.summaryText.contains("roadmap"))
        for line in log.lines {
            #expect(!line.contains("SUPER_SECRET_PASSWORD_999"))
            #expect(!line.contains("roadmap"))
            #expect(!line.contains("keynote"))
        }
    }

    @Test func topCenterCameraFrameAndLivePanelProperties() throws {
        let visible = NSRect(x: 0, y: 40, width: 1512, height: 905)
        let expected = TeleprompterModel.topCenterCameraFrame(in: visible)
        #expect(expected.width == TeleprompterMetrics.panelWidth)
        #expect(expected.height == TeleprompterMetrics.panelHeight)
        #expect(expected.origin.x == ((visible.width - expected.width) / 2).rounded())
        #expect(expected.origin.y == (visible.maxY - expected.height - TeleprompterMetrics.topCameraMargin).rounded())

        let driver = LiveTeleprompterDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            startsTimer: false
        )
        defer { driver.tearDown() }

        #expect(driver.panel == nil)
        #expect(!driver.isShown)
        #expect(!driver.isScrollingTimerRunning)

        let model = TeleprompterModel()
        model.loadScript("Camera aligned teleprompter test script.")
        driver.showOrUpdate(snapshot: model.snapshot(isShown: true))

        let panel = try #require(driver.panel)
        #expect(driver.isShown)
        #expect(!driver.isScrollingTimerRunning)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        driver.hide()
        #expect(!driver.isShown)
        #expect(!driver.isScrollingTimerRunning)

        driver.tearDown()
        #expect(driver.panel == nil)
    }

    @Test func scrollTicksRenderContentWithoutReorderingThePanel() throws {
        let visible = NSRect(x: 0, y: 40, width: 1512, height: 905)
        let driver = LiveTeleprompterDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            startsTimer: false
        )
        defer { driver.tearDown() }

        let model = TeleprompterModel()
        model.loadScript("Scrolling script that keeps the panel where it is while it plays.")
        model.setViewportMetrics(contentHeightPt: 400, viewportHeightPt: 160)
        #expect(model.togglePlayPause(nowMs: 1_000))
        driver.showOrUpdate(snapshot: model.snapshot(isShown: true))
        let panel = try #require(driver.panel)
        #expect(panel.orderFrontCount == 1)

        // Ten 16 ms ticks scroll the text but leave the window order alone.
        for step in 1...10 {
            driver.showOrUpdate(snapshot: model.tick(nowMs: 1_000 + Int64(step) * 16, isShown: true))
        }
        #expect(model.scrollOffsetPt > 0)
        #expect(panel.orderFrontCount == 1)

        // Showing again after a hide orders the panel front once more.
        driver.hide()
        driver.showOrUpdate(snapshot: model.snapshot(isShown: true))
        #expect(panel.orderFrontCount == 2)
    }

    @Test func appDelegateWiresTeleprompterCommandsMenuConcealedGuardAndShutdown() throws {
        let scratch = Scratch("teleprompter-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        let pasteboard = StubTeleprompterPasteboard()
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

        let prompter = try #require(delegate.teleprompter)
        #expect(!prompter.isShown)
        #expect(!delegate.model.isTeleprompterVisible)

        // Toggle visible via Flash command.
        delegate.runFlashCommand("teleprompter")
        #expect(prompter.isShown)
        #expect(delegate.model.isTeleprompterVisible)

        // Concealed clipboard item is rejected by teleprompter_paste.
        pasteboard.nextText = "TOP_SECRET_TOKEN"
        pasteboard.nextTypes = [ClipMarkers.concealed]
        delegate.runFlashCommand("teleprompter_paste")
        #expect(prompter.model.script.isEmpty)

        // Plain clipboard text loads cleanly via teleprompter_paste.
        pasteboard.copy("Demo intro talking points ready")
        delegate.runFlashCommand("teleprompter_paste")
        #expect(prompter.model.wordCount == 5)

        // Menu action toggles hidden, then re-open and verify clean shutdown.
        delegate.menuActions.toggleTeleprompter()
        #expect(!prompter.isShown)
        delegate.menuActions.toggleTeleprompter()
        #expect(prompter.isShown)

        delegate.shutdown()
        #expect(delegate.teleprompter == nil)
        #expect(!delegate.model.isTeleprompterVisible)
        #expect(!prompter.isShown)
    }
}

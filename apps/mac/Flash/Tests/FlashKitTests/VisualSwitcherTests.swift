import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Visual Window Switcher Overlay")
@MainActor
struct VisualSwitcherTests {
    private static func makeSampleCards() -> [VisualWindowCard] {
        [
            VisualWindowCard(
                windowID: 101,
                ownerPID: 1001,
                appName: "Safari",
                bundleID: "com.apple.Safari",
                windowTitle: "Flash Roadmap",
                frame: CGRect(x: 0, y: 0, width: 1440, height: 900),
                displayIndex: 1,
                isOnScreen: true,
                isMinimized: false,
                isFrontmost: true
            ),
            VisualWindowCard(
                windowID: 102,
                ownerPID: 1002,
                appName: "Xcode",
                bundleID: "com.apple.dt.Xcode",
                windowTitle: "Çağrı Merkezi Modülü",
                frame: CGRect(x: 80, y: 60, width: 1280, height: 820),
                displayIndex: 1,
                isOnScreen: true,
                isMinimized: false,
                isFrontmost: false
            ),
            VisualWindowCard(
                windowID: 103,
                ownerPID: 1003,
                appName: "Terminal",
                bundleID: "com.apple.Terminal",
                windowTitle: "İstanbul Sunucu Günlüğü",
                frame: CGRect(x: 1440, y: 40, width: 1000, height: 700),
                displayIndex: 2,
                isOnScreen: true,
                isMinimized: false,
                isFrontmost: false
            ),
            VisualWindowCard(
                windowID: 104,
                ownerPID: 1004,
                appName: "Notes",
                bundleID: "com.apple.Notes",
                windowTitle: "Şifre ve Güvenlik Notları",
                frame: CGRect(x: 120, y: 120, width: 920, height: 640),
                displayIndex: 1,
                isOnScreen: true,
                isMinimized: false,
                isFrontmost: false
            ),
            VisualWindowCard(
                windowID: 105,
                ownerPID: 1005,
                appName: "Finder",
                bundleID: "com.apple.finder",
                windowTitle: "Downloads",
                frame: CGRect(x: 200, y: 140, width: 860, height: 580),
                displayIndex: 2,
                isOnScreen: true,
                isMinimized: false,
                isFrontmost: false
            ),
        ]
    }

    @Test func altTabDefaultSecondSlotSelectionAndOrdering() {
        let model = VisualSwitcherModel()
        let cards = Self.makeSampleCards()

        // Classic Alt-Tab: frontmost is slot 0, previous window (slot 1 / index 1) is pre-selected.
        model.load(cards: cards)
        #expect(model.selectedIndex == 1)
        #expect(model.selectedCard?.windowID == 102)
        #expect(model.filteredCards.first?.isFrontmost == true)

        // Even if the raw scanner placed frontmost later in the list, Alt-Tab puts frontmost first
        // and selects the previous window in slot 2 (index 1).
        let reorderedInput = [cards[1], cards[0], cards[2]]
        model.load(cards: reorderedInput)
        #expect(model.filteredCards[0].windowID == 101)
        #expect(model.selectedIndex == 1)
        #expect(model.selectedCard?.windowID == 102)

        // Single-window fallback selects index 0.
        model.load(cards: [cards[0]])
        #expect(model.selectedIndex == 0)
        #expect(model.selectedCard?.windowID == 101)

        // Empty list leaves selection nil.
        model.load(cards: [])
        #expect(model.selectedIndex == 0)
        #expect(model.selectedCard == nil)
    }

    @Test func turkishDiacriticAndCaseInsensitiveSearch() {
        let model = VisualSwitcherModel()
        model.load(cards: Self.makeSampleCards())

        // "Çağrı" matches "cagri" (dotless ı, Ç, ğ folded reliably across locales).
        model.updateQuery("cagri")
        #expect(model.filteredCards.count == 1)
        #expect(model.filteredCards[0].windowID == 102)
        #expect(model.selectedIndex == 0)

        // Uppercase Turkish İ and dotted/dotless i matching.
        model.updateQuery("istanbul gunlugu")
        #expect(model.filteredCards.count == 1)
        #expect(model.filteredCards[0].windowID == 103)

        // Ş / ü / ğ folding across appName + title tokens.
        model.updateQuery("notes sifre guvenlik")
        #expect(model.filteredCards.count == 1)
        #expect(model.filteredCards[0].windowID == 104)

        // Clearing query restores all windows and Alt-Tab 2nd-slot selection.
        model.updateQuery("")
        #expect(model.filteredCards.count == 5)
        #expect(model.selectedIndex == 1)
    }

    @Test func keyboardNavigationBoundsAndQuickIndex() {
        let model = VisualSwitcherModel()
        model.load(cards: Self.makeSampleCards())
        // 5 cards -> 4 columns: row 0 = [0, 1, 2, 3], row 1 = [4].
        #expect(model.columns == 4)
        #expect(model.selectedIndex == 1)

        // Tab / Right wraparound.
        #expect(model.selectNext() == 2)
        #expect(model.selectNext() == 3)
        #expect(model.selectNext() == 4)
        #expect(model.selectNext() == 0)

        // Shift+Tab / Left wraparound.
        #expect(model.selectPrevious() == 4)
        #expect(model.selectPrevious() == 3)

        // Row up from index 4 -> index 0; row up on top row stays at index 0.
        #expect(model.selectCard(at: 4))
        #expect(model.selectRowUp() == 0)
        #expect(model.selectRowUp() == 0)

        // Row down from index 0 -> index 4; row down from col 2 on row 0 clamps to last card (index 4).
        #expect(model.selectRowDown() == 4)
        #expect(model.selectRowDown() == 4)
        #expect(model.selectCard(at: 2))
        #expect(model.selectRowDown() == 4)

        // 1..9 quick jump bounds.
        #expect(model.selectQuickIndex(0) == nil)
        #expect(model.selectQuickIndex(10) == nil)
        #expect(model.selectQuickIndex(6) == nil)
        let jumped = model.selectQuickIndex(3)
        #expect(jumped?.windowID == 103)
        #expect(model.selectedIndex == 2)
    }

    @Test func activationFlowAndZeroSensitiveLoggingNegativeTest() {
        let cards = Self.makeSampleCards()
        let driver = RecordingVisualSwitcherDriver(stubWindows: cards)
        let log = RecordingLogSink()
        let controller = VisualSwitcherController(driver: driver, log: log)

        // Hidden at startup: zero scans, zero panels.
        #expect(!controller.isShown)
        #expect(driver.scanCount == 0)

        // Open scans once and pre-selects previous window (Xcode / 102).
        controller.show()
        #expect(controller.isShown)
        #expect(driver.scanCount == 1)
        #expect(controller.model.selectedCard?.windowID == 102)

        // Filter then activate via Enter.
        controller.updateQuery("cagri")
        #expect(controller.activateSelected())
        #expect(!controller.isShown)
        #expect(driver.activatedWindows.map(\.windowID) == [102])

        // Re-open with visual_switcher_next and advance, then quick-jump to #3.
        controller.openOrAdvance()
        #expect(controller.isShown)
        #expect(controller.model.selectedIndex == 1)
        controller.openOrAdvance()
        #expect(controller.model.selectedIndex == 2)
        #expect(controller.quickSelect(3))
        #expect(!controller.isShown)
        #expect(driver.activatedWindows.map(\.windowID) == [102, 103])

        // Verify numeric telemetry exists.
        #expect(
            log.lines.contains {
                $0.contains("visual_switcher")
                    && $0.contains("shown=1")
                    && $0.contains("total=5")
                    && $0.contains("filtered=5")
            }
        )
        #expect(
            log.lines.contains {
                $0.contains("visual_switcher")
                    && $0.contains("activated=1")
            }
        )

        // Negative privacy test: NEVER log app names, bundle IDs, window titles, or search queries.
        let forbiddenTokens = [
            "Safari",
            "Xcode",
            "Terminal",
            "Notes",
            "Finder",
            "com.apple.Safari",
            "com.apple.dt.Xcode",
            "Flash Roadmap",
            "Çağrı",
            "cagri",
            "İstanbul",
            "Şifre",
            "Downloads",
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
        }
    }

    @Test func liveOverlayZeroPanelWhileHiddenCenteredFrameAndEscDismiss() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveVisualSwitcherDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false
        )
        defer { liveDriver.tearDown() }

        // Hidden before show: zero NSPanel allocated.
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)

        let model = VisualSwitcherModel()
        model.load(cards: Self.makeSampleCards(), shown: true)
        liveDriver.showOrUpdate(snapshot: model.snapshot())

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedCardCount == 5)
        #expect(panel.isFloatingPanel)
        #expect(panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        // Panel is centered on the visible screen frame.
        let expectedOriginX = ((visible.width - panel.frame.width) / 2).rounded()
        #expect(panel.frame.origin.x == expectedOriginX)

        // Esc (`cancelOperation`) invokes close callback cleanly.
        var closed = false
        panel.onClose = { closed = true }
        panel.cancelOperation(nil)
        #expect(closed)

        // Hiding destroys the NSPanel completely.
        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
    }

    @Test func appDelegateWiresVisualSwitcherCommandsMenuAndShutdown() throws {
        let scratch = Scratch("visual-switcher-delegate")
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
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let switcher = try #require(delegate.visualSwitcher)
        #expect(!switcher.isShown)
        #expect(!delegate.model.isVisualSwitcherVisible)
        #expect(delegate.model.visualSwitcherSummary == "Window Switcher")

        // Flash command toggles overlay open and closed.
        delegate.runFlashCommand("visual_switcher")
        #expect(switcher.isShown)
        #expect(delegate.model.isVisualSwitcherVisible)

        delegate.runFlashCommand("visual_switcher")
        #expect(!switcher.isShown)
        #expect(!delegate.model.isVisualSwitcherVisible)

        // `visual_switcher_next` opens the switcher when hidden.
        delegate.runFlashCommand("visual_switcher_next")
        #expect(switcher.isShown)
        #expect(delegate.model.isVisualSwitcherVisible)

        // Menu action toggles it closed.
        delegate.menuActions.toggleVisualSwitcher()
        #expect(!switcher.isShown)
        #expect(!delegate.model.isVisualSwitcherVisible)

        // Menu action `openOrAdvanceVisualSwitcher` opens it again, then shutdown cleans everything.
        delegate.menuActions.openOrAdvanceVisualSwitcher()
        #expect(switcher.isShown)
        delegate.shutdown()
        #expect(delegate.visualSwitcher == nil)
        #expect(!delegate.model.isVisualSwitcherVisible)
    }

    @Test func axWindowMatchingUsesFrameGeometryForDuplicateOrEmptyTitlesAndSetsTimeout() {
        #expect(VisualSwitcherMetrics.axMessagingTimeoutSeconds > 0)
        #expect(VisualSwitcherMetrics.axMessagingTimeoutSeconds <= 1.0)

        let candidates: [LiveVisualSwitcherDriver.AXWindowCandidate] = [
            .init(title: "Terminal", frame: CGRect(x: 40, y: 60, width: 700, height: 500), isMinimized: false),
            .init(title: "Terminal", frame: CGRect(x: 820, y: 120, width: 900, height: 640), isMinimized: false),
        ]

        // Duplicate window titles: frame geometry disambiguates to the second window.
        let secondTerminal = VisualWindowCard(
            windowID: 202,
            ownerPID: 99,
            appName: "Terminal",
            windowTitle: "Terminal",
            frame: CGRect(x: 822, y: 118, width: 900, height: 640)
        )
        #expect(LiveVisualSwitcherDriver.selectBestAXWindowIndex(card: secondTerminal, candidates: candidates) == 1)

        // Empty window title (when Screen Recording is not granted): frame geometry still matches window 1.
        let untitledCard = VisualWindowCard(
            windowID: 203,
            ownerPID: 99,
            appName: "Terminal",
            windowTitle: "",
            frame: CGRect(x: 820, y: 120, width: 900, height: 640)
        )
        #expect(LiveVisualSwitcherDriver.selectBestAXWindowIndex(card: untitledCard, candidates: candidates) == 1)
    }
}

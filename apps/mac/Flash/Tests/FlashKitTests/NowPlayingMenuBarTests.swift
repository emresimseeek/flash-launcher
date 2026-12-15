import AppKit
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class NPTestStatusItemHandle: StatusItemHandle {
    var title: String = ""
    var image: NSImage?
    var menu: NSMenu? {
        didSet { menuSetCount += 1 }
    }
    var toolTip: String?
    var autosaveName: String?
    var menuSetCount = 0
    var clickActionSetCount = 0

    func setClickAction(target: AnyObject?, action: Selector?) {
        clickActionSetCount += 1
    }
}

@MainActor
private final class NPTestStatusBar: StatusBarAccess {
    var created: [NPTestStatusItemHandle] = []
    var removedCount = 0

    func makeItem() -> any StatusItemHandle {
        let item = NPTestStatusItemHandle()
        created.append(item)
        return item
    }

    func removeItem(_ item: any StatusItemHandle) {
        removedCount += 1
    }
}

@MainActor
private final class ControllablePlayerReader: AppObjectReading {
    var pendingPlayerCallbacks: [@MainActor (NowPlayingReadResult) -> Void] = []

    func readSelection(
        route: String, front: FrontApp?, done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        done(.emptyRoute)
    }

    func readFrontTab(
        route: String, front: FrontApp?, done: @escaping @MainActor (FrontTabReadResult) -> Void
    ) {
        done(.emptyRoute)
    }

    func readPlayers(done: @escaping @MainActor (NowPlayingReadResult) -> Void) {
        pendingPlayerCallbacks.append(done)
    }

    @discardableResult
    func readTabs(onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void) -> @MainActor () -> Void {
        {}
    }
}

private final class NoOpAppleEventPlatform: AppleEventPlatform, @unchecked Sendable {
    func send(_ request: AppleEventRequest) -> AppleEventReply { AppleEventReply(status: 0) }
    func automationPermission(_ request: AppleEventRequest, askUserIfNeeded: Bool) -> Int32 { 0 }
    func isRunning(bundleID: String) -> Bool { false }
    func startHidden(
        bundleID: String, hides: Bool, addsToRecentItems: Bool, done: @escaping @MainActor (Bool) -> Void
    ) {
        Task { @MainActor in done(false) }
    }
}

@MainActor
@Suite("NowPlayingMenuBarController & Panel")
struct NowPlayingMenuBarTests {
    private func makeTrack(
        title: String,
        artist: String = "Artist",
        isPlaying: Bool = true,
        artworkURL: String? = nil,
        duration: Double? = nil,
        position: Double? = nil
    ) -> NowPlayingTrackItem {
        NowPlayingTrackItem(
            token: SpotifyPlayer.playerToken,
            title: title,
            artist: artist,
            album: "Album",
            appName: SpotifyPlayer.displayName,
            bundleID: SpotifyPlayer.bundleIdentifier,
            isPlaying: isPlaying,
            artworkURL: artworkURL,
            durationSeconds: duration,
            positionSeconds: position
        )
    }

    private func makeFixture(graceDelay: TimeInterval = 0.08) -> (
        controller: NowPlayingMenuBarController,
        host: StatusItemHost,
        bar: NPTestStatusBar,
        reader: ControllablePlayerReader
    ) {
        let bar = NPTestStatusBar()
        let host = StatusItemHost(bar: bar)
        let reader = ControllablePlayerReader()
        let channel = AppleEventChannel(platform: NoOpAppleEventPlatform(), scheduler: ManualScheduler())
        let actions = PlayerActionPerformer(channel: channel)
        let controller = NowPlayingMenuBarController(
            host: host,
            reader: reader,
            channel: nil,
            playerActions: actions,
            openMediaController: {},
            hideGraceDelay: graceDelay,
            refreshDelay: .milliseconds(20)
        )
        return (controller, host, bar, reader)
    }

    @Test("Transient Stopped during track handoff keeps pill alive and cancels grace when next track arrives")
    func transientStoppedDoesNotHideDuringTrackSwitch() async {
        let prevPref = NowPlayingPreferences.isMenuBarEnabled
        NowPlayingPreferences.isMenuBarEnabled = true
        defer { NowPlayingPreferences.isMenuBarEnabled = prevPref }

        let (controller, host, bar, reader) = makeFixture(graceDelay: 0.25)
        defer { controller.stop() }

        controller.update(with: makeTrack(title: "Track A", artist: "Band"))
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))
        #expect(bar.removedCount == 0)

        // Spotify emits a transient Stopped during track handoff.
        controller.handleDistributedPlayback(source: SpotifyPlayer.playerToken, state: "Stopped", name: "")
        #expect(controller.isHideGracePending)
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))
        #expect(bar.removedCount == 0)

        // Even if the triggered readPlayers returns empty immediately, grace window keeps the item alive.
        if let cb = reader.pendingPlayerCallbacks.popLast() {
            cb(.tracks([], durationMs: 1))
        }
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))
        #expect(bar.removedCount == 0)

        // Next track arrives before grace expires: cancels grace timer cleanly and updates in place.
        controller.handleDistributedPlayback(
            source: SpotifyPlayer.playerToken, state: "Playing", name: "Track B", artist: "Band")
        #expect(!controller.isHideGracePending)
        #expect(controller.activeTrack?.title == "Track B")
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))
        #expect(bar.removedCount == 0)

        // Wait past original grace deadline to confirm timer was genuinely cancelled.
        try? await Task.sleep(for: .milliseconds(320))
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))
        #expect(controller.activeTrack?.title == "Track B")
    }

    @Test("Stopped playback hides status item cleanly once grace window expires")
    func stoppedHidesAfterGraceExpires() async {
        let prevPref = NowPlayingPreferences.isMenuBarEnabled
        NowPlayingPreferences.isMenuBarEnabled = true
        defer { NowPlayingPreferences.isMenuBarEnabled = prevPref }

        let (controller, host, bar, _) = makeFixture(graceDelay: 0.06)
        defer { controller.stop() }

        controller.update(with: makeTrack(title: "Final Song"))
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))

        controller.handleDistributedPlayback(source: SpotifyPlayer.playerToken, state: "Stopped", name: "")
        #expect(controller.isHideGracePending)
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))

        let hidden = await eventually(2) { !host.isShown(key: NowPlayingMenuBarController.statusItemKey) }
        #expect(hidden)
        #expect(controller.activeTrack == nil)
        #expect(bar.removedCount == 1)
    }

    @Test("Stale async readPlayers callback is ignored by monotonic readGeneration")
    func staleReadGenerationIsIgnored() {
        let prevPref = NowPlayingPreferences.isMenuBarEnabled
        NowPlayingPreferences.isMenuBarEnabled = true
        defer { NowPlayingPreferences.isMenuBarEnabled = prevPref }

        let (controller, host, _, reader) = makeFixture(graceDelay: 0.5)
        defer { controller.stop() }

        // Start read #1 (generation 1).
        controller.refreshFromPlayers()
        #expect(reader.pendingPlayerCallbacks.count == 1)
        let staleCallback = reader.pendingPlayerCallbacks.removeFirst()

        // Newer track arrives via distributed playback (generation 2).
        controller.handleDistributedPlayback(
            source: SpotifyPlayer.playerToken, state: "Playing", name: "New Track", artist: "Artist")
        #expect(controller.activeTrack?.title == "New Track")

        // Stale read #1 completes late with an older track (or empty): must be ignored!
        staleCallback(.tracks([makeTrack(title: "Old Track")], durationMs: 5))
        #expect(controller.activeTrack?.title == "New Track")
        #expect(host.isShown(key: NowPlayingMenuBarController.statusItemKey))
        #expect(!controller.isHideGracePending)
    }

    @Test("Enriched extras preserve newer isPlaying and same-track quickTrack preserves artwork and duration")
    func enrichmentAndSameTrackMergePreserveLiveState() {
        let prevPref = NowPlayingPreferences.isMenuBarEnabled
        NowPlayingPreferences.isMenuBarEnabled = true
        defer { NowPlayingPreferences.isMenuBarEnabled = prevPref }

        let (controller, _, _, _) = makeFixture()
        defer { controller.stop() }

        // Start playing Track A, then user pauses while enrichment is in flight.
        controller.update(with: makeTrack(title: "Track A", isPlaying: true))
        controller.handleDistributedPlayback(
            source: SpotifyPlayer.playerToken, state: "Paused", name: "Track A", artist: "Artist")
        #expect(controller.activeTrack?.isPlaying == false)

        // Enrichment finishes with stale isPlaying == true, plus artworkURL & duration.
        let enriched = makeTrack(
            title: "Track A",
            isPlaying: true,
            artworkURL: "https://example.test/cover.jpg",
            duration: 215,
            position: 42
        )
        controller.applyEnrichedExtras(enriched)
        #expect(controller.activeTrack?.isPlaying == false, "must preserve newer paused state")
        #expect(controller.activeTrack?.artworkURL == "https://example.test/cover.jpg")
        #expect(controller.activeTrack?.durationSeconds == 215)
        #expect(controller.activeTrack?.positionSeconds == 42)

        // User hits Play again: un-enriched quickTrack preserves existing artworkURL and duration.
        controller.handleDistributedPlayback(
            source: SpotifyPlayer.playerToken, state: "Playing", name: "Track A", artist: "Artist")
        #expect(controller.activeTrack?.isPlaying == true)
        #expect(controller.activeTrack?.artworkURL == "https://example.test/cover.jpg")
        #expect(controller.activeTrack?.durationSeconds == 215)
    }

    @Test("StatusItemHost guards repeated menu assignment and panel clamps cleanly to visibleFrame")
    func statusItemHostGuardsAndPanelClamping() {
        let bar = NPTestStatusBar()
        let host = StatusItemHost(bar: bar)
        let menu = NSMenu()
        host.show(key: "test.item", title: "One", image: nil, toolTip: "Tip", menu: menu)
        let handle = bar.created[0]
        #expect(handle.menuSetCount == 1)
        #expect(handle.clickActionSetCount == 1)

        // Updating title with the same menu must not reassign menu or reset click action.
        host.show(key: "test.item", title: "Two", image: nil, toolTip: "Tip", menu: menu)
        #expect(handle.title == "Two")
        #expect(handle.menuSetCount == 1)
        #expect(handle.clickActionSetCount == 1)

        // Anchoring near the right screen edge clamps cleanly inside visibleFrame.
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 875)
        let size = NSSize(width: SurfaceCraftMetrics.mediaMenuWidth, height: SurfaceCraftMetrics.mediaMenuHeight)
        let rightEdgeAnchor = NSRect(x: 1410, y: 875, width: 24, height: 25)
        let frame = NowPlayingMenuPanel.anchoredFrame(
            panelSize: size, anchorRect: rightEdgeAnchor, visibleFrame: visible)
        #expect(frame.maxX <= visible.maxX - SurfaceCraftMetrics.mediaMenuPanelScreenInset)
        #expect(frame.minX >= visible.minX + SurfaceCraftMetrics.mediaMenuPanelScreenInset)
        #expect(frame.maxY <= visible.maxY)
        #expect(frame.minY >= visible.minY + SurfaceCraftMetrics.mediaMenuPanelScreenInset)
    }

    @Test("NowPlayingMenuWidgetView enables continuous scrubbing and pauses equalizer when hidden or paused")
    func widgetContinuousScrubberAndEqualizerLifecycle() {
        let widget = NowPlayingMenuWidgetView()
        #expect(widget.isProgressSliderContinuous)
        #expect(!widget.isEqualizerAnimating)

        // Hidden while playing: zero animation.
        widget.configure(track: makeTrack(title: "Pulse", isPlaying: true, duration: 180, position: 10))
        #expect(!widget.isEqualizerAnimating)

        // Visible while playing: animates unless Reduce Motion is enabled on the host.
        widget.setPanelVisible(true)
        let expectedAnimating = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        #expect(widget.isEqualizerAnimating == expectedAnimating)

        // Paused while visible: stops animating.
        widget.configure(track: makeTrack(title: "Pulse", isPlaying: false, duration: 180, position: 10))
        #expect(!widget.isEqualizerAnimating)

        // Resumed then hidden: stops animating.
        widget.configure(track: makeTrack(title: "Pulse", isPlaying: true, duration: 180, position: 10))
        widget.setPanelVisible(false)
        #expect(!widget.isEqualizerAnimating)
    }
}

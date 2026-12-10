import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// A snippet watcher over a fake observer and fake grants.
@MainActor
final class WatcherFixture {
    let lane = KeyLane()
    let access = FakeAccess(granted: true)
    let observer = FakeKeyObserver()
    let sink = RecordingSink()
    let log = RecordingLogSink()
    var observersMade = 0
    lazy var watcher: SnippetWatcher = {
        SnippetWatcher(
            lane: lane, access: access,
            makeObserver: { [unowned self] in
                self.observersMade += 1
                return self.observer
            },
            makePipeline: { [unowned self] in
                KeyPipeline(
                    lane: self.lane, sink: self.sink, filter: OwnEventFilter(ownPID: 1), clock: { 0 },
                    outputs: KeyPipelineOutputs(onExpand: { _ in }, onNotice: { _ in }))
            }, log: log)
    }()

    func ready() {
        watcher.hasExpandable = true
        watcher.evaluate()
    }
}

@MainActor
@Suite struct SnippetWatcherTests {
    @Test func noObserverWithoutExpandableSnippets() {
        let f = WatcherFixture()
        f.watcher.evaluate()
        #expect(!f.observer.isRunning)
        #expect(f.watcher.status == .noSnippets)
        // Only disabled ones: still nothing to expand.
        let hub = f.watcher
        hub.hasExpandable = [Snippet(id: 1, name: "a", keyword: "aa", text: "x", isDisabled: true)]
            .contains { !$0.isDisabled }
        hub.evaluate()
        #expect(!f.observer.isRunning)
    }

    @Test func noObserverWithoutPermission() {
        let f = WatcherFixture()
        f.access.granted = false
        f.ready()
        #expect(!f.observer.isRunning)
        #expect(f.watcher.status == .needsPermission)
        f.access.granted = true
        f.access.listen = false
        f.watcher.evaluate()
        #expect(!f.observer.isRunning, "posting alone is not enough: the tap needs to listen")
    }

    @Test func expansionNeedsBothChecksPasteNeedsPostOnly() {
        let f = WatcherFixture()
        f.access.listen = false
        f.ready()
        #expect(!f.observer.isRunning)
        let gate = PostEventGate(access: f.access)
        #expect(gate.allow(), "a paste needs posting only")
    }

    @Test func observerStartsAfterTheFirstExpandableSave() {
        let f = WatcherFixture()
        f.watcher.evaluate()
        #expect(f.observer.starts == 0)
        f.ready()
        #expect(f.observer.isRunning)
        #expect(f.watcher.status == .expanding)
        let canPost = f.lane.canPostNow.load(ordering: .relaxed)
        let canListen = f.lane.canListenNow.load(ordering: .relaxed)
        #expect(canPost && canListen)
    }

    @Test func observerStopsWhenTheLastSnippetGoes() {
        let f = WatcherFixture()
        f.ready()
        f.watcher.hasExpandable = false
        f.watcher.evaluate()
        #expect(!f.observer.isRunning)
        #expect(f.observer.stops == 1)
    }

    @Test func watchersOffStartsNothing() {
        let f = WatcherFixture()
        f.watcher.areWatchersOn = false
        f.ready()
        #expect(f.observer.starts == 0)
        #expect(f.watcher.status == .watchersOff)
    }

    @Test func tapWithoutKeyBitStopsAndReports() {
        let f = WatcherFixture()
        f.observer.failure = .noKeyAccess(mask: 0x200_000A)
        f.ready()
        #expect(!f.observer.isRunning)
        #expect(f.watcher.status == .needsPermission)
        #expect(f.log.count { $0.contains("no key access (mask 0x200000a)") } == 1)
    }

    @Test func nullTapReports() {
        let f = WatcherFixture()
        f.observer.failure = .tapNotCreated
        f.ready()
        #expect(f.watcher.status == .needsPermission)
        #expect(f.log.count { $0.contains("was not created") } == 1)
    }

    @Test func timeoutReEnablesAndSendsOther() {
        let f = WatcherFixture()
        f.ready()
        let before = f.lane.otherGeneration.load(ordering: .relaxed)
        f.watcher.tapDisabled(byTimeout: true)
        #expect(f.observer.reenables == 1)
        let after = f.lane.otherGeneration.load(ordering: .relaxed)
        #expect(after != before)
    }

    @Test func userInputDisableReChecksTrust() {
        let f = WatcherFixture()
        f.ready()
        f.access.listen = false
        f.watcher.tapDisabled(byTimeout: false)
        #expect(f.observer.reenables == 0)
        #expect(!f.observer.isRunning, "without the grant the tap goes instead of coming back")
    }

    @Test func reEnableReChecksTheGrant() {
        let f = WatcherFixture()
        f.ready()
        f.access.listen = false
        f.watcher.tapDisabled(byTimeout: true)
        #expect(f.observer.reenables == 0)
        #expect(!f.observer.isRunning)
    }

    @Test func revokedPermissionRemovesTheObserver() {
        let f = WatcherFixture()
        f.ready()
        f.access.granted = false
        // The activation notice re-checks; here it is the evaluate the hub runs for it.
        f.watcher.evaluate()
        #expect(!f.observer.isRunning)
        #expect(f.watcher.status == .needsPermission)
        let canPost = f.lane.canPostNow.load(ordering: .relaxed)
        #expect(!canPost, "pending injections read the lane and drop")
    }

    @Test func systemSettingsFrontmostRemovesTheTap() {
        let f = WatcherFixture()
        f.ready()
        f.watcher.isSystemSettingsFrontmost = true
        f.watcher.evaluate()
        #expect(!f.observer.isRunning)
        f.watcher.isSystemSettingsFrontmost = false
        f.watcher.evaluate()
        #expect(f.observer.isRunning, "the next activation of another app brings it back")
    }

    @Test func sessionResignStopsSessionActiveReEvaluates() {
        let f = WatcherFixture()
        f.ready()
        f.watcher.isSessionActive = false
        f.watcher.evaluate()
        #expect(!f.observer.isRunning)
        f.watcher.isSessionActive = true
        f.watcher.evaluate()
        #expect(f.observer.isRunning)
    }

    @Test func expandOffRemovesTheObserver() {
        let f = WatcherFixture()
        f.ready()
        f.watcher.isExpandOn = false
        f.watcher.evaluate()
        #expect(!f.observer.isRunning)
        #expect(f.watcher.status == .off)
    }

    @Test func onlyOneObserverEverRuns() {
        let f = WatcherFixture()
        f.ready()
        f.watcher.evaluate()
        f.watcher.evaluate()
        #expect(f.observersMade == 1)
        #expect(f.observer.starts == 1)
    }

    @Test func teardownSendsTheLastOther() {
        let f = WatcherFixture()
        f.ready()
        f.observer.deliver(keyEvent(kVK_ANSI_T, "t"))
        f.watcher.stop()
        #expect(f.sink.keys == ["OTHER", "t", "OTHER"])
    }

    @Test func fallbackMonitorRunsKeysOnMain() throws {
        var handler: (@MainActor (NSEvent) -> Void)?
        let monitor = GlobalMonitorObserver(
            install: { installed in
                handler = installed
                return NSObject()
            }, remove: { _ in handler = nil })
        let sink = RecordingSink()
        let lane = KeyLane()
        let pipeline = KeyPipeline(
            lane: lane, sink: sink, filter: OwnEventFilter(ownPID: 1), clock: { 0 },
            outputs: KeyPipelineOutputs(onExpand: { _ in }, onNotice: { _ in }))
        try monitor.start(onEvent: { pipeline.handle($0) }, onStop: { pipeline.teardown() })
        let event = try #require(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
                characters: "k", charactersIgnoringModifiers: "k", isARepeat: false, keyCode: UInt16(kVK_ANSI_K)))
        handler?(event)
        #expect(sink.keys.last == "k")
        #expect(sink.threads == ["main"])
        monitor.stop()
        #expect(handler == nil)
        #expect(sink.keys.last == "OTHER")
    }
}

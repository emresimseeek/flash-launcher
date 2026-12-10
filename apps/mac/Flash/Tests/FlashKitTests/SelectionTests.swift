import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class FakeAXSource: AXSelectionSource, @unchecked Sendable {
    var result: AXSelectionQueryResult = .miss(.unavailable)
    var askedPids: [pid_t] = []
    var shouldHang = false

    func readSelection(pid: pid_t, timeoutSeconds: Float, maxBytes: Int) -> AXSelectionQueryResult {
        askedPids.append(pid)
        if shouldHang {
            Thread.sleep(forTimeInterval: 0.7)
        }
        return result
    }
}

private final class FakeTextStore: TextInputStore, @unchecked Sendable {
    struct Call: Equatable {
        let text: String
        let source: TextSource
        let flags: TextInputFlags
    }
    private let lock = NSLock()
    var calls: [Call] = []
    var clears = 0
    var nextError: FlashErrorKind?
    var setOnMainThread: Bool?

    func setTextInput(_ text: String, source: TextSource, flags: TextInputFlags) throws(FlashError) {
        let onMain = Thread.isMainThread
        let err: FlashErrorKind? = lock.withLock {
            calls.append(Call(text: text, source: source, flags: flags))
            setOnMainThread = onMain
            return nextError
        }
        if let err {
            throw FlashError(kind: err, message: "fake error")
        }
    }

    func clearTextInput() throws(FlashError) {
        lock.withLock { clears += 1 }
    }
}

@MainActor
private final class SelectionPasteboardFake: PasteboardAccess {
    var accessBehavior: Int = PasteboardBehavior.alwaysAllow
    var changeCount: Int = 10
    var savedItems: [SavedItem]? = [
        SavedItem(entries: [(NSPasteboard.PasteboardType.string.rawValue, Data("orig".utf8))])
    ]
    var hasItems = false
    var plainText: String?
    var types: [String] = []
    var restoredHistory: [[SavedItem]] = []

    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? { savedItems }
    func write(_ text: String, markers: [String]) -> Int {
        changeCount += 1
        plainText = text
        types = [NSPasteboard.PasteboardType.string.rawValue] + markers
        hasItems = true
        return changeCount
    }
    @discardableResult
    func restore(_ items: [SavedItem]) -> Int {
        changeCount += 1
        restoredHistory.append(items)
        hasItems = !items.isEmpty
        return changeCount
    }
    func copy(_ text: String) {
        changeCount += 1
        plainText = text
        hasItems = true
    }
    func writeClip(_ clip: ClipPayload) -> Int? {
        changeCount += 1
        return changeCount
    }
    func hasAnyItemWithTypes() -> Bool { hasItems }
    func readPlainTextAndTypes() -> (text: String?, types: [String]) { (plainText, types) }
}

@MainActor
private final class ScriptedSelectionReader: SelectionReading {
    var nextResult: SelectionRead = .miss(.unavailable)
    var callCount = 0
    var holdResult = false
    private var pendingDone: (@MainActor (SelectionRead) -> Void)?

    func read(front: FrontApp, allowCopy: Bool, done: @escaping @MainActor (SelectionRead) -> Void) {
        callCount += 1
        if holdResult {
            pendingDone = done
        } else {
            done(nextResult)
        }
    }

    func deliverHeld(_ result: SelectionRead) {
        let cb = pendingDone
        pendingDone = nil
        cb?(result)
    }
}

@Suite("Selection")
@MainActor
struct SelectionTests {
    @Test func turkishFlagFollowsPreferredLanguages() {
        #expect(prefersTurkishCase(languages: ["en-US", "tr-TR"]))
        #expect(prefersTurkishCase(languages: ["az-Latn"]))
        #expect(!prefersTurkishCase(languages: ["en-US", "de-DE"]))
    }

    @Test func axRouteReadsAndEnforcesGuards() async {
        let source = FakeAXSource()
        source.result = .text("hello world", editable: true)
        var trusted = true
        var secure = false
        let reader = AXSelectionReader(
            source: source,
            ownPid: { 999 },
            isTrusted: { trusted },
            isSecureInput: { secure }
        )

        func run(_ pid: pid_t) async -> SelectionRead {
            await withCheckedContinuation { cont in
                reader.read(front: FrontApp(pid: pid, name: "TextEdit")) { cont.resume(returning: $0) }
            }
        }

        #expect(await run(999) == .miss(.ownApp))
        #expect(source.askedPids.isEmpty)

        trusted = false
        #expect(await run(42) == .miss(.noAccess))
        trusted = true

        secure = true
        #expect(await run(42) == .miss(.secure))
        secure = false

        #expect(await run(42) == .text("hello world", route: .ax, editable: true))
        #expect(source.askedPids == [42])

        source.result = .text("read only", editable: false)
        #expect(await run(42) == .text("read only", route: .ax, editable: false))

        source.result = .miss(.nothingSelected)
        #expect(await run(42) == .miss(.nothingSelected))

        source.result = .miss(.multiple)
        #expect(await run(42) == .miss(.multiple))

        source.result = .miss(.tooLong)
        #expect(await run(42) == .miss(.tooLong))
    }

    @Test func copyRouteGuardsAndImmediateRestoreWithHold() {
        let pb = SelectionPasteboardFake()
        let guardState = PasteboardGuard(pasteboard: pb)
        let poster = FakePoster()
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let access = FakeAccess(granted: false)
        let gate = PostEventGate(access: access)
        let scheduler = ManualScheduler()
        var secure = false
        let copy = CopySelectionReader(
            pasteboard: pb,
            guardState: guardState,
            poster: poster,
            layout: layout,
            gate: gate,
            scheduler: scheduler,
            isSecureInput: { secure }
        )

        // No post grant -> 0 posts, fallback miss.
        var got: SelectionRead?
        copy.read { got = $0 }
        #expect(got == .miss(.unavailable))
        #expect(poster.posted.isEmpty)

        // Secure input -> 0 posts, .secure.
        access.granted = true
        secure = true
        copy.read { got = $0 }
        #expect(got == .miss(.secure))
        #expect(poster.posted.isEmpty)
        secure = false

        // Reads blocked -> 0 posts, .readsBlocked.
        pb.accessBehavior = PasteboardBehavior.ask
        copy.read { got = $0 }
        #expect(got == .miss(.readsBlocked))
        #expect(poster.posted.isEmpty)
        pb.accessBehavior = PasteboardBehavior.alwaysAllow

        // Oversized clipboard -> 0 posts, .clipboardTooBig.
        pb.savedItems = nil
        copy.read { got = $0 }
        #expect(got == .miss(.clipboardTooBig))
        #expect(poster.posted.isEmpty)
        pb.savedItems = [SavedItem(entries: [(NSPasteboard.PasteboardType.string.rawValue, Data("orig".utf8))])]

        // Happy path: copy moves count twice (clear then declare), settles after 2 polls, restores immediately.
        var metrics: CopyProbeMetrics?
        copy.onMetrics = { metrics = $0 }
        got = nil
        copy.read { got = $0 }
        #expect(guardState.holdsPasteboard)
        #expect(!poster.posted.isEmpty)

        // Move 1: clear (no items).
        pb.changeCount += 1
        pb.hasItems = false
        scheduler.advance(by: .milliseconds(5))
        #expect(got == nil)
        #expect(guardState.holdsPasteboard)

        // Move 2: declare string item.
        pb.changeCount += 1
        pb.hasItems = true
        pb.plainText = "copied text"
        pb.types = [NSPasteboard.PasteboardType.string.rawValue]
        scheduler.advance(by: .milliseconds(5))
        // Two steady polls to settle.
        scheduler.advance(by: .milliseconds(5))
        scheduler.advance(by: .milliseconds(5))

        #expect(got == .text("copied text", route: .copy, editable: nil))
        #expect(!guardState.holdsPasteboard)
        #expect(metrics?.moves == 2)
        #expect(metrics?.restored == true)
        #expect(pb.restoredHistory.count == 1)
        #expect(pb.restoredHistory[0][0].entries.contains { $0.type == ClipMarkers.own })
        #expect(guardState.isOwnWrite(pb.changeCount))
    }

    @Test func copyRouteDropsConcealedAndHandlesLateCopy() {
        let pb = SelectionPasteboardFake()
        let guardState = PasteboardGuard(pasteboard: pb)
        let poster = FakePoster()
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let gate = PostEventGate(access: FakeAccess(granted: true))
        let scheduler = ManualScheduler()
        let copy = CopySelectionReader(
            pasteboard: pb,
            guardState: guardState,
            poster: poster,
            layout: layout,
            gate: gate,
            scheduler: scheduler,
            isSecureInput: { false }
        )

        // Concealed copy is dropped as .secure and still restores.
        var got: SelectionRead?
        copy.read { got = $0 }
        pb.changeCount += 1
        pb.hasItems = true
        pb.plainText = "secret"
        pb.types = [NSPasteboard.PasteboardType.string.rawValue, ClipMarkers.concealed]
        for _ in 0..<4 { scheduler.advance(by: .milliseconds(5)) }
        #expect(got == .miss(.secure))
        #expect(pb.restoredHistory.count == 1)

        // Late copy: nothing until after 250 ms deadline -> copyTimeout delivered, hold stays until late copy settles.
        var metrics: CopyProbeMetrics?
        copy.onMetrics = { metrics = $0 }
        got = nil
        copy.read { got = $0 }
        for _ in 0..<50 { scheduler.advance(by: .milliseconds(5)) }
        #expect(got == .miss(.copyTimeout))
        #expect(guardState.holdsPasteboard)

        pb.changeCount += 1
        pb.hasItems = true
        pb.plainText = "late"
        pb.types = [NSPasteboard.PasteboardType.string.rawValue]
        for _ in 0..<4 { scheduler.advance(by: .milliseconds(5)) }
        #expect(!guardState.holdsPasteboard)
        #expect(metrics?.late == true)
        #expect(metrics?.restored == true)
        #expect(pb.restoredHistory.count == 2)
    }

    @Test func copyRouteTakesOverPendingPasteRestore() {
        let pb = SelectionPasteboardFake()
        let guardState = PasteboardGuard(pasteboard: pb)
        let poster = FakePoster()
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let gate = PostEventGate(access: FakeAccess(granted: true))
        let scheduler = ManualScheduler()
        let paster = EventPaster(
            services: PasteServices(
                pasteboard: pb, poster: poster, layout: layout, gate: gate,
                scheduler: scheduler, probe: nil, log: RecordingLogSink()
            ),
            guardState: guardState
        )
        let copy = CopySelectionReader(
            pasteboard: pb,
            guardState: guardState,
            poster: poster,
            layout: layout,
            gate: gate,
            scheduler: scheduler,
            isSecureInput: { false }
        )

        // Start a temporary paste (saves "orig", writes "pasted").
        paster.paste("pasted", restore: true)
        // 100 ms into its 300 ms restore wait, run copy route.
        scheduler.advance(by: .milliseconds(100))
        var got: SelectionRead?
        copy.read { got = $0 }
        pb.changeCount += 1
        pb.hasItems = true
        pb.plainText = "next"
        pb.types = [NSPasteboard.PasteboardType.string.rawValue]
        for _ in 0..<4 { scheduler.advance(by: .milliseconds(5)) }

        #expect(got == .text("next", route: .copy, editable: nil))
        #expect(pb.restoredHistory.count == 1)
        // Restored item is "orig" (from before the paste), not "pasted"!
        let restoredText = pb.restoredHistory[0][0].entries.first {
            $0.type == NSPasteboard.PasteboardType.string.rawValue
        }?.data
        #expect(restoredText == Data("orig".utf8))
    }

    @Test func entryOneReadAtATimeCeilingAndNotEditableFlag() {
        let reader = ScriptedSelectionReader()
        let store = FakeTextStore()
        let scheduler = ManualScheduler()
        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            turkishPreferred: { true }
        )

        var opened: TextScopeState?
        entry.onOpenScope = { state, _ in opened = state }

        // Not-editable selection sets both .turkish and .notEditable flags.
        reader.nextResult = .text("hello world", route: .ax, editable: false)
        entry.openSelectedText(front: FrontApp(pid: 10, name: "Safari"), origin: .hotkey)
        #expect(store.calls.count == 1)
        #expect(store.calls[0].flags == [.turkish, .notEditable])
        #expect(opened?.source == .selection)
        #expect(opened?.fallbackHeader == HomeLayout.fallbackHeader("hello world"))

        // Hung read: second call is dropped, ceiling opens with notAnswering, late delivery ignored.
        reader.holdResult = true
        opened = nil
        entry.openSelectedText(front: FrontApp(pid: 10, name: "Hung"), origin: .hotkey)
        entry.openSelectedText(front: FrontApp(pid: 10, name: "Hung"), origin: .hotkey)
        #expect(entry.droppedReads == 1)
        scheduler.advance(by: SelectionEntry.readCeiling)
        #expect(opened?.emptyMessage == SelectionEntry.missMessage(.notAnswering))
        reader.deliverHeld(.text("too late", route: .ax, editable: true))
        #expect(store.calls.count == 1)
    }

    @Test func entryHistoryFallbackRunsOffMainAndClearsIfLeft() async {
        let reader = ScriptedSelectionReader()
        reader.nextResult = .miss(.nothingSelected)
        let store = FakeTextStore()
        let scheduler = ManualScheduler()
        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            turkishPreferred: { false }
        )
        var opened: TextScopeState?
        entry.onOpenScope = { state, _ in opened = state }

        entry.openSelectedText(front: FrontApp(pid: 10, name: "TextEdit"), origin: .hotkey)
        #expect(opened?.source == .clipboardHistory)
        #expect(opened?.headerTitle == "Text from Clipboard History")
        #expect(opened?.fallbackHeader == SelectionEntry.clipboardFallbackHeader)

        // Wait briefly for the off-main queue to execute setTextInput.
        try? await Task.sleep(for: .milliseconds(50))
        #expect(store.calls.count == 1)
        #expect(store.calls[0].source == .clipboardHistory)
        #expect(store.setOnMainThread == false)
    }

    @Test func entryUnansweredMissNeverUsesHistory() {
        let reader = ScriptedSelectionReader()
        let store = FakeTextStore()
        let scheduler = ManualScheduler()
        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            turkishPreferred: { false }
        )
        var opened: TextScopeState?
        entry.onOpenScope = { state, _ in opened = state }

        for miss: SelectionMiss in [
            .unavailable, .notAnswering, .copyTimeout, .noText, .readsBlocked, .clipboardTooBig,
        ] {
            opened = nil
            reader.nextResult = .miss(miss)
            entry.openSelectedText(front: FrontApp(pid: 10, name: "App"), origin: .hotkey)
            #expect(opened?.emptyMessage == SelectionEntry.missMessage(miss))
        }
        #expect(store.calls.isEmpty)
    }

    @Test func textScopeDeliversRowsOnEmptyQuery() {
        let fixture = SessionFixture()
        fixture.session.enter(.text)
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["UPPER CASE", "snake_case"]))
        #expect(fixture.session.block?.count == 2)
    }

    @Test func copyRouteFromOpenPanelDoesNotCancelOwnRead() async throws {
        let fixture = ControllerFixture()
        fixture.controller.show()
        #expect(fixture.controller.isShown)

        let pb = SelectionPasteboardFake()
        let guardState = PasteboardGuard(pasteboard: pb)
        let poster = FakePoster()
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let gate = PostEventGate(access: FakeAccess(granted: true))
        let scheduler = ManualScheduler()
        let copy = CopySelectionReader(
            pasteboard: pb,
            guardState: guardState,
            poster: poster,
            layout: layout,
            gate: gate,
            scheduler: scheduler,
            isSecureInput: { false }
        )
        let ax = AXSelectionReader(
            source: StubAXSource(result: .miss(.unavailable)),
            ownPid: { 1 },
            isTrusted: { true },
            isSecureInput: { false }
        )
        let reader = SelectionReader(ax: ax, copy: copy)
        let store = FakeTextStore()
        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            turkishPreferred: { false }
        )
        entry.copyFallbackEnabled = true
        fixture.controller.onCancelSelection = { entry.cancel() }
        reader.prepareForCopy = { _, proceed in
            fixture.controller.hide(.action, cancelSelection: false)
            proceed(true)
        }
        var opened: TextScopeState?
        entry.onOpenScope = { state, _ in opened = state }

        entry.openSelectedText(front: FrontApp(pid: 42, name: "TextEdit"), origin: .panel)
        #expect(await eventually { guardState.holdsPasteboard })
        pb.changeCount += 1
        pb.hasItems = true
        pb.plainText = "from open panel"
        pb.types = [NSPasteboard.PasteboardType.string.rawValue]
        for _ in 0..<4 { scheduler.advance(by: .milliseconds(5)) }

        #expect(opened?.source == .selection)
        #expect(store.calls.last?.text == "from open panel")
    }

    @Test func overlappingCopyRouteKeepsOriginalClipboardAndHold() {
        let pb = SelectionPasteboardFake()
        pb.savedItems = [
            SavedItem(entries: [
                (type: NSPasteboard.PasteboardType.string.rawValue, data: Data("original".utf8))
            ])
        ]
        let guardState = PasteboardGuard(pasteboard: pb)
        let poster = FakePoster()
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let gate = PostEventGate(access: FakeAccess(granted: true))
        let scheduler = ManualScheduler()
        let copy = CopySelectionReader(
            pasteboard: pb,
            guardState: guardState,
            poster: poster,
            layout: layout,
            gate: gate,
            scheduler: scheduler,
            isSecureInput: { false }
        )

        var firstResult: SelectionRead?
        copy.read { firstResult = $0 }
        // Advance to 250ms copyDeadline so first read times out and stays in its 1s late-copy hold.
        for _ in 0..<50 { scheduler.advance(by: .milliseconds(5)) }
        #expect(firstResult == .miss(.copyTimeout))
        #expect(guardState.holdsPasteboard)

        // Start a second copy read during the first read's hold window.
        var secondResult: SelectionRead?
        copy.read { secondResult = $0 }
        #expect(guardState.holdsPasteboard)

        pb.changeCount += 1
        pb.hasItems = true
        pb.plainText = "second"
        pb.types = [NSPasteboard.PasteboardType.string.rawValue]
        for _ in 0..<4 { scheduler.advance(by: .milliseconds(5)) }

        #expect(secondResult == .text("second", route: .copy, editable: nil))
        #expect(!guardState.holdsPasteboard)
        #expect(pb.restoredHistory.count == 1)
        let restoredText = pb.restoredHistory[0][0].entries
            .first { $0.type == NSPasteboard.PasteboardType.string.rawValue }
            .flatMap { String(data: $0.data, encoding: .utf8) }
        #expect(restoredText == "original")

        // Advancing past the first poll's original 1s hold limit must not restore again.
        for _ in 0..<200 { scheduler.advance(by: .milliseconds(5)) }
        #expect(pb.restoredHistory.count == 1)
        #expect(!guardState.holdsPasteboard)
    }

    @Test func copyTimeoutEmitsPostedTrueInMetricsAndProbe() async throws {
        let scratch = Scratch("selection-probe-copy-timeout")
        let timingFile = scratch.url.appendingPathComponent("timing.log")
        let probe = TimingProbe(file: timingFile)

        let pb = SelectionPasteboardFake()
        let guardState = PasteboardGuard(pasteboard: pb)
        let poster = FakePoster()
        let layout = KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none)
        let gate = PostEventGate(access: FakeAccess(granted: true))
        let scheduler = ManualScheduler()
        let copy = CopySelectionReader(
            pasteboard: pb,
            guardState: guardState,
            poster: poster,
            layout: layout,
            gate: gate,
            scheduler: scheduler,
            isSecureInput: { false }
        )
        let ax = AXSelectionReader(
            source: StubAXSource(result: .miss(.unavailable)),
            ownPid: { 1 },
            isTrusted: { true },
            isSecureInput: { false }
        )
        let reader = SelectionReader(ax: ax, copy: copy)
        let store = FakeTextStore()
        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            turkishPreferred: { false },
            probe: probe
        )
        entry.copyFallbackEnabled = true
        copy.onMetrics = { [weak entry] m in entry?.recordCopyMetrics(m) }

        var opened: TextScopeState?
        entry.onOpenScope = { state, _ in opened = state }

        entry.openSelectedText(front: FrontApp(pid: 99, name: "BusyApp"), origin: .hotkey)
        #expect(await eventually { guardState.holdsPasteboard })
        for _ in 0..<50 { scheduler.advance(by: .milliseconds(5)) }

        #expect(opened?.emptyMessage == SelectionEntry.missMessage(.copyTimeout))
        let log = try String(contentsOf: timingFile, encoding: .utf8)
        #expect(log.contains("selection route=copy result=copy_timeout"))
        #expect(log.contains("post=1"))
    }

    @Test func staleHistoryLoadDoesNotClobberNewerSelection() async {
        let reader = ScriptedSelectionReader()
        let store = FakeTextStore()
        let scheduler = ManualScheduler()
        let historyQueue = DispatchQueue(label: "test.selection.stale.history")
        let gate = DispatchSemaphore(value: 0)
        historyQueue.async { gate.wait() }

        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            queue: historyQueue,
            turkishPreferred: { false }
        )

        // Start a history fallback while the background queue is blocked.
        reader.nextResult = .miss(.nothingSelected)
        entry.openSelectedText(front: FrontApp(pid: 10, name: "App"), origin: .hotkey)

        // Supersede with a fresh selection before the history load even runs.
        entry.cancel()
        reader.nextResult = .text("fresh", route: .ax, editable: true)
        entry.openSelectedText(front: FrontApp(pid: 10, name: "App"), origin: .hotkey)
        #expect(store.calls.count == 1)
        #expect(store.calls[0].text == "fresh")

        // Unblock the stale history queue and let any callbacks settle.
        gate.signal()
        try? await Task.sleep(for: .milliseconds(50))
        #expect(store.calls.count == 1)
        #expect(store.calls[0].text == "fresh")
        #expect(store.clears == 0)
    }

    @Test func staleHistoryLoadDoesNotWipeNewerHistorySession() async {
        let reader = ScriptedSelectionReader()
        let store = FakeTextStore()
        let scheduler = ManualScheduler()
        let historyQueue = DispatchQueue(label: "test.selection.stale.history2")
        let gate = DispatchSemaphore(value: 0)
        historyQueue.async { gate.wait() }

        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: scheduler,
            queue: historyQueue,
            turkishPreferred: { false }
        )

        // Task 1: clipboard-history fallback queued while the queue is blocked.
        reader.nextResult = .miss(.nothingSelected)
        entry.openSelectedText(front: FrontApp(pid: 10, name: "App"), origin: .hotkey)

        // Cancel task 1 and start task 3 (also clipboard-history).
        entry.cancel()
        entry.openSelectedText(front: FrontApp(pid: 10, name: "App"), origin: .hotkey)

        // Unblock the serial queue: task 1 skips setTextInput (stale token), task 3 runs and owns core.
        gate.signal()
        #expect(await eventually { store.calls.count == 1 })
        try? await Task.sleep(for: .milliseconds(30))
        #expect(store.calls.count == 1)
        #expect(store.calls[0].source == .clipboardHistory)
        #expect(store.clears == 0)
    }

    @Test func overtakingReadOrLeavingTextScopeCancelsAndClears() {
        let fixture = ControllerFixture()
        var cancelled = 0
        fixture.controller.onCancelSelection = { cancelled += 1 }

        // Overtaking an in-flight read with plain toggle() -> show() cancels it.
        fixture.controller.toggle()
        #expect(cancelled == 1)

        // Leaving .text directly into .files clears text-scope state and cancels.
        fixture.controller.openTextScope(
            TextScopeState(source: .selection, fallbackHeader: "Use \"foo\" with…"),
            front: FrontApp(pid: 10, name: "App")
        )
        #expect(fixture.controller.textScopeState.fallbackHeader != nil)
        fixture.controller.enter(.files, carrying: "foo")
        #expect(fixture.session.scope == .files)
        #expect(fixture.controller.textScopeState.fallbackHeader == nil)
        #expect(cancelled >= 2)
    }

    @Test func axSelectionProbeWritesHiddenAndShownLines() async throws {
        let scratch = Scratch("selection-probe-ax")
        let timingFile = scratch.url.appendingPathComponent("timing.log")
        let scheduler = ManualScheduler()
        var services = AppServices.live()
        services.scheduler = scheduler
        let app = AppDelegate(services: services)
        app.probe = TimingProbe(file: timingFile)
        app.axProbeReader = AXSelectionReader(
            source: StubAXSource(result: .text("hello", editable: true)),
            ownPid: { 1 },
            isTrusted: { true },
            isSecureInput: { false }
        )

        // A single show press from hidden runs the AX probe before show (hidden) and after show (shown).
        app.handleLauncherHotKey(
            press: HotKeyPress(handlerTime: 0),
            frontOverride: FrontApp(pid: 10, name: "TextEdit")
        )
        scheduler.advance(by: .zero)

        #expect(
            await eventually {
                let text = (try? String(contentsOf: timingFile, encoding: .utf8)) ?? ""
                return text.contains("selection probe=hidden route=ax result=text")
                    && text.contains("selection probe=shown route=ax result=text")
            }
        )
        let log = try String(contentsOf: timingFile, encoding: .utf8)
        #expect(log.contains("selection probe=hidden route=ax result=text"))
        #expect(log.contains("selection probe=shown route=ax result=text"))
        #expect(log.contains("editable=1"))
    }
}

private final class StubAXSource: AXSelectionSource {
    let result: AXSelectionQueryResult
    init(result: AXSelectionQueryResult) { self.result = result }
    func readSelection(pid _: pid_t, timeoutSeconds _: Float, maxBytes _: Int) -> AXSelectionQueryResult { result }
}

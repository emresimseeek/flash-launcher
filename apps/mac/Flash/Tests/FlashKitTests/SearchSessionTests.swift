import AppKit
import FlashCore
import Testing

@testable import FlashKit

private func notFound() -> FlashError {
    FlashError(kind: .notFound, message: "no such row")
}

@MainActor
@Suite struct SearchSessionTests {
    @Test func typingSendsOneSearchPerChange() {
        let fixture = SessionFixture()
        for text in ["s", "sa", "saf", "sa"] {
            fixture.type(text)
        }
        #expect(fixture.core.searches == ["s", "sa", "saf", "sa"])
        #expect(fixture.session.latestQueryNo == 4)
    }

    /// In the files scope a key while rows are on screen only sends the search: the rows stay until
    /// its block arrives, and a reload in between would redraw them and hold up that block.
    @Test func filesScopeKeyWithRowsShownReloadsOnlyWhenItsBlockArrives() {
        let fixture = SessionFixture()
        fixture.session.enter(.files)
        let entered = fixture.recorder.reloads
        fixture.type("n")
        #expect(fixture.recorder.reloads == entered + 1, "nothing is on screen yet, so the first key reloads")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["notes.txt"]))
        #expect(fixture.recorder.reloads == entered + 2)
        fixture.type("no")
        #expect(fixture.core.searches == ["n", "no"])
        #expect(fixture.recorder.reloads == entered + 2, "the shown rows wait for the new block")
        #expect(fixture.session.block?.row(at: 0)?.title == "notes.txt")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["notes.txt", "now.md"]))
        #expect(fixture.recorder.reloads == entered + 3)
        // Clearing the field shows the index state at once, with no search.
        fixture.type("")
        #expect(fixture.recorder.reloads == entered + 4)
        #expect(fixture.core.searches == ["n", "no"])
        // The root scope keeps its reload per key.
        fixture.session.leaveScope()
        let root = fixture.recorder.reloads
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["Safari"]))
        fixture.type("sa")
        #expect(fixture.recorder.reloads == root + 3)
    }

    @Test func onlyTheLatestQueryIsShown() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.type("sa")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Old"]))
        #expect(fixture.session.block == nil)
        fixture.session.deliver(FakeBlock(queryNo: 2, titles: ["Safari"]))
        #expect(fixture.session.block?.row(at: 0)?.title == "Safari")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Late"]))
        #expect(fixture.session.block?.row(at: 0)?.title == "Safari")
    }

    @Test func replacingResultsReleasesTheOldBlock() async throws {
        let scratch = Scratch("release-block")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        try core.appsSync(try appsSmall())
        weak var first: ResultBlock?
        do {
            let session = SearchSession(
                core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
            box.session = session
            session.textChanged("s")
            #expect(await eventually { session.block != nil })
            first = (session.block as? CoreRowBlock)?.block
            #expect(first != nil)
            let firstQuery = session.latestQueryNo
            session.textChanged("sa")
            #expect(await eventually { (session.block?.queryNo ?? 0) > firstQuery })
            #expect(first == nil)
            session.clear()
        }
    }

    @Test func secondBlockOfTheSameQueryKeepsTheSelection() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, titles: ["A", "B", "C"]))
        fixture.session.moveSelection(by: 2)
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 2, titles: ["A", "B", "C", "D"]))
        #expect(fixture.session.selection == 2)
        // A new typed query starts at row 0.
        fixture.type("sa")
        fixture.session.deliver(FakeBlock(queryNo: 2, titles: ["A", "B", "C"]))
        #expect(fixture.session.selection == 0)
    }

    @Test func resultsStaleReRunsTheVisibleQuery() {
        let fixture = SessionFixture()
        fixture.type("saf")
        fixture.session.resultsStale(visible: true)
        #expect(fixture.core.searches == ["saf", "saf"])
        // Hidden: nothing to refresh (the query was cleared on hide).
        fixture.session.resultsStale(visible: false)
        fixture.session.clear()
        fixture.session.resultsStale(visible: true)
        #expect(fixture.core.searches.count == 2)
    }

    @Test func staleReRunKeepsTheSelection() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B", "C", "D"]))
        fixture.session.moveSelection(by: 3)
        fixture.session.resultsStale(visible: true)
        fixture.session.deliver(FakeBlock(queryNo: 2, titles: ["A", "B"]))
        #expect(fixture.session.selection == 1)
    }

    /// A stale event before a typed query's first block re-runs a query that never showed rows:
    /// it starts at row 0 like any typed query, and a waiting Enter opens row 0.
    @Test func staleReRunBeforeTheFirstBlockStartsAtRowZero() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B", "C", "D"]))
        fixture.session.moveSelection(by: 3)
        fixture.type("sa")
        fixture.session.activate()
        #expect(fixture.session.hasPendingEnter)
        fixture.session.resultsStale(visible: true)
        fixture.session.deliver(FakeBlock(queryNo: 3, titles: ["W", "X", "Y", "Z"]))
        #expect(fixture.session.selection == 0)
        #expect(fixture.core.state.withLock { $0.activations.map(\.row) } == [0])
    }

    /// Two stale events in a row after the block arrived still keep the selection.
    @Test func repeatedStaleReRunsKeepTheSelection() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B", "C", "D"]))
        fixture.session.moveSelection(by: 2)
        fixture.session.resultsStale(visible: true)
        fixture.session.resultsStale(visible: true)
        fixture.session.deliver(FakeBlock(queryNo: 3, titles: ["A", "B", "C", "D"]))
        #expect(fixture.session.selection == 2)
    }

    @Test func emptyQueryShowsNoListInCompactMode() {
        let fixture = SessionFixture()
        fixture.session.isExpanded = false
        fixture.type("   ")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: []))
        #expect(fixture.session.rowCount == 0)
        #expect(fixture.session.block == nil)
        #expect(!fixture.session.showsNoResults)
        let controller = ControllerFixture()
        controller.session.isExpanded = false
        controller.controller.show()
        #expect(controller.controller.content.content == .searchOnly)
        #expect(controller.core.homeCalls == 0, "compact mode builds no empty window")
    }

    @Test func noResultsShowsThePlaceholder() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "zzzz"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: []))
        #expect(fixture.session.showsNoResults)
        #expect(fixture.controller.content.content == .message)
        #expect(fixture.controller.content.message.stringValue == "No results")
        // Enter does nothing.
        fixture.session.activate()
        #expect(fixture.core.state.withLock { $0.activations.isEmpty })
    }

    @Test func arrowKeysMoveSelectionWithinBounds() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B", "C"]))
        #expect(!fixture.session.moveSelection(by: -1))
        #expect(fixture.session.selection == 0)
        fixture.session.moveSelection(by: 1)
        fixture.session.moveSelection(by: 1)
        #expect(!fixture.session.moveSelection(by: 1))
        #expect(fixture.session.selection == 2)
        #expect(fixture.recorder.moves.map(\.1) == ["B", "C"])
    }

    @Test func mouseSelectionThenEnterActivatesClickedRow() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B", "C"]))
        // A click selects the row in the table; the delegate copies it into the session.
        let line = fixture.controller.layout.line(ofRow: 2) ?? -1
        fixture.controller.content.table.selectRowIndexes(IndexSet(integer: line), byExtendingSelection: false)
        fixture.controller.tableViewSelectionDidChange(Notification(name: NSTableView.selectionDidChangeNotification))
        #expect(fixture.session.selection == 2)
        fixture.session.activate()
        #expect(fixture.core.state.withLock { $0.activations.map(\.row) } == [2])
    }

    @Test func doubleClickActivatesTheClickedRow() {
        let fixture = SessionFixture()
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B"]))
        // The double action: select the clicked row, then activate.
        fixture.session.select(row: 1)
        fixture.session.activate()
        #expect(fixture.core.state.withLock { $0.activations.map(\.row) } == [1])
        // A click outside the rows changes nothing.
        fixture.session.select(row: 7)
        #expect(fixture.session.selection == 1)
    }

    @Test func enterOnAnAppRowOpensItsLaunchPath() {
        let fixture = SessionFixture()
        fixture.core.state.withLock { $0.answers = [.success(.openApp("/Applications/Safari.app"))] }
        fixture.type("saf")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Safari"]))
        fixture.session.activate()
        #expect(fixture.performer.opened == ["/Applications/Safari.app"])
        #expect(fixture.recorder.willOpen == ["/Applications/Safari.app"])
        #expect(fixture.recorder.opened.map(\.1) == [false])
    }

    @Test func enterBeforeLatestBlockActivatesTheLatestTopRow() {
        let fixture = SessionFixture()
        fixture.core.state.withLock { $0.answers = [.success(.openApp("/Applications/Safari.app"))] }
        fixture.type("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Slack", "Safari"]))
        fixture.session.moveSelection(by: 1)
        fixture.type("saf")
        fixture.session.activate()
        #expect(fixture.session.hasPendingEnter)
        #expect(fixture.performer.opened.isEmpty)
        fixture.session.deliver(FakeBlock(queryNo: 2, blockNo: 3, titles: ["Safari"]))
        let activation = fixture.core.state.withLock { $0.activations.first }
        #expect(activation?.queryNo == 2)
        #expect(activation?.blockNo == 3)
        #expect(activation?.row == 0)
        #expect(fixture.performer.opened == ["/Applications/Safari.app"])
        #expect(!fixture.session.hasPendingEnter)
    }

    @Test func enterRacingDeliveredBlockIsNotSwallowed() {
        let fixture = SessionFixture()
        let session = fixture.session
        fixture.type("saf")
        session.deliver(FakeBlock(queryNo: 1, blockNo: 1, titles: ["Safari"]))
        fixture.core.state.withLock {
            $0.answers = [.failure(notFound()), .success(.openApp("/Applications/Safari.app"))]
        }
        // The slow block of the same query lands between the read and the call.
        let newer = FakeBlock(queryNo: 1, blockNo: 2, titles: ["Safari", "Safari Technology Preview"])
        fixture.core.onActivate.withLock { hook in
            hook = { MainActor.assumeIsolated { session.deliver(newer) } }
        }
        session.activate()
        fixture.core.onActivate.withLock { $0 = nil }
        let blocks = fixture.core.state.withLock { $0.activations.map(\.blockNo) }
        #expect(blocks == [1, 2])
        #expect(fixture.performer.opened == ["/Applications/Safari.app"])
    }

    @Test func enterOnAStaleBlockReSearchesAndActivatesTheFreshRow() {
        let fixture = SessionFixture()
        fixture.type("saf")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Safari"]))
        fixture.core.state.withLock {
            $0.answers = [.failure(notFound()), .success(.openApp("/Applications/Safari.app"))]
        }
        fixture.session.activate()
        #expect(fixture.session.hasPendingEnter)
        #expect(fixture.core.searches == ["saf", "saf"])
        fixture.session.deliver(FakeBlock(queryNo: 2, titles: ["Safari"]))
        #expect(fixture.performer.opened == ["/Applications/Safari.app"])
    }

    @Test func pendingEnterExpiresAfter500ms() {
        let fixture = SessionFixture()
        fixture.type("saf")
        fixture.session.activate()
        #expect(fixture.session.hasPendingEnter)
        fixture.scheduler.advance(by: .milliseconds(499))
        #expect(fixture.session.hasPendingEnter)
        fixture.scheduler.advance(by: .milliseconds(1))
        #expect(!fixture.session.hasPendingEnter)
        #expect(fixture.log.count { $0.contains("Enter dropped") } == 1)
        // A block after the wait opens nothing.
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Safari"]))
        #expect(fixture.core.state.withLock { $0.activations.isEmpty })
    }

    @Test func typingClearsPendingEnter() {
        let fixture = SessionFixture()
        fixture.type("sa")
        fixture.session.activate()
        #expect(fixture.session.hasPendingEnter)
        fixture.type("saf")
        #expect(!fixture.session.hasPendingEnter)
        fixture.session.deliver(FakeBlock(queryNo: 2, titles: ["Safari"]))
        #expect(fixture.core.state.withLock { $0.activations.isEmpty })
    }

    @Test func openApplicationErrorSetsStatusUntilNextSuccessfulOpen() async throws {
        let scratch = Scratch("open-error")
        let harness = DelegateHarness(scratch: scratch)
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        controller.onOpenResult?("/Applications/Missing.app", CocoaError(.fileNoSuchFile))
        #expect(await eventually { delegate.model.openError != nil })
        #expect(delegate.model.statusLine == StatusText.appCouldNotOpen)
        controller.onOpenResult?("/Applications/Safari.app", nil)
        #expect(delegate.model.openError == nil)
        #expect(delegate.model.statusLine == nil)
        delegate.shutdown()
    }

    @Test func hideClearsQueryAndSelectionThenPrefetchesHome() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["A", "B"]))
        fixture.session.moveSelection(by: 1)
        weak var typed = fixture.session.block
        fixture.controller.hide(.escape)
        #expect(fixture.session.text.isEmpty)
        #expect(fixture.session.selection == 0)
        #expect(fixture.controller.content.field.stringValue.isEmpty)
        #expect(typed == nil, "the typed query's block is released at the hide")
        // The next main-loop turn builds the empty window, the one block held while hidden.
        let before = fixture.core.homeCalls
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == before + 1)
        #expect(fixture.session.showsHome)
        #expect(fixture.controller.content.table.numberOfRows == fixture.controller.layout.lines.count)
        // A late block of the old query after the hide is dropped.
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Late"]))
        #expect(fixture.session.showsHome)
    }

    @Test func hotkeyWhileVisibleHides() {
        let fixture = ControllerFixture()
        fixture.controller.toggle(press: HotKeyPress(handlerTime: 1))
        #expect(fixture.controller.isShown)
        fixture.controller.toggle(press: HotKeyPress(handlerTime: 2))
        #expect(!fixture.controller.isShown)
        #expect(fixture.controller.lastHideReason == .toggle)
        #expect(fixture.presenter.shows == 1)
        #expect(fixture.presenter.hides == 1)
    }

    @Test func matchesBecomeBoldRangesAndOutOfRangeIsIgnored() throws {
        let text = attributedTitle("Sistem Ayarları", matches: [0..<3, 7..<10, 14..<40, -1..<2])
        func weight(at index: Int) -> NSFont? {
            text.attribute(.font, at: index, effectiveRange: nil) as? NSFont
        }
        let regular = try #require(weight(at: 4))
        let bold = try #require(weight(at: 0))
        #expect(bold != regular)
        #expect(weight(at: 8) == bold)
        #expect(weight(at: 12) == regular)
        // The range past the end and the negative one are ignored.
        #expect(weight(at: 14) == regular)
        #expect(text.string == "Sistem Ayarları")
    }
}

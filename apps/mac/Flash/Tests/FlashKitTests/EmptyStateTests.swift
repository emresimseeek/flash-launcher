import AppKit
import FlashCore
import Testing

@testable import FlashKit

private func homeRows() -> [ResultRow] {
    [
        ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind),
        ResultRow(title: "Lock Screen", iconKey: "system.lock", kind: ResultRow.commandKind),
        ResultRow(title: "Mail", iconKey: "com.apple.mail", kind: ResultRow.appKind),
    ]
}

@MainActor
private func homeFixture(pinned: Int = 2, suggested: Int = 1) -> ControllerFixture {
    let fixture = ControllerFixture()
    fixture.core.state.withLock {
        $0.homeRows = homeRows()
        $0.homeSections = HomeSections(flashRows: 0, pinned: pinned, suggested: suggested)
        $0.itemKeys = ["apps:com.apple.Safari", "commands:system.lock", "apps:com.apple.mail"]
        $0.pins = ["apps:com.apple.Safari", "commands:system.lock"]
    }
    return fixture
}

@MainActor
@Suite struct EmptyStateTests {
    @Test func homeLayoutMapsSectionsToRowsAndHeaders() {
        let layout = HomeLayout(rowCount: 5, sections: HomeSections(flashRows: 1, pinned: 2, suggested: 2))
        #expect(layout.lines == [.row(0), .header("Pinned"), .row(1), .row(2), .header("Suggested"), .row(3), .row(4)])
        #expect(layout.line(ofRow: 3) == 5)
        #expect(layout.row(atLine: 1) == nil)
        #expect(layout.section(ofRow: 0) == .flash && layout.section(ofRow: 2) == .pinned)
        #expect(layout.section(ofRow: 4) == .suggested)
        // A part without rows draws no header.
        let pinsOnly = HomeLayout(rowCount: 2, sections: HomeSections(flashRows: 0, pinned: 2, suggested: 0))
        #expect(pinsOnly.lines == [.header("Pinned"), .row(0), .row(1)])
        // A search block is its rows.
        #expect(HomeLayout(rowCount: 2, sections: nil).lines == [.row(0), .row(1)])
    }

    @Test func arrowsSkipHeaders() {
        let fixture = homeFixture()
        fixture.controller.show()
        #expect(fixture.session.showsHome)
        #expect(fixture.controller.content.table.selectedRow == 1, "line 0 is the Pinned header")
        fixture.session.moveSelection(by: 1)
        #expect(fixture.controller.content.table.selectedRow == 2)
        fixture.session.moveSelection(by: 1)
        #expect(fixture.controller.content.table.selectedRow == 4, "the Suggested header is skipped")
        #expect(!fixture.controller.tableView(fixture.controller.content.table, shouldSelectRow: 0))
        #expect(!fixture.controller.tableView(fixture.controller.content.table, shouldSelectRow: 3))
        // The first header sits on the list padding; a later one adds the section gap above its text.
        let table = fixture.controller.content.table
        #expect(fixture.controller.tableView(table, heightOfRow: 0) == 20)
        #expect(fixture.controller.tableView(table, heightOfRow: 1) == PanelMetrics.rowHeight)
        #expect(fixture.controller.tableView(table, heightOfRow: 3) == CGFloat(12 + 20))
    }

    @Test func coldStartShowsSettingsRowAndHint() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock {
            $0.itemKeys = ["commands:flash.settings"]
            $0.rowActions = ["commands:flash.settings": Scripted.settingsColdStart]
        }
        fixture.controller.show()
        #expect(fixture.controller.layout.lines == [.row(0), .hint(HomeLayout.coldStartHint)])
        #expect(fixture.controller.content.content == .list)
        let hint = fixture.controller.tableView(fixture.controller.content.table, viewFor: nil, row: 1) as? HintCellView
        #expect(hint?.label.stringValue == "Pin anything with ⌘K")
        #expect(!fixture.controller.tableView(fixture.controller.content.table, shouldSelectRow: 1))
        #expect(fixture.controller.content.footerAction.stringValue == "Open Settings")
    }

    @Test func compactModeShowsSearchRowOnlyAndSkipsHome() {
        let fixture = ControllerFixture()
        fixture.session.isExpanded = false
        fixture.controller.show()
        #expect(fixture.controller.content.content == .searchOnly)
        fixture.controller.hide(.escape)
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == 0, "no prefetch in compact mode")
        // ⌘K with no selected row does nothing.
        fixture.controller.show()
        fixture.controller.panel.perform(.actions)
        #expect(!fixture.controller.actionsAreOpen)
        // Typing grows the panel as usual.
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["Safari"]))
        #expect(fixture.controller.content.content == .list)
    }

    @Test func expandedEmptyTextCallsHomeNotRootSearch() {
        let fixture = SessionFixture()
        fixture.session.textChanged("")
        #expect(fixture.core.homeCalls == 1)
        #expect(fixture.core.searches.isEmpty)
        #expect(fixture.session.showsHome)
    }

    @Test func prefetchRunsAfterHideAndOnStaleHomeUiEvents() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        let atShow = fixture.core.homeCalls
        fixture.controller.hide(.escape)
        // Three changes in one main-loop turn: one build.
        fixture.controller.homeInputsChanged()
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == atShow + 1)
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == atShow + 2)
    }

    /// The hidden prefetch after launch does the first show's one-time work: the visible rows get
    /// their views and the panel its size, while the panel stays off screen; it runs once.
    @Test func theFirstPrefetchPreparesTheFirstShowOffScreen() {
        let fixture = homeFixture()
        #expect(!fixture.controller.isFirstShowPrepared)
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.controller.isFirstShowPrepared)
        #expect(!fixture.controller.panel.isVisible, "nothing reaches the screen")
        #expect(fixture.controller.content.table.rowView(atRow: 0, makeIfNecessary: false) != nil)
        let reloads = fixture.controller.tableReloads
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        fixture.controller.show()
        #expect(fixture.controller.tableReloads == reloads, "the prepared rows are the ones shown")
    }

    @Test func showDoesNoCoreCallWhenPrefetched() {
        let fixture = ControllerFixture()
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        let calls = fixture.core.calls.count
        fixture.controller.show()
        #expect(fixture.core.calls.count == calls, "the show only orders the panel front")
        #expect(fixture.core.searches.isEmpty)
        #expect(fixture.session.showsHome)
    }

    @Test func anUnchangedEmptyWindowKeepsItsRowViewsAcrossHideAndShow() {
        let fixture = homeFixture()
        fixture.controller.show()
        let reloads = fixture.controller.tableReloads
        fixture.controller.hide(.escape)
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls >= 2, "the hide built the empty window again")
        fixture.controller.show()
        #expect(fixture.controller.tableReloads == reloads, "the same rows draw nothing new at the next show")
        #expect(fixture.controller.content.table.numberOfRows == fixture.controller.layout.lines.count)
        #expect(fixture.controller.content.table.selectedRow == 1)
    }

    /// The same lines with a changed row: the cells on screen take the new row while the panel is
    /// hidden, without a reload, and the show itself changes nothing.
    @Test func aChangedEmptyWindowUpdatesWhileHidden() throws {
        let fixture = homeFixture()
        fixture.controller.show()
        let table = fixture.controller.content.table
        fixture.controller.content.layoutSubtreeIfNeeded()
        table.layoutSubtreeIfNeeded()
        let reloads = fixture.controller.tableReloads
        fixture.controller.hide(.escape)
        fixture.core.state.withLock { $0.homeRows[2] = ResultRow(title: "Notes", iconKey: "com.apple.Notes") }
        fixture.scheduler.advance(by: .zero)
        let line = try #require(fixture.controller.layout.line(ofRow: 2))
        let cell = table.view(atColumn: 0, row: line, makeIfNecessary: false) as? ResultCellView
        #expect(cell?.textField?.stringValue == "Notes")
        #expect(!fixture.controller.tableNeedsReload)
        fixture.controller.show()
        #expect(fixture.controller.tableReloads == reloads, "the show itself reloads nothing")
    }

    @Test func anAppearanceChangeReloadsTheSameRows() {
        let fixture = homeFixture()
        fixture.controller.panel.appearance = NSAppearance(named: .aqua)
        fixture.controller.show()
        fixture.controller.hide(.escape)
        fixture.scheduler.advance(by: .zero)
        let reloads = fixture.controller.tableReloads
        // Command rows draw symbols for the appearance; nothing else in their look changes.
        fixture.controller.panel.appearance = NSAppearance(named: .darkAqua)
        fixture.controller.show()
        #expect(fixture.controller.tableReloads == reloads + 1)
    }

    /// The first key keeps the empty window's rows on screen, so they are not made again; the
    /// query's block brings a new layout, which the content refresh loads once for the delivery.
    @Test func leavingTheEmptyWindowLoadsTheTableOnce() {
        let fixture = homeFixture()
        fixture.controller.show()
        let reloads = fixture.controller.tableLoads
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        #expect(fixture.controller.tableLoads == reloads, "the kept rows are not loaded again")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["Safari", "Slack"]))
        #expect(fixture.controller.tableLoads == reloads + 1, "one load for the block's new layout")
        #expect(fixture.controller.content.table.numberOfRows == 3, "the Results header and two rows")
    }

    /// Until the first key's block arrives the session still holds the empty window's rows; shown
    /// without their headers under "Results" for a frame, they read as that query's answer.
    @Test func theFirstKeyKeepsTheEmptyWindowUntilItsSearchBlockArrives() {
        let fixture = homeFixture()
        fixture.controller.show()
        let home = fixture.controller.layout
        let shown = fixture.controller.content.content
        let table = fixture.controller.content.table
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        #expect(fixture.controller.layout == home)
        #expect(fixture.controller.content.content == shown)
        #expect(table.numberOfRows == home.lines.count)
        let header = fixture.controller.tableView(table, viewFor: nil, row: 0) as? SectionHeaderCellView
        #expect(header?.label.rawTitle == "Pinned")
        #expect(header?.label.stringValue == "Pinned")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["Safari", "Slack"]))
        // A block without parts lists its rows under a Results header line that scrolls with them.
        #expect(fixture.controller.layout.lines == [.header("Results"), .row(0), .row(1)])
        #expect(fixture.controller.content.content == .list)
        #expect(fixture.controller.content.header.isHidden)
        #expect(table.numberOfRows == 3)
        let results = fixture.controller.tableView(table, viewFor: nil, row: 0) as? SectionHeaderCellView
        #expect(results?.label.rawTitle == "Results")
        #expect(results?.label.stringValue == "Results")
    }

    @Test func aTypedQueryIsDroppedAtTheHide() {
        let fixture = homeFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: ["A"]))
        fixture.controller.hide(.escape)
        #expect(fixture.session.block == nil, "only an empty window on screen is kept until the prefetch")
    }

    @Test func prefetchFallbackCallsHomeOnShow() {
        let fixture = ControllerFixture()
        // Nothing was prefetched (the first show, or a failed prefetch): the show builds it.
        #expect(fixture.core.homeCalls == 0)
        fixture.controller.show()
        #expect(fixture.core.homeCalls == 1)
        #expect(fixture.session.showsHome)
    }

    @Test func homeRefreshKeepsTheSelectionClamped() {
        let fixture = homeFixture()
        fixture.controller.show()
        fixture.session.moveSelection(by: 2)
        #expect(fixture.session.selection == 2)
        fixture.core.state.withLock {
            $0.homeRows = Array(homeRows().prefix(2))
            $0.homeSections = HomeSections(flashRows: 0, pinned: 2, suggested: 0)
        }
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.session.selection == 1)
    }

    @Test func appInstalledWhileHiddenAppearsAfterStale() async throws {
        let scratch = Scratch("installed-while-hidden")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        try core.appsSync(try appsSmall())
        try core.setPin("apps:com.example.New", at: .max)
        let session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        box.session = session
        session.textChanged("")
        #expect(session.homeSections?.pinned == 0, "a pin of a missing app is not shown")
        let stale = box.staleEvents
        try core.appsChanged(
            added: [AppRecord(stableID: "com.example.New", name: "New App", launch: "/Applications/New App.app")],
            removed: [])
        // The real core's RESULTS_STALE, then the build the hidden panel's prefetch runs for it (its
        // wiring through the app delegate is `staleAndHomeEventsRebuildTheHiddenEmptyWindow`).
        #expect(await eventually { box.staleEvents > stale })
        session.refreshHome()
        #expect(session.homeSections?.pinned == 1)
        #expect(session.block?.row(at: 0)?.title == "New App")
        session.clear()
    }

    @Test func showReloadsRowsOnlyWhenTheyChanged() {
        let fixture = ControllerFixture()
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(!fixture.controller.tableNeedsReload, "the prefetch loaded the rows while hidden")
        fixture.controller.show()
        #expect(!fixture.controller.tableNeedsReload)
        // A switch of the system appearance while hidden makes no new block, but the icons change.
        fixture.controller.hide(.escape)
        fixture.scheduler.advance(by: .zero)
        let current = fixture.controller.content.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua])
        fixture.controller.content.appearance = NSAppearance(named: current == .darkAqua ? .aqua : .darkAqua)
        defer { fixture.controller.content.appearance = nil }
        #expect(fixture.controller.tableNeedsReload)
        fixture.controller.show()
        #expect(!fixture.controller.tableNeedsReload)
    }

    @Test func homeBlockIsTheOnlyBlockHeld() {
        let fixture = SessionFixture()
        fixture.session.textChanged("s")
        fixture.session.deliver(FakeBlock(queryNo: 1, titles: ["Safari"]))
        weak var search = fixture.session.block
        fixture.session.textChanged("")
        #expect(search == nil, "the search block went when the empty window came")
        weak let home = fixture.session.block
        fixture.session.refreshHome()
        #expect(home == nil, "a new empty-window block replaces the old one")
        #expect(fixture.session.block != nil)
    }

    @Test func panelHeightIsTheToken() {
        #expect(panelHeight(compact: false, grown: false) == PanelMetrics.height)
        #expect(panelHeight(compact: true, grown: true) == PanelMetrics.height)
        // Compact's search row alone, until its one grow.
        #expect(panelHeight(compact: true, grown: false) == 64)
    }

    @Test func homeNotFoundRehomesAndRetries() {
        let fixture = SessionFixture()
        fixture.core.state.withLock {
            $0.homeRows = homeRows()
            $0.homeSections = HomeSections(flashRows: 0, pinned: 3, suggested: 0)
            $0.answers = [.failure(FlashError(kind: .notFound, message: "gone")), .success(.system("lock"))]
        }
        fixture.session.textChanged("")
        fixture.session.moveSelection(by: 1)
        fixture.session.activate()
        #expect(fixture.core.homeCalls == 2, "built again at once, no results event to wait for")
        let rows = fixture.core.state.withLock { $0.activations.map(\.row) }
        #expect(rows == [1, 1], "the same row index of the new block")
        #expect(fixture.recorder.performed.map(\.0) == [.system("lock")])
        // A second NotFound logs and keeps the panel.
        fixture.core.state.withLock {
            $0.answers = [
                .failure(FlashError(kind: .notFound, message: "gone")),
                .failure(FlashError(kind: .notFound, message: "gone")),
            ]
        }
        fixture.session.activate()
        #expect(fixture.log.count { $0.contains("empty-window row is gone") } == 1)
    }

    /// The core answers NOT_FOUND for a superseded block and for an item that left the data alike.
    /// Retrying the same index of a rebuilt block is right only in the first case: when the item is
    /// gone, that index names its neighbour, which may be a system command.
    @Test func homeRetryNeverRunsTheNeighbourOfAGoneItem() {
        let fixture = SessionFixture()
        let rows = homeRows()
        fixture.core.state.withLock {
            $0.homeRows = rows
            $0.homeSections = HomeSections(flashRows: 0, pinned: 3, suggested: 0)
            // The first build shows Safari, Lock Screen, Mail; Safari is gone by the rebuild.
            $0.nextHomeRows = [rows, Array(rows.dropFirst())]
            $0.answers = [.failure(FlashError(kind: .notFound, message: "app")), .success(.system("lock"))]
        }
        fixture.session.textChanged("")
        fixture.session.activate()
        #expect(fixture.core.homeCalls == 2)
        #expect(fixture.core.state.withLock { $0.activations.count } == 1, "no second activate on another item")
        #expect(fixture.recorder.performed.isEmpty)
        #expect(fixture.log.count { $0.contains("empty-window row is gone") } == 1)
    }

    @Test func prefetchRechecksStateWhenItRuns() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "saf"
        fixture.textChanged()
        let before = fixture.core.homeCalls
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == before, "a typed query is never replaced")
        fixture.session.isExpanded = false
        fixture.controller.hide(.escape)
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == before, "compact mode, checked when the build runs")
    }

    @Test func clipboardScopeIsNeverReplacedByHome() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.enterClipboardScope()
        let before = fixture.core.homeCalls
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.core.homeCalls == before)
        #expect(fixture.session.scope == .clipboard)
    }

    /// Choosing Compact in settings happens while the panel is hidden and holding the empty window
    /// it showed; the next show must not list those rows.
    @Test func compactWhileHiddenDropsTheHeldEmptyWindow() {
        let fixture = homeFixture()
        fixture.controller.show()
        #expect(fixture.controller.content.content == .list)
        #expect(
            fixture.controller.layout.lines == [.header("Pinned"), .row(0), .row(1), .header("Suggested"), .row(2)])
        fixture.controller.hide(.action)
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.session.block != nil, "the prefetch holds the next empty window")
        fixture.session.isExpanded = false
        fixture.controller.homeInputsChanged()
        fixture.scheduler.advance(by: .zero)
        #expect(fixture.session.block == nil, "dropped at once while hidden")
        #expect(fixture.session.homeSections == nil)
        fixture.controller.show()
        #expect(fixture.controller.content.content == .searchOnly)
        #expect(fixture.session.rowCount == 0)
        fixture.controller.panel.perform(.actions)
        #expect(!fixture.controller.actionsAreOpen)
        _ = fixture.controller.control(
            fixture.controller.content.field, textView: NSTextView(),
            doCommandBy: #selector(NSResponder.insertNewline(_:)))
        #expect(fixture.core.state.withLock { $0.activations.isEmpty })
    }

    /// A status line covers the empty window while its block stays held; the keys must not reach
    /// rows the user cannot see, since one may be Restart or Empty Trash.
    @Test func statusLineOverTheEmptyWindowMakesItsKeysInert() {
        let fixture = homeFixture()
        fixture.controller.show()
        fixture.controller.statusLine = "No disks to eject"
        #expect(fixture.controller.content.content == .message)
        #expect(fixture.session.showsHome, "the block is still held under the line")
        let field = fixture.controller.content.field
        let editor = NSTextView()
        for selector in [#selector(NSResponder.moveDown(_:)), #selector(NSResponder.insertNewline(_:))] {
            _ = fixture.controller.control(field, textView: editor, doCommandBy: selector)
        }
        fixture.controller.panel.perform(.alternate)
        fixture.controller.panel.perform(.pin)
        fixture.controller.panel.perform(.hideSuggestion)
        fixture.controller.panel.perform(.moveDown)
        fixture.controller.panel.perform(.actions)
        #expect(!fixture.controller.actionsAreOpen)
        #expect(fixture.session.selection == 0)
        #expect(fixture.session.selectedRow == nil)
        #expect(fixture.core.state.withLock { $0.activations.isEmpty && $0.hidden.isEmpty })
        #expect(fixture.core.state.withLock { $0.pins } == ["apps:com.apple.Safari", "commands:system.lock"])
        #expect(fixture.performer.opened.isEmpty)
        // Once the line clears, the same rows answer the keys again.
        fixture.controller.statusLine = nil
        #expect(fixture.controller.content.content == .list)
        #expect(
            fixture.controller.layout.lines == [.header("Pinned"), .row(0), .row(1), .header("Suggested"), .row(2)])
        _ = fixture.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:)))
        #expect(fixture.core.state.withLock { $0.activations.map(\.row) } == [0])
    }

    @Test func settingsNeverCallsHome() {
        let core = FakeCore()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        model.reloadAll()
        model.movePin("apps:x", up: true)
        model.removePin("apps:x")
        model.resetHidden()
        model.clearHistory()
        _ = model.title(of: "commands:system.lock")
        #expect(core.homeCalls == 0)
    }
}

@MainActor
@Suite struct WhatsNewTests {
    @Test func freshInstallStoresVersionWithoutRow() {
        let store = MemoryStore()
        let state = WhatsNew(store: store, version: "0.2.0", notes: "## 0.2.0 (x)\n- New")
        #expect(!state.showsRow)
        #expect(store.string(forKey: WhatsNew.storeKey) == "0.2.0")
    }

    @Test func differentVersionTurnsTheRowOn() {
        let store = MemoryStore([WhatsNew.storeKey: "0.1.0"])
        #expect(WhatsNew(store: store, version: "0.2.0", notes: "## 0.2.0 (x)\n- New").showsRow)
        #expect(!WhatsNew(store: MemoryStore([WhatsNew.storeKey: "0.2.0"]), version: "0.2.0", notes: "x").showsRow)
    }

    @Test func openingOrDismissingStoresTheVersion() {
        let store = MemoryStore([WhatsNew.storeKey: "0.1.0"])
        let state = WhatsNew(store: store, version: "0.2.0", notes: "- New")
        var changes = 0
        state.onChange = { changes += 1 }
        state.markSeen()
        #expect(!state.showsRow)
        #expect(store.string(forKey: WhatsNew.storeKey) == "0.2.0")
        #expect(changes == 1)
        #expect(!WhatsNew(store: store, version: "0.2.0", notes: "- New").showsRow)
    }

    @Test func whatsNewFileFallsBackToOneLine() {
        #expect(WhatsNew.bundledNotes(bundle: Bundle(for: MemoryStore.self)) == WhatsNew.placeholder)
        #expect(WhatsNew.placeholder == "No release notes for this build.")
    }

    @Test func markdownLinesClassify() {
        let lines = NotesLine.classify(
            "## 0.2.0 (2026-11-26)\n### Features\n- **Pins** in the empty window\n\nPlain `code`")
        #expect(
            lines == [
                .heading("0.2.0 (2026-11-26)"), .subheading("Features"), .bullet("**Pins** in the empty window"),
                .blank,
                .text("Plain `code`"),
            ])
        let bold = NotesLine.inline("**Pins** here")
        #expect(String(bold.characters) == "Pins here")
    }

    @Test func placeholderNotesNeverRaiseWhatsNew() {
        let store = MemoryStore([WhatsNew.storeKey: "0.1.0"])
        let state = WhatsNew(store: store, version: "0.2.0", notes: WhatsNew.placeholder + "\n")
        #expect(!state.showsRow)
        #expect(store.string(forKey: WhatsNew.storeKey) == "0.2.0")
    }
}

import AppKit
import Carbon.HIToolbox
import FlashCore
import Testing

@testable import FlashKit

private let fallbacks = PluginID.fallbacks

@MainActor
private func type(_ f: ControllerFixture, _ text: String) {
    f.controller.content.field.stringValue = text
    f.textChanged()
}

@MainActor
private func esc(_ f: ControllerFixture) {
    let field = f.controller.content.field
    let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
    _ = f.controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
}

private func commandDigit(_ keyCode: Int) throws -> NSEvent {
    try #require(
        NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: 0, context: nil,
            characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: UInt16(keyCode)))
}

/// A root block of `apps` app rows, `files` file rows and `tail` fallback rows, with their parts
/// known to the fake core.
@MainActor
private func deliverRoot(
    _ f: ControllerFixture, apps: [String], files: [String] = [], tail: [String] = [], blockNo: UInt64 = 1
) {
    let rows =
        apps.map { ResultRow(title: $0, kind: ResultRow.appKind) }
        + files.map { ResultRow(title: $0, kind: ResultRow.fileKind) }
        + tail.map { ResultRow(title: $0, kind: ResultRow.commandKind) }
    let identities =
        apps.indices.map { RowIdentity(plugin: 1, slot: UInt32($0)) }
        + files.indices.map { RowIdentity(plugin: 2, slot: UInt32($0)) }
        + tail.indices.map { RowIdentity(plugin: fallbacks, slot: UInt32($0)) }
    f.core.state.withLock {
        $0.blockSections[blockNo] = BlockSections(results: apps.count, files: files.count, fallbacks: tail.count)
    }
    f.session.deliver(
        FakeBlock(queryNo: f.session.latestQueryNo, blockNo: blockNo, rows: rows, identities: identities))
}

@MainActor
@Suite struct LauncherUXTests {
    // MARK: the first-show warm-up

    @Test func warmUpBandsCoverThePanelInShortBands() {
        let panel = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        let count = LauncherController.warmUpBandCount
        let bands = warmUpBands(panel, count: count)
        #expect(bands.count == count)
        let tallest = (panel.height / CGFloat(count)).rounded(.up)
        #expect(bands.allSatisfy { $0.height <= tallest && $0.width == panel.width })
        // Edge to edge, no gap and no overlap, so every view is drawn and none twice.
        #expect(bands.first?.minY == panel.minY && bands.last?.maxY == panel.maxY)
        for (a, b) in zip(bands, bands.dropFirst()) { #expect(a.maxY == b.minY) }
        #expect(warmUpBands(.zero, count: count).isEmpty)
    }

    @Test func theFirstShowIsWarmedInBands() {
        let f = ControllerFixture()
        // A hidden panel with a block, as the empty window's prefetch leaves it.
        type(f, "a")
        deliverRoot(f, apps: ["Alpha", "Beta"], tail: ["Search Files"])
        f.controller.prepareFirstShow()
        #expect(f.controller.isFirstShowPrepared)
        let drawn = f.controller.warmUpRects
        let content = f.controller.content.bounds
        #expect(drawn.count == LauncherController.warmUpBandCount)
        #expect(drawn.allSatisfy { $0.height < content.height })
        #expect(drawn.reduce(0) { $0 + $1.height } == content.height)
    }

    /// The table puts a row view in its reuse queue under the view's identifier and hands it back
    /// through `makeView(withIdentifier:owner:)` ("The reuse queue can be used in the same way",
    /// `tableView(_:rowViewForRow:)`), so the launcher's row views carry one.
    @Test func rowViewsGoThroughTheReuseQueue() {
        let f = ControllerFixture()
        let view = f.controller.tableView(f.controller.content.table, rowViewForRow: 0)
        #expect(view?.identifier == ResultRowView.identifier)
    }

    @Test func aReusedRowViewStartsUnhovered() {
        let row = ResultRowView(frame: .zero)
        row.setHovered(true)
        row.prepareForReuse()
        #expect(!row.isHovered)
    }

    // MARK: the fixed frame

    private func expectedExpandedHeight(_ f: ControllerFixture, preset: WindowPreset = .default) -> CGFloat {
        guard let screen = f.controller.screen else { return PanelMetrics.height }
        return responsivePanelFrame(
            on: screen, size: f.controller.windowSizePreset, preset: preset, compact: false, grown: true
        ).height
    }

    @Test func blocksScopesAndActionsNeverSetTheFrame() {
        let f = ControllerFixture()
        f.controller.show()
        let afterShow = f.controller.frameSets
        #expect(f.controller.panel.frame.height == expectedExpandedHeight(f) || NSScreen.screens.isEmpty)
        type(f, "a")
        deliverRoot(f, apps: ["Alpha"], tail: ["Search Files"])
        type(f, "ab")
        type(f, "abc")
        deliverRoot(f, apps: ["Abc"], tail: ["Search Files"], blockNo: 2)
        deliverRoot(f, apps: ["Abc"], files: ["abc.txt"], tail: ["Search Files"], blockNo: 3)
        f.controller.panel.perform(.actions)
        #expect(f.controller.actionsAreOpen)
        f.controller.closeActions()
        f.controller.showMessage()
        f.controller.enterFilesScope()
        esc(f)
        #expect(f.controller.frameSets == afterShow, "default-preset scopes and blocks never set the frame")
        _ = f.controller.control(
            f.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertTab(_:)))
        #expect(f.session.scope == .clipboard, "Tab opens clipboard history")
        #expect(f.controller.activeWindowPreset == .studio)
        esc(f)
        #expect(f.controller.activeWindowPreset == .default)
    }

    @Test func compactGrowsOnceAndStays() {
        let f = ControllerFixture()
        f.session.isExpanded = false
        f.controller.show()
        let shown = f.controller.frameSets
        #expect(!f.controller.grown)
        type(f, "s")
        #expect(f.controller.grown, "the first key grows it, before its block")
        #expect(f.controller.frameSets == shown + 1)
        type(f, "")
        esc(f)
        #expect(f.controller.frameSets == shown + 1, "it never shrinks back while shown")
        f.controller.hide(.escape)
        // A scope from hidden opens at full height and never grows in that show.
        f.controller.enterClipboardScope()
        #expect(f.controller.grown)
        let scoped = f.controller.frameSets
        type(f, "x")
        #expect(f.controller.frameSets == scoped)
        f.controller.hide(.escape)
        // ⌘K on the bare search row does nothing and stays small.
        f.controller.show()
        f.controller.panel.perform(.actions)
        #expect(!f.controller.actionsAreOpen)
        #expect(!f.controller.grown)
        f.controller.hide(.escape)
        // The files scope from hidden opens at full height too, and leaving it keeps the height.
        f.controller.enterFilesScope()
        #expect(f.controller.grown)
        #expect(f.controller.panel.frame.height == expectedExpandedHeight(f) || NSScreen.screens.isEmpty)
        let files = f.controller.frameSets
        esc(f)
        #expect(f.session.scope == .root && f.controller.isShown)
        #expect(f.controller.frameSets == files, "leaving the scope keeps the height")
        f.controller.hide(.escape)
        // A status line at show opens at full height.
        f.controller.statusLine = "Indexing"
        f.controller.show()
        #expect(f.controller.grown)
        #expect(f.controller.panel.frame.height == expectedExpandedHeight(f) || NSScreen.screens.isEmpty)
        f.controller.hide(.escape)
        f.controller.statusLine = nil
        // At the search row's height, Tab opens clipboard history at the studio preset in one step.
        f.controller.show()
        let small = f.controller.frameSets
        _ = f.controller.control(
            f.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertTab(_:)))
        #expect(f.controller.grown)
        #expect(f.controller.frameSets == small + 1)
        #expect(
            f.controller.panel.frame.height == expectedExpandedHeight(f, preset: .studio) || NSScreen.screens.isEmpty)
        f.controller.hide(.escape)
        // A scope hotkey while shown at the search row's height grows it once.
        f.controller.show()
        let atSearchRow = f.controller.frameSets
        f.controller.enterFilesScope()
        #expect(f.controller.grown)
        #expect(f.controller.frameSets == atSearchRow + 1)
        #expect(f.controller.panel.frame.height == expectedExpandedHeight(f) || NSScreen.screens.isEmpty)
        esc(f)
        f.controller.hide(.escape)
        // A status line arriving while shown grows it once as well.
        f.controller.show()
        let quiet = f.controller.frameSets
        f.controller.statusLine = "Indexing"
        #expect(f.controller.grown)
        #expect(f.controller.frameSets == quiet + 1)
        #expect(f.controller.panel.frame.height == expectedExpandedHeight(f) || NSScreen.screens.isEmpty)
        f.controller.statusLine = nil
        f.controller.hide(.escape)
        // An unstarted core opens at full height.
        f.controller.isCoreUnavailable = true
        f.controller.show()
        #expect(f.controller.grown)
        #expect(f.controller.panel.frame.height == expectedExpandedHeight(f) || NSScreen.screens.isEmpty)
    }

    @Test func actionsStayInsideTheLauncher() {
        let launcher = NSRect(x: 100, y: 200, width: PanelMetrics.width, height: PanelMetrics.height)
        let visible = NSRect(x: 0, y: 0, width: 2000, height: 1200)
        let top = launcher.maxY - PanelMetrics.searchRowHeight - PanelMetrics.dividerWidth - ActionListView.offset
        for items in 1...12 {
            let list = ActionListView.chromeHeight + CGFloat(items) * ActionListView.rowHeight
            let frame = ActionsWindow.frame(listHeight: list, launcher: launcher, visible: visible)
            #expect(frame.maxY <= top, "\(items)")
            #expect(frame.minY == launcher.minY + PanelMetrics.footerHeight + ActionListView.offset)
            let fits = min(items, ActionListView.maxVisibleItems)
            #expect(frame.height == ActionListView.chromeHeight + CGFloat(fits) * ActionListView.rowHeight, "\(items)")
        }
    }

    @Test func actionsItemsFollowTheHeight() {
        let room =
            PanelMetrics.height - PanelMetrics.searchRowHeight - PanelMetrics.dividerWidth - 2 * ActionListView.offset
            - PanelMetrics.footerHeight
        let items = Int(((room - ActionListView.chromeHeight) / ActionListView.rowHeight).rounded(.down))
        #expect(items == ActionListView.maxVisibleItems)
        // A short screen still shows one item.
        let short = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: 200)
        let frame = ActionsWindow.frame(listHeight: 900, launcher: short, visible: short)
        #expect(frame.height >= ActionListView.chromeHeight + ActionListView.rowHeight)
    }

    @Test func messagesSitInsideTheFrame() {
        let content = PanelContentView()
        content.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        content.message.stringValue = String(repeating: "Flash needs Full Disk Access to search your files. ", count: 3)
        content.show(.message)
        content.layoutSubtreeIfNeeded()
        let message = content.message.frame
        #expect(message.minY >= PanelMetrics.listTop)
        #expect(message.maxY <= PanelMetrics.height - PanelMetrics.footerHeight)
        #expect(message.height > FlashFont.lineHeight(FlashFont.body), "the long line wraps")
        #expect(!content.footer.isHidden, "the footer stays")
    }

    // MARK: sections

    @Test func rootBlocksDrawTheirSections() {
        let layout = HomeLayout(rowCount: 4, search: BlockSections(results: 1, files: 1, fallbacks: 2), query: "xc")
        #expect(
            layout.lines == [
                .header("Results"), .row(0), .header("Files"), .row(1),
                .header("Use \u{201C}xc\u{201D} with\u{2026}"), .row(2), .row(3),
            ])
        let onlyTail = HomeLayout(rowCount: 2, search: BlockSections(results: 0, files: 0, fallbacks: 2), query: "q")
        #expect(onlyTail.lines.first == .header("Use \u{201C}q\u{201D} with\u{2026}"))
    }

    @Test func aNewQuoteRetitlesTheFallbackHeaderOnly() {
        let parts = BlockSections(results: 1, files: 0, fallbacks: 2)
        let typed = HomeLayout(rowCount: 3, search: parts, query: "ab")
        #expect(HomeLayout(rowCount: 3, search: parts, query: "abc").retitledHeaders(from: typed) == [2])
        #expect(typed.retitledHeaders(from: typed) == [])
        let other = HomeLayout(rowCount: 3, search: BlockSections(results: 2, files: 0, fallbacks: 1), query: "abc")
        #expect(other.retitledHeaders(from: typed) == nil, "moved rows need a reload")
    }

    /// A key changes the fallback header's quote while the rows wait for the new query's block; the
    /// header is retitled in place, so the row views are not made again before the block arrives.
    @Test func typingRetitlesTheHeaderWithoutAReload() {
        let f = ControllerFixture()
        type(f, "ab")
        deliverRoot(f, apps: ["Abacus"], tail: ["Search Files", "Clipboard History"])
        let reloads = f.controller.tableReloads
        type(f, "abc")
        #expect(f.controller.tableReloads == reloads)
        #expect(f.controller.layout.lines.contains(.header("Use \u{201C}abc\u{201D} with\u{2026}")))
        #expect(!f.controller.tableNeedsReload)
    }

    /// A new query's block with the same lines (same sections, same counts) changes the rows'
    /// contents in the cells already on screen: no reload, so no row view leaves the table and
    /// none is added, which cost the root list most of its frame time (sampled).
    @Test func aBlockWithTheSameLinesUpdatesTheCellsInPlace() {
        let f = ControllerFixture()
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        type(f, "ab")
        deliverRoot(f, apps: ["Abacus", "Abby"], tail: ["Search Files"])
        let table = f.controller.content.table
        f.controller.content.layoutSubtreeIfNeeded()
        table.layoutSubtreeIfNeeded()
        let reloads = f.controller.tableReloads
        let firstRow = table.view(atColumn: 0, row: 1, makeIfNecessary: false) as? ResultCellView
        #expect(firstRow?.textField?.stringValue == "Abacus")
        type(f, "abc")
        deliverRoot(f, apps: ["Abc", "Abcd"], tail: ["Search Files"], blockNo: 2)
        #expect(f.controller.tableReloads == reloads)
        let sameCell = table.view(atColumn: 0, row: 1, makeIfNecessary: false) as? ResultCellView
        #expect(sameCell === firstRow)
        #expect(sameCell?.textField?.stringValue == "Abc")
        #expect(!f.controller.tableNeedsReload)
    }

    /// A block that adds lines and turns rows into headers (the files block's Files section)
    /// inserts the new lines and swaps only the views whose kind changed: `reloadData` drops every
    /// row view and cell view (its documentation), which is what made the root list slow.
    @Test func aBlockWithOtherLinesIsAppliedWithoutAReload() {
        let f = ControllerFixture()
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        type(f, "ab")
        deliverRoot(f, apps: ["Abacus"], tail: ["Search Files"])
        let table = f.controller.content.table
        f.controller.content.layoutSubtreeIfNeeded()
        table.layoutSubtreeIfNeeded()
        let reloads = f.controller.tableReloads
        let titleRow = table.view(atColumn: 0, row: 1, makeIfNecessary: false)
        deliverRoot(f, apps: ["Abacus"], files: ["ab.txt"], tail: ["Search Files"], blockNo: 2)
        #expect(f.controller.tableReloads == reloads)
        #expect(table.numberOfRows == f.controller.layout.lines.count)
        #expect(
            table.view(atColumn: 0, row: 1, makeIfNecessary: false) === titleRow, "an unchanged line keeps its cell")
        table.layoutSubtreeIfNeeded()
        let header = table.view(atColumn: 0, row: 2, makeIfNecessary: true) as? SectionHeaderCellView
        #expect(header?.label.rawTitle == "Files")
        #expect(header?.textField?.stringValue == "Files")
        #expect(!f.controller.tableNeedsReload)
    }

    /// A view-based table animates a change of row heights unless the change runs in an animation
    /// grouping of zero duration (`noteHeightOfRows(withIndexesChanged:)`), so lines a files block
    /// turns from rows into headers would slide over the next frames instead of standing at once.
    @Test func retypedLinesTakeTheirHeightsAtOnce() {
        let f = ControllerFixture()
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        type(f, "ab")
        deliverRoot(f, apps: ["Abacus", "Abby"], tail: ["Search Files"])
        let table = f.controller.content.table
        f.controller.content.layoutSubtreeIfNeeded()
        table.layoutSubtreeIfNeeded()
        // Lines 2-4 change kind: a row, a header and a row become a header, a row and a header.
        deliverRoot(f, apps: ["Abacus"], files: ["ab.txt"], tail: ["Search Files"], blockNo: 2)
        #expect(
            Array(f.controller.layout.lines.prefix(5)) == [
                .header("Results"), .row(0), .header("Files"), .row(1), .header("Use \u{201C}ab\u{201D} with\u{2026}"),
            ])
        var standing: [Int] = []
        table.enumerateAvailableRowViews { rowView, line in
            if rowView.frame == table.rect(ofRow: line) { standing.append(line) }
        }
        #expect(Set(standing).isSuperset(of: [2, 3, 4]), "row views at their final rects: \(standing.sorted())")
    }

    @Test func fallbackHeaderNamesTheQuery() {
        let long = String(repeating: "a", count: 45)
        #expect(
            HomeLayout.fallbackHeader(long)
                == "Use \u{201C}" + String(repeating: "a", count: 40) + "\u{2026}\u{201D} with\u{2026}")
        #expect(HomeLayout.fallbackHeader("  xc ") == "Use \u{201C}xc\u{201D} with\u{2026}")
    }

    @Test func emptyWindowShowsCommandsUnderTheHint() {
        let cold = HomeLayout(rowCount: 8, sections: HomeSections(flashRows: 1, pinned: 0, suggested: 0, commands: 7))
        #expect(Array(cold.lines.prefix(3)) == [.row(0), .hint(HomeLayout.coldStartHint), .header("Commands")])
        #expect(cold.section(ofRow: 1) == .commands)
        let full = HomeLayout(rowCount: 4, sections: HomeSections(flashRows: 0, pinned: 1, suggested: 1, commands: 2))
        #expect(full.lines.contains(.header("Commands")))
        #expect(!full.lines.contains(.hint(HomeLayout.coldStartHint)))
        #expect(full.section(ofRow: 1) == .suggested)
        #expect(full.section(ofRow: 2) == .commands)
    }

    @Test func theHomeRequestAsksForCommands() throws {
        let harness = DelegateHarness(scratch: Scratch("home-fill-request"))
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        controller.show()
        #expect(harness.core.state.withLock { $0.homeRequests.last?.fillRows } == UInt32(PanelMetrics.maxVisibleRows))
        delegate.shutdown()
    }

    // MARK: selection

    @Test func selectionKeepsTheItemWhenFilesArrive() {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "agents")
        deliverRoot(f, apps: ["Agents"], tail: ["Search Files"])
        // Down onto the fallback row: a selection the user moved follows its item.
        f.session.moveSelection(by: 1)
        #expect(f.session.selection == 1)
        // The files block puts a file above the fallback row, which moves to index 2.
        f.core.state.withLock {
            $0.blockSections[2] = BlockSections(results: 1, files: 1, fallbacks: 1)
        }
        f.session.deliver(
            FakeBlock(
                queryNo: f.session.latestQueryNo, blockNo: 2,
                rows: [
                    ResultRow(title: "Agents", kind: ResultRow.appKind),
                    ResultRow(title: "agents.md", kind: ResultRow.fileKind),
                    ResultRow(title: "Search Files", kind: ResultRow.commandKind),
                ],
                identities: [
                    RowIdentity(plugin: 1, slot: 0), RowIdentity(plugin: 2, slot: 0),
                    RowIdentity(plugin: fallbacks, slot: 0),
                ]))
        #expect(f.session.selection == 2)
        #expect(f.session.selectedRow?.title == "Search Files")
    }

    @Test func anUntouchedFallbackSelectionFollowsRowZero() {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "bdgt")
        deliverRoot(f, apps: [], tail: ["Search Files", "Clipboard History"])
        #expect(f.session.selectedRow?.title == "Search Files")
        deliverRoot(f, apps: ["Budget"], tail: ["Search Files", "Clipboard History"], blockNo: 2)
        #expect(f.session.selection == 0)
        #expect(f.session.selectedRow?.title == "Budget")
    }

    // MARK: fallback actions

    @Test func searchListCarriesTheText() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.session(f.session, perform: .searchList(list: "files", text: "q3 report"), row: nil)
        #expect(f.session.scope == .files)
        #expect(f.controller.content.field.stringValue == "q3 report")
        #expect(f.controller.isShown)
        f.controller.hide(.escape)
        f.controller.show()
        f.controller.session(f.session, perform: .searchList(list: "clipboard", text: "zz"), row: nil)
        #expect(f.session.scope == .clipboard)
        #expect(f.controller.content.field.stringValue == "zz")
    }

    // MARK: keys

    @Test func digitKeycapsOnTheFirstNineRows() {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "a")
        deliverRoot(f, apps: (0..<10).map { "App \($0)" })
        let table = f.controller.content.table
        let cell = { (line: Int) in
            f.controller.tableView(table, viewFor: nil, row: line) as? ResultCellView
        }
        // Line 0 is the Results header.
        #expect(cell(1)?.digit == 1)
        #expect(cell(9)?.digit == 9)
        #expect(cell(1)?.keycap.glyph == "⌘1")
        #expect(cell(9)?.keycap.glyph == "⌘9")
        #expect(cell(10)?.digit == nil)
    }

    @Test func kindColumnIsTheSameOnEveryRow() {
        let one = ResultCellView(frame: NSRect(x: 0, y: 0, width: 700, height: PanelMetrics.rowHeight))
        one.show(ResultRow(title: "Safari", kind: ResultRow.appKind), image: nil, folderText: "", digit: 1)
        one.layoutSubtreeIfNeeded()
        let ten = ResultCellView(frame: NSRect(x: 0, y: 0, width: 700, height: PanelMetrics.rowHeight))
        ten.show(ResultRow(title: "Notes", kind: ResultRow.appKind), image: nil, folderText: "", digit: nil)
        ten.layoutSubtreeIfNeeded()
        #expect(one.kind.frame.maxX == ten.kind.frame.maxX)
        #expect(one.keycap.frame.maxX <= 700)
    }

    @Test func commandDigitOpensRowN() throws {
        #expect(PanelCommand.forKey(characters: "3", modifiers: .command, keyCode: UInt16(kVK_ANSI_3)) == .openRow(3))
        // The key position decides: Turkish F types another character on the same key.
        #expect(PanelCommand.forKey(characters: "^", modifiers: .command, keyCode: UInt16(kVK_ANSI_9)) == .openRow(9))
        #expect(
            PanelCommand.forKey(characters: "3", modifiers: [.command, .shift], keyCode: UInt16(kVK_ANSI_3)) == nil)
        let f = ControllerFixture()
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        // An opened row hides the panel, so every case shows it and types again.
        func showRows(_ titles: [String]) {
            f.controller.show()
            type(f, "a")
            deliverRoot(f, apps: titles)
            f.controller.content.layoutSubtreeIfNeeded()
        }
        let activations = { f.core.state.withLock { $0.activations } }
        showRows(["One", "Two", "Three"])
        f.controller.panel.perform(.openRow(2))
        #expect(activations().last?.row == 1)
        showRows(["One", "Two", "Three"])
        var count = activations().count
        f.controller.panel.perform(.openRow(5))
        #expect(activations().count == count, "no row 5")
        #expect(f.controller.isShown)
        // A status line covers the empty window's rows.
        type(f, "")
        f.controller.statusLine = "Indexing"
        f.controller.panel.perform(.openRow(1))
        #expect(activations().count == count, "a status line covers the rows")
        f.controller.statusLine = nil
        showRows((1...14).map { "App \($0)" })
        let table = f.controller.content.table
        table.scrollRowToVisible(table.numberOfRows - 1)
        count = activations().count
        f.controller.panel.perform(.openRow(1))
        #expect(activations().count == count, "row 1 is scrolled out of view")
        f.controller.panel.perform(.openRow(9))
        #expect(activations().last?.row == 8, "row 9 is on screen at the end of the list")
    }

    /// ⌘K right after a refresh: the core already has a newer block of the query that main has not
    /// applied, so it no longer resolves the held one. The list opens on the newer block when it
    /// lands instead of being dropped.
    @Test func commandKWaitsForTheBlockTheCoreAlreadyHas() {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "ab")
        deliverRoot(f, apps: ["Abacus"])
        f.core.state.withLock { $0.rowKeyFailure = FlashError(kind: .notFound, message: "block") }
        f.controller.panel.perform(.actions)
        #expect(!f.controller.actionsAreOpen)
        f.core.state.withLock { $0.rowKeyFailure = nil }
        deliverRoot(f, apps: ["Abacus"], blockNo: 2)
        #expect(f.controller.actionsAreOpen)
        #expect(f.core.state.withLock { $0.rowActionRefs.last?.blockNo } == 2)
    }

    /// The ⌘K wait ends on anything that changes the query or the scope, on a hide, on its bound,
    /// and on a block of its query with no rows: no list ever opens on a row the user did not ask
    /// about.
    @Test func theCommandKWaitEndsWhenItsQueryGoes() {
        func armed() -> ControllerFixture {
            let f = ControllerFixture()
            f.controller.show()
            type(f, "ab")
            deliverRoot(f, apps: ["Abacus"])
            f.core.state.withLock { $0.rowKeyFailure = FlashError(kind: .notFound, message: "block") }
            f.controller.panel.perform(.actions)
            f.core.state.withLock { $0.rowKeyFailure = nil }
            #expect(f.session.pendingActions)
            return f
        }
        let typing = armed()
        type(typing, "abc")
        deliverRoot(typing, apps: ["Abc"], blockNo: 2)
        #expect(!typing.controller.actionsAreOpen, "typing")
        let tab = armed()
        _ = tab.controller.control(
            tab.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertTab(_:)))
        tab.session.deliver(FakeBlock(queryNo: tab.session.latestQueryNo, blockNo: 2, titles: ["copied"]))
        #expect(!tab.controller.actionsAreOpen, "Tab into a scope")
        let escape = armed()
        esc(escape)
        #expect(!escape.session.pendingActions, "Esc clearing the text")
        let hidden = armed()
        hidden.controller.hide(.escape)
        #expect(!hidden.session.pendingActions, "a hide")
        let late = armed()
        late.scheduler.advance(by: SearchSession.pendingEnterTimeout)
        deliverRoot(late, apps: ["Abacus"], blockNo: 2)
        #expect(!late.controller.actionsAreOpen, "past the bound")
        let empty = armed()
        deliverRoot(empty, apps: [], blockNo: 2)
        deliverRoot(empty, apps: ["Abacus"], blockNo: 3)
        #expect(!empty.controller.actionsAreOpen, "a block with no rows ends it")
    }

    /// A key starts a new query whose block has not come: the digit names a row the user has not
    /// seen yet, so it does nothing.
    @Test func commandDigitWaitsForTheQuerysBlock() {
        let f = ControllerFixture()
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        f.controller.show()
        type(f, "a")
        deliverRoot(f, apps: ["One", "Two", "Three"])
        f.controller.content.layoutSubtreeIfNeeded()
        type(f, "ab")
        let count = f.core.state.withLock { $0.activations }.count
        f.controller.panel.perform(.openRow(3))
        #expect(f.session.selection == 0)
        deliverRoot(f, apps: ["Abc", "Abd", "Abe"], blockNo: 2)
        #expect(f.core.state.withLock { $0.activations }.count == count, "no Enter waits for the new block")
    }

    /// A scope's rows sit under its name as a table header line that scrolls with them; the fixed
    /// label shows only above a message.
    @Test func scopeRowsSitUnderTheirHeaderLine() {
        let f = ControllerFixture()
        for (enter, header) in [
            ({ f.controller.enterFilesScope(carrying: "rep") }, "Files"),
            ({ f.controller.enterClipboardScope(carrying: "rep") }, "Clipboard History"),
        ] as [(() -> Void, String)] {
            enter()
            f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, titles: ["report.md", "report.pdf"]))
            #expect(f.controller.layout.lines == [.header(header), .row(0), .row(1)], "\(header)")
            #expect(f.controller.content.content == .list)
            #expect(f.controller.content.header.isHidden, "no fixed label over \(header) rows")
            let line = f.controller.tableView(f.controller.content.table, viewFor: nil, row: 0)
            #expect((line as? SectionHeaderCellView)?.label.rawTitle == header)
            #expect((line as? SectionHeaderCellView)?.label.stringValue == header, "Title Case section header")
            esc(f)
            esc(f)
        }
        f.controller.enterFilesScope()
        #expect(f.controller.content.content == .message)
        #expect(!f.controller.content.header.isHidden)
        #expect(f.controller.content.header.stringValue == "Files")
    }

    /// A root block whose parts the core no longer has (a newer block replaced it) is drawn under
    /// one Results label until that block arrives; its parts are asked for once, not per redraw.
    @Test func aBlockWithoutPartsIsOneResultsList() {
        let f = ControllerFixture()
        f.core.state.withLock { $0.goneBlocks = [1] }
        type(f, "ab")
        deliverRoot(f, apps: ["Abacus"], tail: ["Search Files"])
        #expect(f.session.searchSections == nil)
        #expect(f.controller.layout.lines == [.header("Results"), .row(0), .row(1)])
        #expect(f.controller.content.content == .list)
        f.controller.homeInputsChanged()
        type(f, "ab")
        #expect(f.core.state.withLock { $0.blockSectionCalls } == 1)
    }

    /// A new query's block can have the same lines as the old one with other header texts ("Files"
    /// then "Results"): its rows still replace the old ones.
    @Test func aNewQuerysBlockWithOtherHeadersShowsItsRows() {
        let f = ControllerFixture()
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        let tail = ["Search Files", "Clipboard History", "Web", "Docs"]
        type(f, "bud")
        deliverRoot(f, apps: [], files: ["budget.xlsx"], tail: tail)
        let table = f.controller.content.table
        f.controller.content.layoutSubtreeIfNeeded()
        table.layoutSubtreeIfNeeded()
        type(f, "xc")
        deliverRoot(f, apps: ["Xcode"], tail: tail, blockNo: 2)
        table.layoutSubtreeIfNeeded()
        #expect(f.controller.layout.lines.first == .header("Results"))
        let cell = table.view(atColumn: 0, row: 1, makeIfNecessary: false) as? ResultCellView
        #expect(cell?.textField?.stringValue == "Xcode")
    }

    @Test func commandDigitDoesNothingWithActionsOpen() throws {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "a")
        deliverRoot(f, apps: ["One", "Two", "Three"])
        f.controller.panel.perform(.actions)
        let count = f.core.state.withLock { $0.activations }.count
        _ = f.controller.actionsWindow.performKeyEquivalent(with: try commandDigit(kVK_ANSI_3))
        #expect(f.core.state.withLock { $0.activations }.count == count)
    }

    @Test func escClearsThenLeavesThenHides() {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "abc")
        esc(f)
        #expect(f.controller.content.field.stringValue.isEmpty)
        #expect(f.controller.isShown)
        esc(f)
        #expect(!f.controller.isShown)
        f.controller.enterClipboardScope(carrying: "zz")
        esc(f)
        #expect(f.session.scope == .clipboard, "the text goes first")
        esc(f)
        #expect(f.session.scope == .root)
        esc(f)
        #expect(!f.controller.isShown)
        f.controller.enterFilesScope(carrying: "report")
        esc(f)
        #expect(f.session.scope == .files, "the text goes first")
        #expect(f.controller.content.field.stringValue.isEmpty)
        esc(f)
        #expect(f.session.scope == .root)
        #expect(f.controller.isShown)
        esc(f)
        #expect(!f.controller.isShown)
    }

    /// Enter before the first block of a query nothing matches: the block holds only the fallback
    /// rows, and the waiting Enter opens Search Files with the typed text.
    @Test func anEarlyEnterOnAFilesOnlyQueryOpensSearchFiles() {
        let f = ControllerFixture()
        // No empty window held: the fake numbers its home blocks apart from the queries, so one
        // would still count as the latest block.
        type(f, "zq")
        _ = f.controller.control(
            f.controller.content.field, textView: NSTextView(),
            doCommandBy: #selector(NSResponder.insertNewline(_:)))
        #expect(f.session.hasPendingEnter)
        f.core.state.withLock { $0.answers = [.success(.searchList(list: "files", text: "zq"))] }
        deliverRoot(f, apps: [], tail: ["Search Files", "Clipboard History"])
        #expect(f.core.state.withLock { $0.activations }.last?.row == 0)
        #expect(f.session.scope == .files)
        #expect(f.controller.content.field.stringValue == "zq")
    }

    // MARK: looks

    @Test func scrollerStaysOverlayAfterAPreferenceChange() {
        let content = PanelContentView()
        #expect(content.scroll.scrollerStyle == .overlay)
        content.scroll.scrollerStyle = .legacy
        NotificationCenter.default.post(name: NSScroller.preferredScrollerStyleDidChangeNotification, object: nil)
        #expect(content.scroll.scrollerStyle == .overlay)
    }

    @Test func searchMarkFollowsTheAppearance() throws {
        let scratch = Scratch("flash-mark")
        let bundle = try markBundle(in: scratch)
        let image = try #require(SearchMark.image(in: bundle))
        func plate(_ name: NSAppearance.Name) throws -> NSColor {
            let rep = try #require(
                NSBitmapImageRep(
                    bitmapDataPlanes: nil, pixelsWide: 44, pixelsHigh: 44, bitsPerSample: 8, samplesPerPixel: 4,
                    hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
            try #require(NSAppearance(named: name)).performAsCurrentDrawingAppearance {
                image.draw(in: NSRect(x: 0, y: 0, width: 44, height: 44))
            }
            NSGraphicsContext.restoreGraphicsState()
            // Inside the plate, away from the rows: its top-left area.
            return try #require(rep.colorAt(x: 10, y: 10))
        }
        let light = try plate(.aqua)
        let dark = try plate(.darkAqua)
        #expect(light == dark, "single Obsidian Dark theme draws dark plate in every appearance")
        #expect(dark.brightnessComponent < 0.5)
        let emptyScratch = Scratch("flash-mark-empty")
        let empty = try markBundle(in: emptyScratch, withFiles: false)
        #expect(SearchMark.image(in: empty) == nil)
    }

    @Test func appFolderOnlyForDuplicateTitles() {
        let f = ControllerFixture()
        f.controller.show()
        type(f, "a")
        deliverRoot(f, apps: ["Alpha", "Alpha", "Beta"])
        #expect(f.controller.sharedAppTitles() == ["Alpha"])
    }

    @Test func longTitlesLeaveRoomForTheFolder() {
        let cell = ResultCellView(frame: NSRect(x: 0, y: 0, width: 700, height: PanelMetrics.rowHeight))
        cell.show(
            ResultRow(title: String(repeating: "Long Name ", count: 20), kind: ResultRow.appKind), image: nil,
            folderText: "/Applications/Utilities", digit: 1)
        cell.layoutSubtreeIfNeeded()
        let room = cell.kind.frame.minX - CGFloat(FlashTokens.Space.m) - cell.title.frame.minX
        #expect(cell.title.frame.width <= (room * CGFloat(FlashTokens.Launcher.titleMaxFraction)).rounded(.up))
        #expect(cell.folder.frame.width > 0)
    }

    @Test func clipRowsHaveNoKindLabelInTheirScope() {
        let f = ControllerFixture()
        f.controller.enterClipboardScope()
        f.session.deliver(
            FakeBlock(
                queryNo: f.session.latestQueryNo, blockNo: 1,
                rows: [ResultRow(title: "copied", kind: ResultRow.clipKind)],
                identities: [RowIdentity(plugin: 4, slot: 0)]))
        let line = f.controller.layout.line(ofRow: 0) ?? 0
        let cell = f.controller.tableView(f.controller.content.table, viewFor: nil, row: line) as? ResultCellView
        #expect(cell?.textField?.stringValue == "copied")
        #expect(cell?.kind.stringValue.isEmpty == true)
    }

    // MARK: the Fallbacks page

    /// Each page gesture is one core edit: the list rules (the shortest order, what Remove and Add
    /// change) live in the core, so the page only says which entry goes where.
    @Test func fallbacksPageGesturesAreCoreEdits() {
        let core = FakeCore()
        core.state.withLock {
            $0.fallbackEntries.append(FallbackEntry(itemKey: "quicklinks:3", title: "Web", kind: 6, hidden: false))
        }
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(),
            recorder: ShortcutRecorder(center: nil, monitor: FakeKeyMonitor(), symbolic: { [] }, flashShortcuts: { [] })
        )
        let announcer = RecordingAnnouncer()
        model.announcer = announcer
        model.reloadFallbacks()
        model.moveFallback("commands:clipboard.history", up: true)
        #expect(announcer.spoken.last == "Clipboard History, 1 of 3")
        model.moveFallback("commands:files.search", up: false)
        #expect(announcer.spoken.last == "Search Files, 2 of 3")
        // A drag from row 0 to the end: the core's place counts without the dragged entry.
        model.moveFallbacks(from: IndexSet([0]), to: 3)
        model.moveFallbacks(from: IndexSet([2]), to: 0)
        model.removeFallback("quicklinks:3")
        model.addFallback("quicklinks:3")
        let edits = core.state.withLock { $0.fallbackEdits }
        #expect(
            edits.map(\.0) == [
                "commands:clipboard.history", "commands:files.search", "commands:files.search", "quicklinks:3",
                "quicklinks:3", "quicklinks:3",
            ])
        #expect(edits.map(\.1) == [.move(to: 0), .move(to: 1), .move(to: 2), .move(to: 0), .remove, .add])
        #expect(core.state.withLock { $0.setSettings.isEmpty }, "the page writes no list itself")
    }

    @Test func fallbacksPageMovesTheSelectionOnly() {
        let core = FakeCore()
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(),
            recorder: ShortcutRecorder(center: nil, monitor: FakeKeyMonitor(), symbolic: { [] }, flashShortcuts: { [] })
        )
        model.reloadFallbacks()
        model.moveFallback(nil, up: true)
        // The first entry cannot go up, nor the last down.
        model.moveFallback("commands:files.search", up: true)
        model.moveFallback("commands:clipboard.history", up: false)
        #expect(core.state.withLock { $0.calls.filter { $0 == "editFallback" } }.isEmpty)
    }

    @Test func aRefusedFallbackEditShowsTheCoresMessage() {
        let core = FakeCore()
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(),
            recorder: ShortcutRecorder(center: nil, monitor: FakeKeyMonitor(), symbolic: { [] }, flashShortcuts: { [] })
        )
        let announcer = RecordingAnnouncer()
        model.announcer = announcer
        model.reloadFallbacks()
        core.state.withLock {
            $0.failNextWrite = FlashError(kind: .invalidArgument, message: "at most 500 fallback entries")
        }
        model.moveFallback("commands:clipboard.history", up: true)
        #expect(model.errors[.fallbacks] == "at most 500 fallback entries")
        #expect(announcer.spoken.isEmpty, "a refused move announces no new place")
        model.removeFallback("commands:files.search")
        #expect(model.errors[.fallbacks] == nil, "the next edit that goes through clears it")
    }
}

/// A temporary bundle folder with the four search-mark PNGs, as `just mac-app` lays them out.
/// The bundle lives in `scratch`, which the caller keeps alive for the test and which removes it.
private func markBundle(in scratch: Scratch, withFiles: Bool = true) throws -> Bundle {
    let dir = scratch.url.appending(path: "SearchMark.bundle")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    if withFiles {
        let source = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appending(path: "Bundle/SearchMark")
        for name in ["SearchMark-light", "SearchMark-light@2x", "SearchMark-dark", "SearchMark-dark@2x"] {
            try FileManager.default.copyItem(
                at: source.appending(path: "\(name).png"), to: dir.appending(path: "\(name).png"))
        }
    }
    return try #require(Bundle(url: dir))
}

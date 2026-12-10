import AppKit
import FlashCore
import Testing

@testable import FlashKit

/// Frames drawn by hand: the logic tests put no window on screen, so no display link fires.
@MainActor
final class ManualFrames: FrameSignal {
    final class Wait: ScheduledWork {
        var done: (@MainActor () -> Void)?
        init(_ done: @escaping @MainActor () -> Void) { self.done = done }
        func cancel() { done = nil }
    }

    private(set) var waits: [Wait] = []

    var pending: Int { waits.filter { $0.done != nil }.count }

    func afterNextFrame(of view: NSView, _ done: @escaping @MainActor () -> Void) -> any ScheduledWork {
        let wait = Wait(done)
        waits.append(wait)
        return wait
    }

    func draw() {
        let due = waits
        waits = []
        for wait in due {
            let done = wait.done
            wait.done = nil
            done?()
        }
    }
}

/// A root query's fast and files blocks often reach main in the same turn; the files block is
/// loaded only after the fast rows' frame, so it never delays them.
@MainActor
@Suite struct FastFrameHoldTests {
    @MainActor
    struct Fixture {
        let base: ControllerFixture
        let frames: ManualFrames
        var controller: LauncherController { base.controller }
        var session: SearchSession { base.session }
        /// Result rows the table holds, its header lines left out.
        var rows: Int {
            let table = base.controller.content.table
            return (0..<table.numberOfRows).filter { base.controller.layout.row(atLine: $0) != nil }.count
        }

        init() {
            base = ControllerFixture()
            frames = ManualFrames()
            base.controller.frames = frames
            base.controller.show()
        }

        func type(_ text: String) {
            base.controller.content.field.stringValue = text
            base.textChanged()
        }

        func deliverFast(_ titles: [String] = ["Safari", "Slack"]) {
            session.deliver(FakeBlock(queryNo: session.latestQueryNo, blockNo: 1, titles: titles))
        }

        func deliverFiles(_ titles: [String] = ["Safari", "slides.key", "Slack", "slack.txt"]) {
            session.deliver(FakeBlock(queryNo: session.latestQueryNo, blockNo: 2, titles: titles))
        }
    }

    @Test func theFilesBlockWaitsForTheFastRowsFrame() {
        let f = Fixture()
        f.type("sla")
        let reloads = f.controller.tableLoads
        f.deliverFast()
        #expect(f.controller.tableLoads == reloads + 1)
        #expect(f.rows == 2)
        f.deliverFiles()
        #expect(f.controller.tableLoads == reloads + 1, "no second load before the fast rows' frame")
        #expect(f.rows == 2)
        #expect(f.session.block?.blockNo == 2, "the session holds only the newest block")
        f.frames.draw()
        #expect(f.controller.tableLoads == reloads + 2)
        #expect(f.rows == 4)
        #expect(f.base.scheduler.pending == 0, "the time limit is cancelled with the frame")
    }

    @Test func aFilesBlockAfterTheFrameLoadsAtOnce() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.frames.draw()
        f.deliverFiles()
        #expect(f.rows == 4)
    }

    /// A view on no display gets no frame callback (NSView.h), so the held block has a time limit.
    @Test func aHeldFilesBlockLoadsAfterTheTimeLimit() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        f.base.scheduler.advance(by: LauncherController.fastFrameLimit - .milliseconds(1))
        #expect(f.rows == 2)
        f.base.scheduler.advance(by: .milliseconds(1))
        #expect(f.rows == 4)
        #expect(f.frames.pending == 0)
    }

    @Test func aNewerQueryDropsTheHold() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        f.type("slac")
        f.deliverFast(["Slack"])
        #expect(f.rows == 1)
        let reloads = f.controller.tableLoads
        f.frames.draw()
        f.base.scheduler.advance(by: LauncherController.fastFrameLimit)
        #expect(f.controller.tableLoads == reloads, "the old query's frame loads nothing")
        #expect(f.rows == 1)
    }

    @Test func keysAndClicksActOnTheHeldBlock() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        f.session.moveSelection(by: 3)
        #expect(f.rows == 4, "Down loads the held block before it moves the table's selection")
        #expect(f.controller.content.table.selectedRow == f.controller.layout.line(ofRow: 3))

        let g = Fixture()
        g.type("sla")
        g.deliverFast()
        g.deliverFiles()
        _ = g.controller.control(
            g.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.moveDown(_:)))
        #expect(g.rows == 4)

        let h = Fixture()
        h.type("sla")
        h.deliverFast()
        h.deliverFiles()
        h.controller.iconsChanged()
        #expect(h.rows == 4)
    }

    @Test func hidingDropsTheHold() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        f.controller.hide(.escape)
        #expect(f.frames.pending == 0)
        // The hide's own empty-window build runs first.
        f.base.scheduler.advance(by: .zero)
        let reloads = f.controller.tableLoads
        f.base.scheduler.advance(by: LauncherController.fastFrameLimit)
        #expect(f.controller.tableLoads == reloads)
    }

    /// The title in the view of block row `row`, reached through its table line.
    func title(_ f: Fixture, row: Int) -> String? {
        guard let line = f.controller.layout.line(ofRow: row) else { return nil }
        return (f.controller.tableView(f.controller.content.table, viewFor: nil, row: line) as? ResultCellView)?.title
            .stringValue
    }

    /// The table may make a row view during the hold; the session then holds only the files block,
    /// whose rows sit at other indices, so the view must still show the fast row of its slot.
    @Test func aRowViewMadeDuringTheHoldShowsTheFastRow() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        #expect(f.session.block?.row(at: 1)?.title == "slides.key")
        #expect(title(f, row: 1) == "Slack")
        #expect(title(f, row: 0) == "Safari")
        f.frames.draw()
        #expect(title(f, row: 1) == "slides.key", "the held block's rows once it is loaded")
    }

    @Test func aRowPastTheCopyGetsNoViewDuringTheHold() {
        let f = Fixture()
        f.type("s")
        let fast = (0..<(PanelMetrics.maxVisibleRows + 2)).map { "fast \($0)" }
        f.deliverFast(fast)
        f.deliverFiles((0..<(PanelMetrics.maxVisibleRows + 4)).map { "file \($0)" })
        // The partly shown ninth row is copied too.
        let last = PanelMetrics.maxVisibleRows
        #expect(title(f, row: last) == "fast \(last)")
        let past = f.controller.layout.line(ofRow: last + 1) ?? -1
        #expect(f.controller.tableView(f.controller.content.table, viewFor: nil, row: past) == nil)
        f.frames.draw()
        #expect(title(f, row: last + 1) == "file \(last + 1)")
    }

    @Test func aNewerQueryServesItsOwnFastRows() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        f.type("slac")
        f.deliverFast(["Slack", "Slack Helper"])
        f.deliverFiles(["Safari", "slack.txt", "Slack"])
        #expect(title(f, row: 0) == "Slack")
        #expect(title(f, row: 1) == "Slack Helper")
    }

    /// A layout built during the hold takes the session's row count, which is the held block's;
    /// the held block loads first so no copied fast row sits in its slots.
    @Test func aRefreshDuringTheHoldLoadsTheHeldBlockFirst() {
        let f = Fixture()
        f.type("sla")
        f.deliverFast()
        f.deliverFiles()
        f.controller.statusLine = "Indexing"
        #expect(f.rows == 4)
        #expect(title(f, row: 1) == "slides.key")
        #expect(title(f, row: 3) == "slack.txt")
        #expect(f.frames.pending == 0)
    }

    /// A re-run of the same text keeps the selection, so the rows on screen end at the selected one.
    @Test func aReRunKeepsTheSelectedRowsInTheCopy() {
        let f = Fixture()
        let shown = PanelMetrics.maxVisibleRows
        let fast = (0..<(shown + 4)).map { "fast \($0)" }
        f.type("s")
        f.deliverFast(fast)
        f.frames.draw()
        _ = f.session.moveSelection(by: shown + 2)
        f.session.resultsStale(visible: true)
        f.deliverFast(fast.indices.map { "new \($0)" })
        f.deliverFiles((0..<(shown + 6)).map { "file \($0)" })
        #expect(f.session.selection == shown + 2)
        #expect(title(f, row: shown + 2) == "new \(shown + 2)")
        #expect(title(f, row: 3) == "new 3")
        // Nine rows end at the selected one (the ninth is partly on screen), so row 1 is outside.
        #expect(f.controller.tableView(f.controller.content.table, viewFor: nil, row: 1) == nil)
    }

    @Test func oneBlockScopesLoadAtOnce() {
        let f = Fixture()
        f.controller.enterFilesScope()
        f.type("sla")
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 1, titles: ["slack.txt"]))
        #expect(f.rows == 1)
        #expect(f.frames.pending == 0, "the files scope has one block per query; nothing waits")
    }
}

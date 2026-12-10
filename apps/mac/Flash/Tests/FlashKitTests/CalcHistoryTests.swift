import AppKit
import FlashCore
import Testing

@testable import FlashKit

private let calcHexID = String(repeating: "ab", count: 32)
private let calcItemKey = "calc_history:history:\(calcHexID)"

private let calcHistoryActions: [RowAction] = [
    RowAction(
        kind: .activate, pick: .primary, shortcut: Shortcut(.enter),
        title: "Copy Answer", footer: "Copy Answer", namesFrontApp: false),
    RowAction(
        kind: .activate, pick: .alternate, shortcut: Shortcut(.enter, hasPrimary: true),
        title: "Paste", footer: "Paste", namesFrontApp: false),
    RowAction(
        kind: .deleteCalcEntry, pick: .primary, shortcut: Shortcut(.backspace, hasPrimary: true),
        title: "Delete Entry", footer: "", namesFrontApp: false, isDestructive: true),
]

@MainActor
private func calcRows(_ pairs: [(String, String)]) -> [ResultRow] {
    pairs.map { ResultRow(title: $0.0, subtitle: $0.1, kind: ResultRow.calcKind) }
}

@MainActor
@Suite struct CalcHistoryTests {
    @Test func historyScopeOpensFromTheCommandAndFromCommandK() {
        let f = ControllerFixture()
        f.controller.core = f.core
        f.controller.show()

        // Opens from `SHOW_LIST "calculator"` (the Calculator History command).
        f.controller.session(f.session, perform: .showList("calculator"), row: nil)
        #expect(f.session.scope == .calculator)
        #expect(f.controller.isShown)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: []))
        #expect(
            f.controller.content.message.stringValue
                == "No calculations yet. Copy a result to keep it here.")

        // Return to root, deliver a calc row, and open from ⌘K Show History.
        f.controller.enter(.root)
        f.session.textChanged("12*7")
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: calcRows([("84", "12*7")])))
        f.controller.runAction(
            RowAction(
                kind: .showCalcHistory, pick: .primary, shortcut: nil,
                title: "Show History", footer: "", namesFrontApp: false))
        #expect(f.session.scope == .calculator)
    }

    @Test func historyRowsCopyAndPaste() {
        let f = ControllerFixture()
        let executor = ExecutorFixture()
        f.controller.executor = executor.executor
        f.controller.show()
        f.controller.enter(.calculator)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: calcRows([("84", "12*7")])))

        f.core.state.withLock { $0.answers = [.success(.copyText("84"))] }
        f.session.activate(pick: .primary)
        #expect(f.core.state.withLock { $0.picks } == [.primary])
        #expect(executor.pasteboard.copies == ["84"])

        f.controller.show()
        f.controller.enter(.calculator)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: calcRows([("84", "12*7")])))
        f.core.state.withLock { $0.answers = [.success(.pasteCalcResult("84"))] }
        f.controller.panel.perform(.alternate)
        #expect(f.core.state.withLock { $0.picks } == [.primary, .alternate])
    }

    @Test func deleteEntryCallsTheCore() {
        let f = ControllerFixture()
        f.controller.core = f.core
        f.core.state.withLock {
            $0.itemKeys = [calcItemKey]
            $0.rowActions = [calcItemKey: calcHistoryActions]
        }
        f.controller.show()
        f.controller.enter(.calculator)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: calcRows([("84", "12*7")])))

        #expect(f.controller.panel.perform(.deleteItem))
        #expect(f.core.state.withLock { $0.deletedCalcHistoryKeys } == [calcItemKey])
        #expect(f.core.state.withLock { $0.activations.isEmpty })
    }

    @Test func clearAsksBeforeCallingTheCore() {
        let core = FakeCore()
        core.state.withLock { $0.clearCalcHistoryResult = 3 }
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)

        model.isAskingToClearCalcHistory = true
        #expect(core.state.withLock { $0.clearedCalcHistory } == 0)

        model.confirmClearCalcHistory()
        #expect(!model.isAskingToClearCalcHistory)
        #expect(core.state.withLock { $0.clearedCalcHistory } == 1)
        #expect(model.calcHistoryClearedText == "Deleted 3 calculations")
    }

    @Test func historyEscLeavesLikeClipboard() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.enter(.calculator)
        let field = f.controller.content.field
        let editor = NSTextView()
        field.stringValue = "84"
        f.session.textChanged("84")
        #expect(f.session.scope == .calculator)

        // First Esc clears the query inside the scope.
        _ = f.controller.control(
            field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(f.session.scope == .calculator)
        #expect(field.stringValue.isEmpty)

        // Second Esc leaves back to root while keeping the panel open.
        _ = f.controller.control(
            field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(f.session.scope == .root)
        #expect(f.controller.isShown)
    }

    @Test func advancedPageWritesHistoryAndRem() {
        let core = FakeCore()
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)

        model.setCalcHistory(false)
        model.setRemPx(10)
        #expect(!model.calcHistory)
        #expect(model.remPx == 10)
        let written = core.state.withLock { $0.setSettings }
        #expect(written.contains { $0.0 == "calculator.history" && $0.1 == "false" })
        #expect(written.contains { $0.0 == "calculator.rem_px" && $0.1 == "10" })
    }
}

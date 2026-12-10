import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private struct JumpVector: Decodable {
    let name: String
    let parts: [Int]
    let visibleRows: Int
    let selection: Int
    let key: ListJumpKey
    let expect: Int

    enum CodingKeys: String, CodingKey {
        case name, parts, selection, key, expect
        case visibleRows = "visible_rows"
    }
}

private func repoRoot() -> URL {
    var url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
    for _ in 0..<6 {
        let candidate = url.appendingPathComponent("design/components/launcher-keys.json")
        if FileManager.default.fileExists(atPath: candidate.path) {
            return url
        }
        url.deleteLastPathComponent()
    }
    return url
}

private func makeKeyEvent(keyCode: Int, modifiers: NSEvent.ModifierFlags, characters: String = "") -> NSEvent {
    NSEvent.keyEvent(
        with: .keyDown,
        location: .zero,
        modifierFlags: modifiers,
        timestamp: 1,
        windowNumber: 0,
        context: nil,
        characters: characters,
        charactersIgnoringModifiers: characters,
        isARepeat: false,
        keyCode: UInt16(keyCode)
    )!
}

@MainActor
@Suite struct LauncherKeysTests {
    @Test func jumpsFollowTheSharedVectors() throws {
        let url = repoRoot().appendingPathComponent("design/components/launcher-keys.json")
        let data = try Data(contentsOf: url)
        let vectors = try JSONDecoder().decode([JumpVector].self, from: data)
        #expect(vectors.count >= 10)
        for vector in vectors {
            let actual = ListJumps.destination(
                parts: vector.parts,
                visibleRows: vector.visibleRows,
                selection: vector.selection,
                key: vector.key
            )
            #expect(actual == vector.expect, "vector \(vector.name)")
        }
    }

    @Test func optionArrowsMoveOneEventOnce() {
        let fixture = ControllerFixture()
        let rows = (0..<15).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))

        let editor = NSTextView()
        let downEvent = makeKeyEvent(keyCode: kVK_DownArrow, modifiers: [.option, .numericPad, .function])
        fixture.controller.currentEventOverride = downEvent
        // macOS StandardKeyBinding.dict dispatches two selectors for one Option-Arrow event.
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveForward(_:)))
        )
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.moveToEndOfParagraph(_:))))
        #expect(
            fixture.session.selection
                == PanelMetrics.visibleRows(forPanelHeight: fixture.controller.panel.frame.height))

        let upEvent = makeKeyEvent(keyCode: kVK_UpArrow, modifiers: [.option, .numericPad, .function])
        fixture.controller.currentEventOverride = upEvent
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveBackward(_:))
            ))
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.moveToBeginningOfParagraph(_:))))
        #expect(fixture.session.selection == 0)
    }

    @Test func pageKeysAndCommandArrowsRouteToJumps() {
        let fixture = ControllerFixture()
        let rows = (0..<12).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.core.state.withLock { state in
            state.blockSections[1] = BlockSections(results: 4, files: 5, fallbacks: 3)
        }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))

        #expect(fixture.controller.panel.perform(.sectionDown))
        #expect(fixture.session.selection == 4)
        #expect(fixture.controller.panel.perform(.sectionDown))
        #expect(fixture.session.selection == 9)
        #expect(fixture.controller.panel.perform(.sectionDown))
        #expect(fixture.session.selection == 11)
        #expect(fixture.controller.panel.perform(.sectionUp))
        #expect(fixture.session.selection == 9)
        #expect(fixture.controller.panel.perform(.sectionUp))
        #expect(fixture.session.selection == 4)

        let editor = NSTextView()
        fixture.controller.currentEventOverride = makeKeyEvent(keyCode: kVK_PageDown, modifiers: [.function])
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.scrollPageDown(_:))))
        #expect(fixture.session.selection == 11)

        fixture.controller.currentEventOverride = makeKeyEvent(keyCode: kVK_PageUp, modifiers: [.function])
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.scrollPageUp(_:))
            ))
        let expectedPageUp = max(
            0, 11 - PanelMetrics.visibleRows(forPanelHeight: fixture.controller.panel.frame.height))
        #expect(fixture.session.selection == expectedPageUp)
    }

    @Test func jumpsDoNothingWithActionsOpenOrRowsCovered() {
        let fixture = ControllerFixture()
        let rows = (0..<12).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.core.state.withLock { state in
            state.itemKeys = rows.indices.map { "apps:a\($0)" }
            state.rowActions["apps:a0"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open")
            ]
        }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))

        fixture.controller.openActions()
        #expect(fixture.controller.panel.perform(.sectionDown))
        #expect(fixture.session.selection == 0)
        fixture.controller.closeActions()

        fixture.session.enter(.plugin("demo"))
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 2, rows: rows))
        fixture.session.pluginStatus = "Loading"
        #expect(fixture.controller.panel.perform(.sectionDown))
        #expect(fixture.session.selection == 0)
    }

    @Test func jumpsWaitForMarkedText() {
        let fixture = ControllerFixture()
        let rows = (0..<12).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))

        let editor = NSTextView()
        editor.setMarkedText(
            "a", selectedRange: NSRange(location: 1, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0))
        fixture.controller.currentEventOverride = makeKeyEvent(keyCode: kVK_PageDown, modifiers: [.function])
        let handled = fixture.controller.control(
            fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.scrollPageDown(_:)))
        #expect(!handled)
        #expect(fixture.session.selection == 0)
    }

    @Test func controlNAndPMoveTheSelection() {
        let fixture = ControllerFixture()
        let rows = (0..<4).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))

        // Standard macOS binds ^n to moveDown: and ^p to moveUp:; neither matches a row shortcut.
        let ctrlN = PanelCommand.forKey(characters: "n", modifiers: .control, keyCode: UInt16(kVK_ANSI_N))
        if case .rowShortcut(let s) = ctrlN {
            #expect(!fixture.controller.panel.perform(.rowShortcut(s)))
        }
        let editor = NSTextView()
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:))))
        #expect(fixture.session.selection == 1)
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.session.selection == 0)
    }

    @Test func vimKeysOnlyWithTheSetting() {
        let offJ = PanelCommand.forKey(
            characters: "j", modifiers: .control, keyCode: UInt16(kVK_ANSI_J), vimKeys: false)
        let offK = PanelCommand.forKey(
            characters: "k", modifiers: .control, keyCode: UInt16(kVK_ANSI_K), vimKeys: false)
        #expect(offJ != .selectNext)
        #expect(offK != .selectPrevious)

        let onJ = PanelCommand.forKey(characters: "j", modifiers: .control, keyCode: UInt16(kVK_ANSI_J), vimKeys: true)
        let onK = PanelCommand.forKey(characters: "k", modifiers: .control, keyCode: UInt16(kVK_ANSI_K), vimKeys: true)
        #expect(onJ == .selectNext)
        #expect(onK == .selectPrevious)

        let fixture = ControllerFixture()
        let rows = (0..<4).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))

        fixture.controller.panel.vimNavigationKeys = true
        #expect(fixture.controller.panel.perform(.selectNext))
        #expect(fixture.session.selection == 1)
        #expect(fixture.controller.panel.perform(.selectPrevious))
        #expect(fixture.session.selection == 0)
    }

    @Test func vimKeysWaitForMarkedText() throws {
        let fixture = ControllerFixture()
        let rows = (0..<4).map { ResultRow(title: "Row \($0)", iconKey: "k\($0)", kind: 0) }
        fixture.controller.show()
        fixture.session.textChanged("r")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))
        fixture.controller.panel.vimNavigationKeys = true

        let editor = try #require(fixture.editor)
        editor.setMarkedText(
            "a", selectedRange: NSRange(location: 1, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0))
        #expect(fixture.controller.panel.perform(.selectNext))
        #expect(fixture.session.selection == 0)
        #expect(fixture.controller.panel.perform(.selectPrevious))
        #expect(fixture.session.selection == 0)

        editor.unmarkText()
        #expect(fixture.controller.panel.perform(.selectNext))
        #expect(fixture.session.selection == 1)
    }

    @Test func optionReturnRunsTheTertiaryEntry() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.itemKeys = ["clipboard:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"]
            state.rowActions[state.itemKeys[0]] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Paste", footer: "Paste"),
                RowAction(
                    kind: .activate, pick: .plainText,
                    shortcut: Shortcut(.letter("V"), hasPrimary: true, hasShift: true, hasAlt: true),
                    title: "Paste as Plain Text", isTertiary: true),
            ]
        }
        fixture.controller.show()
        fixture.session.textChanged("c")
        fixture.session.deliver(
            FakeBlock(queryNo: 1, blockNo: 1, rows: [ResultRow(title: "Clip", iconKey: "c", kind: 3)]))

        let editor = NSTextView()
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:))
            ))
        let picks = fixture.core.state.withLock { $0.picks }
        #expect(picks == [.plainText])
    }

    @Test func optionReturnInsertsNoNewline() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.itemKeys = ["apps:com.apple.Safari"]
            state.rowActions["apps:com.apple.Safari"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open")
            ]
        }
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "saf"
        fixture.session.textChanged("saf")
        fixture.session.deliver(
            FakeBlock(queryNo: 1, blockNo: 1, rows: [ResultRow(title: "Safari", iconKey: "s", kind: 0)]))

        let editor = NSTextView()
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:))
            ))
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.insertLineBreak(_:))
            ))
        #expect(fixture.controller.content.field.stringValue == "saf")
        #expect(fixture.core.state.withLock { $0.activations }.isEmpty)
    }

    @Test func optionReturnSkipsAFilteredEntry() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.itemKeys = ["apps:com.not.Running"]
            state.rowActions["apps:com.not.Running"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open"),
                RowAction(kind: .quitApp, title: "Quit", whileRunning: true, isTertiary: true),
            ]
        }
        fixture.controller.show()
        fixture.session.textChanged("n")
        fixture.session.deliver(
            FakeBlock(queryNo: 1, blockNo: 1, rows: [ResultRow(title: "App", iconKey: "a", kind: 0)]))

        let editor = NSTextView()
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor,
                doCommandBy: #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:))
            ))
        #expect(fixture.core.state.withLock { $0.activations }.isEmpty)
    }

    @Test func upAtTheTopRecallsTheLastSearch() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.queryHistoryEntries = ["safari", "notes"]
        }
        fixture.controller.show()

        let editor = NSTextView()
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue == "safari")
        #expect(fixture.session.text == "safari")
        #expect(fixture.core.state.withLock { $0.queryHistoryCalls } == 1)
    }

    @Test func recallWalksBackAndForward() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.queryHistoryEntries = ["first", "second"]
        }
        fixture.controller.show()
        let editor = NSTextView()

        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue == "first")
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue == "second")
        // History is read once when recall starts, never per key.
        #expect(fixture.core.state.withLock { $0.queryHistoryCalls } == 1)

        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:))))
        #expect(fixture.controller.content.field.stringValue == "first")
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:))))
        #expect(fixture.controller.content.field.stringValue.isEmpty)
    }

    @Test func anEditEndsRecall() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.queryHistoryEntries = ["first", "second"]
        }
        fixture.controller.show()
        let editor = NSTextView()

        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue == "first")

        fixture.controller.content.field.stringValue = "first edited"
        fixture.session.textChanged("first edited")
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue == "first edited")
    }

    @Test func recallOnlyFromAnEmptyRootField() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { state in
            state.queryHistoryEntries = ["first"]
        }
        fixture.controller.show()
        let editor = NSTextView()

        fixture.controller.content.field.stringValue = "typed"
        fixture.session.textChanged("typed")
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue == "typed")

        fixture.session.enter(.clipboard)
        fixture.controller.content.field.stringValue = ""
        #expect(
            fixture.controller.control(
                fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(fixture.controller.content.field.stringValue.isEmpty)
        #expect(fixture.core.state.withLock { $0.queryHistoryCalls } == 0)
    }

    @Test func recorderRefusesTheNewPanelKeys() {
        let cases: [(Int, NSEvent.ModifierFlags)] = [
            (kVK_UpArrow, .command),
            (kVK_DownArrow, .command),
            (kVK_UpArrow, .option),
            (kVK_DownArrow, .option),
            (kVK_Return, .option),
            (kVK_ANSI_N, .control),
            (kVK_ANSI_P, .control),
            (kVK_ANSI_J, .control),
            (kVK_ANSI_K, .control),
        ]
        for (keyCode, flags) in cases {
            let result = RecorderCombo.combo(keyCode: UInt16(keyCode), flags: flags)
            #expect(result == .failure(.reserved), "keyCode=\(keyCode) flags=\(flags.rawValue)")
        }
    }

    @Test func tertiaryActionWithoutShortcutShowsOptionReturnInActionList() {
        let action = RowAction(kind: .openWith, shortcut: nil, title: "Open With\u{2026}", isTertiary: true)
        let item = PanelActionItem(action)
        #expect(item.shortcut == "⌥↵")

        let withOwnShortcut = RowAction(
            kind: .openWith,
            shortcut: Shortcut(.letter("O"), hasPrimary: true, hasAlt: true),
            title: "Open With\u{2026}",
            isTertiary: true
        )
        #expect(PanelActionItem(withOwnShortcut).shortcut == "⌘⌥O")
    }
}

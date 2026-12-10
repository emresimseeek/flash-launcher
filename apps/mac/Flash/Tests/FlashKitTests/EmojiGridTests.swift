import AppKit
import FlashCore
import FlashTestSupport
import Foundation
import Testing

@testable import FlashKit

@Suite("Emoji Grid & Search")
@MainActor
struct EmojiGridTests {
    private static func sampleRows(count: Int = 12) -> [ResultRow] {
        (0..<count).map { idx in
            ResultRow(
                title: "E\(idx)",
                subtitle: "emoji_\(idx)",
                iconKey: "",
                accessory: idx < 6 ? "Smileys & Emotion" : "Food & Drink",
                kind: ResultRow.emojiKind)
        }
    }

    @Test("Entering emoji scope activates EmojiGridHostView and populates items")
    func enteringEmojiScopeShowsGrid() {
        let f = ControllerFixture()
        f.controller.enter(.emoji)
        #expect(f.session.scope == .emoji)
        #expect(f.controller.listHeader == "Emoji")

        let queryNo = f.session.latestQueryNo
        f.session.deliver(FakeBlock(queryNo: queryNo, blockNo: 1, rows: Self.sampleRows()))

        #expect(f.controller.content.showsEmojiGrid)
        #expect(f.controller.content.emojiGrid.model.items.count == 12)
        #expect(f.controller.content.emojiGrid.model.previewItem?.name == "emoji_0")
        #expect(kindLabel(for: ResultRow.emojiKind) == "Emoji")
        #expect(CommandSymbols.symbol(forIconKey: "emoji.search") == "face.smiling")
    }

    @Test("Arrow keys Left/Right/Up/Down step across grid columns and rows and Enter pastes")
    func arrowKeysNavigateGridAndEnterActivates() {
        let f = ControllerFixture()
        f.controller.applyAppearanceAndWindowSize(.default)
        f.controller.enter(.emoji)
        let queryNo = f.session.latestQueryNo
        f.session.deliver(FakeBlock(queryNo: queryNo, blockNo: 1, rows: Self.sampleRows(count: 12)))

        let tv = NSTextView()
        let control = f.controller.content.field
        tv.string = ""
        tv.setSelectedRange(NSRange(location: 0, length: 0))

        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveRight(_:))))
        #expect(f.session.selection == 1)
        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveRight(_:))))
        #expect(f.session.selection == 2)

        // Default launcher width uses 9 columns, so Down from index 2 lands on 2 + 9 = 11.
        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveDown(_:))))
        #expect(f.session.selection == 11)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 11)

        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveLeft(_:))))
        #expect(f.session.selection == 10)

        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveUp(_:))))
        #expect(f.session.selection == 1)

        // With non-empty typed text and selection == 0 mid-word, Left stays with the text field.
        f.controller.content.field.stringValue = "fire"
        tv.string = "fire"
        tv.setSelectedRange(NSRange(location: 2, length: 0))
        f.session.select(row: 0)
        #expect(!f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveLeft(_:))))
        #expect(!f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveRight(_:))))

        // When caret reaches the end of typed text, Right moves the grid and Enter activates primary.
        tv.setSelectedRange(NSRange(location: 4, length: 0))
        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveRight(_:))))
        #expect(f.session.selection == 1)
        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.insertNewline(_:))))
        #expect(f.core.state.withLock { $0.activations.last?.row } == 1)
        #expect(f.core.state.withLock { $0.picks.last } == .primary)
    }

    @Test("Category pill filter, tile click, and Cmd+Enter alternate copy delegate cleanly")
    func categoryFilterAndTileActivation() {
        let f = ControllerFixture()
        f.controller.enter(.emoji)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 1, rows: Self.sampleRows(count: 6)))

        f.controller.content.emojiGrid.model.onSelectCategory?("food")
        #expect(f.session.tagFilter == "food")

        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 2, rows: Self.sampleRows(count: 4)))
        #expect(f.controller.content.emojiGrid.model.selectedCategory == "food")

        f.controller.content.emojiGrid.model.onActivateTile?(2, .primary)
        #expect(f.core.state.withLock { $0.activations.last?.row } == 2)
        #expect(f.core.state.withLock { $0.picks.last } == .primary)

        f.controller.enter(.emoji)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 3, rows: Self.sampleRows(count: 4)))
        f.controller.content.emojiGrid.model.onSelectTile?(1)
        #expect(f.session.selection == 1)
        f.controller.run(.alternate)
        #expect(f.core.state.withLock { $0.activations.last?.row } == 1)
        #expect(f.core.state.withLock { $0.picks.last } == .alternate)
    }

    @Test("Real core with .emoji feature flag runs EN/TR queries, categories, and skin_tone")
    func realCoreEmojiIntegration() async throws {
        let scratch = Scratch("flashkit-emoji-real")
        let box = SessionBox()
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"),
            decimalSeparator: .dot,
            features: [.emoji]
        ) { event in
            switch event {
            case .results(let block):
                box.session?.deliver(CoreRowBlock(block))
            case .resultsStale:
                box.session?.resultsStale(visible: true)
            default:
                break
            }
        }
        let performer = FakePerformer()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let recorder = SessionRecorder()
        let session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        session.delegate = recorder
        box.session = session

        session.enter(.emoji)
        session.textChanged("ates")
        #expect(await eventually { session.block?.queryNo == session.latestQueryNo && (session.block?.count ?? 0) > 0 })
        #expect(session.block?.row(at: 0)?.title == "🔥")

        session.setTagFilter("food")
        session.textChanged("")
        #expect(
            await eventually {
                session.block?.queryNo == session.latestQueryNo
                    && session.block?.row(at: 0)?.accessory == "Food & Drink"
            })

        let settingsModel = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        settingsModel.setEmojiSkinTone("medium_dark")
        #expect(settingsModel.emojiSkinTone == "medium_dark")

        session.setTagFilter("")
        session.textChanged("waving hand")
        #expect(
            await eventually {
                session.block?.queryNo == session.latestQueryNo && session.block?.row(at: 0)?.title == "👋🏾"
            })

        session.activate(pick: .primary)
        #expect(recorder.performed.last?.0 == .pasteText("👋🏾"))
        session.activate(pick: .alternate)
        #expect(recorder.performed.last?.0 == .copyText("👋🏾"))
        session.activate(pick: .action3)
        #expect(recorder.performed.last?.0 == .copyText("waving hand"))
    }

    @Test("Emoji arrow keys yield to open actions menu and Left arrow leaves text editing when caret is mid/end")
    func arrowKeysRespectActionsMenuAndLeftArrowTextEditing() {
        let f = ControllerFixture()
        f.controller.applyAppearanceAndWindowSize(.default)
        f.core.state.withLock {
            $0.itemKeys = (0..<12).map { "emoji:\($0)" }
            $0.rowActions["emoji:0"] = [
                RowAction(kind: .activate, pick: .primary, title: "Paste Emoji"),
                RowAction(kind: .activate, pick: .alternate, title: "Copy Emoji"),
            ]
        }
        f.controller.enter(.emoji)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 1, rows: Self.sampleRows(count: 12)))

        let tv = NSTextView()
        let control = f.controller.content.field
        f.controller.content.field.stringValue = "frie"
        tv.string = "frie"
        tv.setSelectedRange(NSRange(location: 4, length: 0))
        f.session.select(row: 9)
        f.controller.content.emojiGrid.model.selectedIndex = 9

        // Caret at end of non-empty query with selection == 9: Left arrow stays with NSTextField editing.
        #expect(!f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveLeft(_:))))
        #expect(f.session.selection == 9)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 9)

        // Once caret reaches start of field, Left arrow resumes grid navigation.
        tv.setSelectedRange(NSRange(location: 0, length: 0))
        #expect(f.controller.control(control, textView: tv, doCommandBy: #selector(NSResponder.moveLeft(_:))))
        #expect(f.session.selection == 8)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 8)

        // When ⌘K actions menu is open, handleEmojiArrowCommand returns false for all arrow keys
        // and control(_:textView:doCommandBy:) leaves emoji grid selection untouched.
        f.session.select(row: 0)
        f.controller.content.emojiGrid.model.selectedIndex = 0
        f.controller.openActions()
        #expect(f.controller.actionsAreOpen)
        for selector in [
            #selector(NSResponder.moveUp(_:)),
            #selector(NSResponder.moveDown(_:)),
            #selector(NSResponder.moveLeft(_:)),
            #selector(NSResponder.moveRight(_:)),
        ] {
            #expect(!f.controller.handleEmojiArrowCommand(selector, textView: tv))
            _ = f.controller.control(control, textView: tv, doCommandBy: selector)
        }
        #expect(f.session.selection == 0)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 0)
        f.controller.closeActions()
    }

    @Test("Emoji grid UI selection stays synced on Vim navigation and page jumps")
    func gridSelectionStaysSyncedOnSessionMovesAndJumps() {
        let f = ControllerFixture()
        f.controller.applyAppearanceAndWindowSize(.default)
        f.controller.enter(.emoji)
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 1, rows: Self.sampleRows(count: 20)))

        #expect(f.session.selection == 0)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 0)

        // Vim ⌃J / ⌃K (moveDownOrRecall / moveUpOrRecall -> session.moveSelection).
        f.controller.moveDownOrRecall()
        #expect(f.session.selection == 1)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 1)

        f.controller.moveUpOrRecall()
        #expect(f.session.selection == 0)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 0)

        // PageDown / PageUp jumps via jumpList.
        f.controller.jumpList(.pageDown)
        #expect(f.session.selection > 0)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == f.session.selection)

        f.controller.jumpList(.pageUp)
        #expect(f.session.selection == 0)
        #expect(f.controller.content.emojiGrid.model.selectedIndex == 0)
    }
}

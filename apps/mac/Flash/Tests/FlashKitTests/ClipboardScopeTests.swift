import AppKit
import FlashCore
import Testing

@testable import FlashKit

let hexID = String(repeating: "0a", count: 32)

@MainActor
func clipRows(_ titles: [String], icon: String = "com.example.editor") -> [ResultRow] {
    titles.map { ResultRow(title: $0, iconKey: icon, kind: ResultRow.clipKind) }
}

@MainActor
@Suite struct ClipboardHistoryTests {
    /// A controller in the clipboard scope with three clip rows.
    func scope(_ f: ControllerFixture) {
        f.controller.frontAppName = { "TextEdit" }
        f.controller.show()
        f.controller.enterClipboardScope()
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: clipRows(["one", "two", "three"])))
    }

    @Test func emptyScopeShowsTheLine() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.enterClipboardScope()
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: []))
        #expect(f.controller.content.message.stringValue == "No clipboard history yet")
    }

    @Test func clipKeyIsClipboardColonHex() {
        #expect(LauncherController.clipID(fromItemKey: "clipboard:\(hexID)") == hexID)
        #expect(LauncherController.clipID(fromItemKey: "snippets:12") == nil)
        #expect(LauncherController.clipID(fromItemKey: "clipboard:abc") == nil)
        #expect(LauncherController.clipID(fromItemKey: "clipboard:\(hexID.uppercased())") == nil)
    }

    @Test func checkNowRunsWhenTheScopeOpens() {
        let f = ControllerFixture()
        var checks = 0
        f.controller.onClipboardScope = { checks += 1 }
        f.controller.show()
        f.controller.enterClipboardScope()
        #expect(checks == 1)
    }

    @Test func enterPastesTheClip() async {
        let f = ControllerFixture()
        let executor = ExecutorFixture()
        f.controller.executor = executor.executor
        f.core.state.withLock { $0.answers = [.success(.pasteClip(ExecutorFixture.clipID))] }
        scope(f)
        f.session.activate(pick: .primary)
        #expect(f.core.state.withLock { $0.picks } == [.primary])
        #expect(!f.controller.isShown, "the panel hides first; the front app keeps its focus")
        #expect(await eventually { executor.paster.clipPastes.count == 1 })
        #expect(executor.paster.clipCopies.isEmpty)
    }

    @Test func commandEnterCopiesOnly() {
        let f = ControllerFixture()
        let executor = ExecutorFixture()
        f.controller.executor = executor.executor
        f.core.state.withLock { $0.answers = [.success(.copyClip(ExecutorFixture.clipID))] }
        scope(f)
        f.controller.panel.perform(.alternate)
        #expect(f.core.state.withLock { $0.picks } == [.alternate])
        #expect(executor.paster.clipCopies.count == 1)
        #expect(executor.paster.clipPastes.isEmpty, "no ⌘V for a copy")
    }

    @Test func commandBackspaceDeletesAndKeepsTheSelectionIndex() {
        let f = ControllerFixture()
        f.controller.core = f.core
        f.core.state.withLock {
            $0.itemKeys = ["clipboard:\(String(repeating: "1", count: 64))", "clipboard:\(hexID)"]
            $0.rowActions = ["clipboard:\(hexID)": Scripted.clip]
        }
        scope(f)
        f.session.moveSelection(by: 1)
        #expect(f.controller.panel.perform(.deleteItem))
        #expect(f.core.state.withLock { $0.deletedClips } == [hexID])
        #expect(f.core.state.withLock { $0.activations.isEmpty }, "a delete is never a use")
        #expect(f.session.selection == 1)
        // Outside the clipboard scope ⌘⌫ stays the field's own.
        let other = ControllerFixture()
        other.controller.show()
        #expect(!other.controller.panel.perform(.deleteItem))
    }

    @Test func deleteReportsTheDeletedTextOnlyWhenTheDeleteWent() {
        let f = ControllerFixture()
        f.controller.core = f.core
        var removals: [ClipHistoryRemoval] = []
        f.controller.onClipHistoryRemoved = { removals.append($0) }
        f.core.state.withLock {
            $0.itemKeys = ["clipboard:\(hexID)"]
            $0.rowActions = ["clipboard:\(hexID)": Scripted.clip]
            $0.clipPayloads[hexID] = ClipPayload(kind: .text, text: "deleted words")
        }
        scope(f)
        f.core.state.withLock { $0.failNextWrite = FlashError(kind: .internal, message: "store") }
        #expect(f.controller.panel.perform(.deleteItem))
        #expect(removals.isEmpty, "a failed delete keeps the latest clip")
        #expect(f.controller.panel.perform(.deleteItem))
        #expect(f.core.state.withLock { $0.deletedClips } == [hexID])
        #expect(removals == [.one(text: "deleted words")])
    }

    @Test func removalKeepsTheLatestTextOnlyWhenAnotherClipWent() {
        #expect(ClipHistoryRemoval.one(text: "other").latestText(keeping: "latest") == "latest")
        #expect(ClipHistoryRemoval.one(text: " latest\n").latestText(keeping: "latest") == nil)
        #expect(ClipHistoryRemoval.one(text: nil).latestText(keeping: "latest") == nil, "unknown text clears")
        #expect(ClipHistoryRemoval.many.latestText(keeping: "latest") == nil)
        #expect(ClipHistoryRemoval.one(text: "other").latestText(keeping: nil) == nil)
        // A bulk removal keeps the latest text only while the core still holds it as its newest clip.
        #expect(ClipHistoryRemoval.many.latestText(keeping: "latest", newestStored: "latest") == "latest")
        #expect(ClipHistoryRemoval.many.latestText(keeping: "latest", newestStored: "older") == nil)
        #expect(ClipHistoryRemoval.many.latestText(keeping: nil, newestStored: "older") == nil)
        #expect(ClipHistoryRemoval.one(text: "latest").latestText(keeping: "latest", newestStored: "latest") == nil)
    }

    @Test func deleteRecentReportsARemovalOnlyWhenAClipWent() throws {
        let f = ControllerFixture()
        let scratch = Scratch("clip-delete-recent-removal")
        let core = try Core(dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot) { _ in }
        f.controller.core = core
        var removals: [ClipHistoryRemoval] = []
        f.controller.onClipHistoryRemoved = { removals.append($0) }
        let lastFiveMinutes = NSMenuItem()
        lastFiveMinutes.representedObject = NSNumber(value: Int64(5 * 60 * 1000))

        f.controller.pickDeleteRecentWindow(lastFiveMinutes)
        #expect(removals.isEmpty, "a window that held no clip keeps the latest clip")
        try core.clipboardChanged(.text("recent words"), sourceApp: nil)
        try core.flush(timeout: .seconds(10))
        f.controller.pickDeleteRecentWindow(lastFiveMinutes)
        #expect(removals == [.many])
    }

    @Test func clearKeepsAPinnedLatestClipAndForgetsAClearedOne() async throws {
        let scratch = Scratch("clip-clear-pinned-latest")
        let box = SessionBox()
        let randomKey: [UInt8] = Array(0..<32)
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot,
            features: [.snippetTemplates], randomKey: randomKey
        ) { event in
            switch event {
            case .results(let block):
                box.session?.deliver(CoreRowBlock(block))
            default:
                break
            }
        }
        let session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        box.session = session
        let model = ClipboardSettingsModel(core: core)
        var removals: [ClipHistoryRemoval] = []
        var latest: String? = "pinned words"
        // The same steps as the app delegate's handler, against the real core.
        model.onClipHistoryRemoved = { removal in
            removals.append(removal)
            latest = removal.latestText(keeping: latest, newestStored: ClipHistoryRemoval.newestStoredText(in: core))
        }

        model.confirmClear()
        #expect(model.clearedText == "Deleted 0 clips")
        #expect(removals.isEmpty, "a Clear that removed nothing keeps the latest clip")

        try core.clipboardChanged(.text("loose words"), sourceApp: nil)
        try core.clipboardChanged(.text("pinned words"), sourceApp: nil)
        try core.flush(timeout: .seconds(10))
        session.clear()
        session.enter(.clipboard)
        let listed = await eventually {
            guard let block = session.block, session.scope == .clipboard else { return false }
            return (0..<block.count).contains { block.row(at: $0)?.title == "pinned words" }
        }
        #expect(listed)
        let block = try #require(session.block)
        let row = try #require((0..<block.count).first { block.row(at: $0)?.title == "pinned words" })
        let key = try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(row))
        let id = try #require(LauncherController.clipID(fromItemKey: key))
        try core.setClipPinned(id: id, pinned: true)
        session.leaveScope()

        model.confirmClear()
        #expect(model.clearedText == "Deleted 1 clip")
        #expect(removals == [.many])
        #expect(latest == "pinned words", "the pinned latest clip Clear left stays")

        try core.clipboardChanged(.text("newer words"), sourceApp: nil)
        try core.flush(timeout: .seconds(10))
        latest = "newer words"
        model.confirmClear()
        #expect(removals == [.many, .many])
        #expect(latest == nil, "the cleared latest clip goes")
    }

    @Test func footerAndListUseCoreTemplates() {
        let f = ControllerFixture()
        f.core.state.withLock {
            $0.itemKeys = ["clipboard:\(hexID)"]
            $0.rowActions = ["clipboard:\(hexID)": Scripted.clip]
        }
        scope(f)
        #expect(f.controller.content.footerAction.stringValue.contains("Paste to TextEdit"))
        #expect(f.controller.content.footerAlternate.stringValue == "Copy ⌘↵")
        f.controller.panel.perform(.actions)
        let shown = f.controller.content.actionList.shown
        #expect(shown.map(\.name) == ["Paste to TextEdit", "Copy", "Delete"])
        #expect(shown.map(\.shortcut) == ["↵", "⌘↵", "⌘⌫"])
        // Without a front app's name the core's own word stays.
        #expect(Scripted.clip.map { PanelActionItem($0, frontApp: nil).name } == ["Paste", "Copy", "Delete"])
    }

    @Test func escapeOnEmptyQueryReturnsToRoot() {
        let f = ControllerFixture()
        scope(f)
        _ = f.controller.control(
            f.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(f.session.scope == .root)
    }

    @Test func clipboardRowsShowPreviewSourceIconAndThumbnail() {
        let scratch = Scratch("clip-rows")
        let icons = IconCache(folder: scratch.url.appending(path: "icons"))
        let thumbnails = ClipThumbnails(dataFolder: scratch.url, decode: { _, _ in nil })
        icons.thumbnails = thumbnails
        let appearance = NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        let plain = ResultRow(title: "copied", iconKey: "", kind: ResultRow.clipKind)
        #expect(icons.icon(for: plain, appearance: appearance) != nil, "a generic document icon")
        let image = ResultRow(title: "Image", iconKey: "images/\(hexID).png", kind: ResultRow.clipKind)
        #expect(icons.icon(for: image, appearance: appearance) != nil, "a generic image icon until the thumbnail")
        #expect(thumbnails.isPending("images/\(hexID).png"))
    }

    @Test func thumbnailKeyMustMatchTheImagePattern() {
        #expect(!ClipThumbnails.isImageKey("images/../x.png"))
        #expect(!ClipThumbnails.isImageKey("images/abc.png"))
        #expect(!ClipThumbnails.isImageKey("rich/\(hexID).png"))
        #expect(ClipThumbnails.isImageKey("images/\(hexID).png"))
        let thumbnails = ClipThumbnails(dataFolder: URL(filePath: "/"), decode: { _, _ in nil })
        #expect(thumbnails.image(forKey: "images/../x.png", pixels: 44) == nil)
        #expect(!thumbnails.isPending("images/../x.png"), "nothing is decoded for a bad key")
    }

    @Test func thumbnailCacheIsCappedAt200() {
        #expect(ClipThumbnails.cacheLimit == 200)
    }

    @Test func thumbnailForAScrolledOutRowIsDropped() async throws {
        let scratch = Scratch("thumbs")
        let image = try #require(
            CGContext(
                data: nil, width: 4, height: 4, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)?
                .makeImage())
        nonisolated(unsafe) let made = image
        let thumbnails = ClipThumbnails(dataFolder: scratch.url, decode: { _, _ in made })
        var visible = false
        thumbnails.isVisible = { _ in visible }
        var ready: [String] = []
        thumbnails.onReady = { ready.append($0) }
        let key = "images/\(hexID).png"
        #expect(thumbnails.image(forKey: key, pixels: 44) == nil)
        #expect(await eventually { !thumbnails.isPending(key) })
        #expect(!thumbnails.hasCached(key) && ready.isEmpty, "scrolled out before it was ready")
        visible = true
        _ = thumbnails.image(forKey: key, pixels: 44)
        #expect(await eventually { thumbnails.hasCached(key) })
        #expect(ready == [key])
    }
}

@MainActor
@Suite struct ClipboardScopeTests {
    @Test func showListClipboardEntersTheScope() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.enterClipboardScope()
        #expect(fixture.session.scope == .clipboard)
        #expect(fixture.controller.content.field.placeholderAttributedString?.string == "Search clipboard history")
        fixture.controller.content.field.stringValue = "note"
        fixture.textChanged()
        #expect(fixture.core.state.withLock { $0.clipboardSearches } == ["", "note"])
    }

    @Test func escapeInScopeReturnsToRootThenHides() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.enterClipboardScope()
        let editor = NSTextView()
        _ = fixture.controller.control(
            fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(fixture.session.scope == .root)
        #expect(fixture.controller.isShown)
        _ = fixture.controller.control(
            fixture.controller.content.field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(!fixture.controller.isShown)
    }

    @Test func backspaceOnEmptyFieldLeavesTheScope() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.enterClipboardScope()
        let handled = fixture.controller.control(
            fixture.controller.content.field, textView: NSTextView(),
            doCommandBy: #selector(NSResponder.deleteBackward(_:)))
        #expect(handled)
        #expect(fixture.session.scope == .root)
        let placeholder = fixture.controller.content.field.placeholderAttributedString?.string
        #expect(placeholder == PanelContentView.rootPlaceholder)
    }

    @Test func emptyScopeShowsNoHistoryYet() {
        let fixture = ControllerFixture()
        fixture.controller.show()
        fixture.controller.enterClipboardScope()
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, titles: []))
        #expect(fixture.controller.content.content == .message)
        #expect(fixture.controller.content.message.stringValue == "No clipboard history yet")
        #expect(fixture.controller.content.header.stringValue == "Clipboard History")
        #expect(!fixture.controller.content.header.isHidden, "the scope names itself above the line")
        fixture.controller.content.layoutSubtreeIfNeeded()
        #expect(fixture.controller.content.message.frame.minY >= fixture.controller.content.header.frame.maxY)
        // Back at the root a message has no header.
        _ = fixture.controller.control(
            fixture.controller.content.field, textView: NSTextView(),
            doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        fixture.controller.statusLine = "x"
        #expect(fixture.controller.content.header.isHidden)
    }
}

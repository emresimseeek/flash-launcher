import AppKit
import Carbon.HIToolbox
import Darwin
import FlashCore
import FlashTestSupport
import Foundation
import Synchronization
import Testing
import UniformTypeIdentifiers

@testable import FlashKit

/// Where one off-main file read ran, and the dataless policy its thread had while it ran.
struct FileRead: Equatable, Sendable {
    var isMainThread: Bool
    var policy: Int32

    static func here() -> FileRead {
        FileRead(
            isMainThread: Thread.isMainThread,
            policy: getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD))
    }
}

/// The file reads a fake made, recorded on whatever thread they ran.
final class FileReadLog: Sendable {
    private let reads = Mutex<[FileRead]>([])

    var all: [FileRead] { reads.withLock { $0 } }

    func record() {
        let read = FileRead.here()
        reads.withLock { $0.append(read) }
    }
}

/// A disk the shelf probes off the main thread while the test changes it. Call number `gatedCall`
/// waits for `gate` (bounded, so a regression fails instead of hanging) and answers `gatedAnswer`.
final class FakeShelfDisk: Sendable {
    let reads = FileReadLog()
    let gate = DispatchSemaphore(value: 0)
    private let present: Mutex<Set<String>>
    private let calls = Mutex(0)
    private let gatedCall: Int?
    private let gatedAnswer: Bool

    init(present: Set<String>, gatedCall: Int? = nil, gatedAnswer: Bool = true) {
        self.present = Mutex(present)
        self.gatedCall = gatedCall
        self.gatedAnswer = gatedAnswer
    }

    func remove(_ path: String) {
        present.withLock { _ = $0.remove(path) }
    }

    func probe(_ url: URL) -> FileShelfProbeResult {
        reads.record()
        let call = calls.withLock { count -> Int in
            count += 1
            return count
        }
        if call == gatedCall {
            _ = gate.wait(timeout: .now() + .seconds(5))
            return (gatedAnswer, 1_024, false)
        }
        let path = url.path(percentEncoded: false)
        return (present.withLock { $0.contains(path) }, 1_024, false)
    }
}

@Suite("Floating File Shelf")
@MainActor
struct FileShelfTests {
    private static let testScreen = NSRect(x: 0, y: 0, width: 1440, height: 900)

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

    @Test func addDeduplicatesEnforcesMax64AndSummarizesSize() {
        var model = FileShelfModel()
        let probe: (URL) -> (exists: Bool, byteSize: UInt64, isDirectory: Bool) = { url in
            if url.lastPathComponent.hasPrefix("missing") {
                return (false, 0, false)
            }
            if url.lastPathComponent.hasPrefix("dir") {
                return (true, 0, true)
            }
            return (true, 2_048, false)
        }

        let firstBatch = [
            URL(filePath: "/tmp/shelf/a.txt"),
            URL(filePath: "/tmp/shelf/./a.txt"),
            URL(filePath: "/tmp/shelf/dir-one"),
            URL(filePath: "/tmp/shelf/missing.txt"),
            URL(string: "https://example.com/not-a-file")!,
        ]
        let first = model.add(urls: firstBatch, fileProbe: probe)
        #expect(first.addedCount == 2)
        #expect(first.duplicateCount == 1)
        #expect(first.missingCount == 2)
        #expect(first.droppedByCapCount == 0)
        #expect(model.count == 2)
        #expect(model.totalBytes == 2_048)
        #expect(model.summaryText == "2 items \u{00B7} 2.0 KB")
        #expect(model.items[0].formattedSize == "2.0 KB")
        #expect(model.items[1].formattedSize == "Folder")

        // Fill up to max 64 and verify overflow is dropped cleanly.
        let overflowURLs = (0..<70).map { URL(filePath: "/tmp/shelf/file-\($0).bin") }
        let overflow = model.add(urls: overflowURLs, fileProbe: probe)
        #expect(model.count == FileShelfMetrics.maxCount)
        #expect(overflow.addedCount == FileShelfMetrics.maxCount - 2)
        #expect(overflow.droppedByCapCount == 70 - (FileShelfMetrics.maxCount - 2))
    }

    private func makeController(disk: FakeShelfDisk, shown: (@MainActor () -> Void)? = nil) -> FileShelfController {
        FileShelfController(
            presentPanel: { _ in shown?() },
            hidePanel: { _ in },
            copyTextHandler: { _ in },
            revealHandler: { _ in },
            fileProbe: { disk.probe($0) },
            visibleFrameProvider: { Self.testScreen }
        )
    }

    @Test func removeClearAndPruneMissingUpdateState() async {
        let paths = ["/tmp/shelf/1.txt", "/tmp/shelf/2.txt", "/tmp/shelf/3.txt"]
        let disk = FakeShelfDisk(present: Set(paths))
        let controller = makeController(disk: disk)

        controller.add(paths: paths, openShelf: true)
        #expect(controller.isVisible)
        #expect(await eventually { controller.count == 3 })

        // Delete one item on disk and prune.
        disk.remove("/tmp/shelf/2.txt")
        controller.pruneMissing()
        #expect(await eventually { controller.count == 2 })
        #expect(controller.items.map(\.displayName) == ["1.txt", "3.txt"])

        // Remove by ID.
        controller.remove(id: controller.items[0].id)
        #expect(controller.count == 1)
        #expect(controller.items[0].displayName == "3.txt")

        // Clear all.
        controller.clear()
        #expect(controller.isEmpty)
        #expect(controller.model.summaryText == "Empty")
    }

    @Test func hidePreservesItemsAndShortcutsActOnShelf() async throws {
        var shownCount = 0
        var hiddenCount = 0
        var copiedTexts: [String] = []
        var revealedBatches: [[URL]] = []
        let controller = FileShelfController(
            presentPanel: { _ in shownCount += 1 },
            hidePanel: { _ in hiddenCount += 1 },
            copyTextHandler: { copiedTexts.append($0) },
            revealHandler: { revealedBatches.append($0) },
            fileProbe: { _ in (true, 512, false) },
            visibleFrameProvider: { Self.testScreen }
        )

        controller.add(paths: ["/tmp/shelf/one.md", "/tmp/shelf/two.md"], openShelf: true)
        let panel = try #require(controller.panel)
        #expect(shownCount == 1)
        #expect(await eventually { controller.count == 2 })
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.styleMask.contains(.borderless))
        #expect(panel.styleMask.contains(.nonactivatingPanel))
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.isMovableByWindowBackground)
        #expect(panel.canBecomeKey)
        #expect(!panel.canBecomeMain)

        // Cmd+C copies all paths when no row is selected.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_C, modifiers: [.command], characters: "c")))
        #expect(copiedTexts == ["/tmp/shelf/one.md\n/tmp/shelf/two.md"])

        // Cmd+R reveals all URLs in Finder.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_R, modifiers: [.command], characters: "r")))
        #expect(revealedBatches.count == 1)
        #expect(
            revealedBatches[0].map { $0.path(percentEncoded: false) } == ["/tmp/shelf/one.md", "/tmp/shelf/two.md"])

        // Esc hides the panel while preserving items in memory.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_Escape, modifiers: [])))
        #expect(!controller.isVisible)
        #expect(hiddenCount == 1)
        #expect(controller.count == 2)

        // Delete removes an item, Cmd+W hides again preserving remaining item.
        controller.show()
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_Delete, modifiers: [])))
        #expect(controller.count == 1)
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_W, modifiers: [.command], characters: "w")))
        #expect(!controller.isVisible)
        #expect(controller.count == 1)
    }

    @Test func dragOutPasteboardWriterProvidesFileURLs() async throws {
        let controller = FileShelfController(
            presentPanel: { _ in },
            hidePanel: { _ in },
            copyTextHandler: { _ in },
            revealHandler: { _ in },
            fileProbe: { _ in (true, 4_096, false) },
            visibleFrameProvider: { Self.testScreen }
        )

        controller.add(paths: ["/tmp/shelf/a.pdf", "/tmp/shelf/b.pdf"], openShelf: true)
        #expect(await eventually { controller.count == 2 })
        let panel = try #require(controller.panel)
        let view = panel.shelfView
        view.layoutSubtreeIfNeeded()

        #expect(view.numberOfRows(in: view.table) == 2)
        let writer0 = view.tableView(view.table, pasteboardWriterForRow: 0) as? NSURL
        let writer1 = view.tableView(view.table, pasteboardWriterForRow: 1) as? NSURL
        #expect(writer0?.path == "/tmp/shelf/a.pdf")
        #expect(writer1?.path == "/tmp/shelf/b.pdf")

        // Verify drop callback routes URLs into the controller.
        view.onDropURLs?([URL(filePath: "/tmp/shelf/c.pdf")])
        #expect(await eventually { controller.count == 3 })
        #expect(view.summaryLabel.stringValue == "3 items \u{00B7} 12.0 KB")
    }

    @Test func probesRunOffTheMainThreadWithMaterializationOff() async {
        let disk = FakeShelfDisk(present: ["/tmp/shelf/a.txt"])
        let controller = makeController(disk: disk)

        controller.add(paths: ["/tmp/shelf/a.txt"], openShelf: false)
        #expect(await eventually { controller.count == 1 })
        controller.pruneMissing()
        #expect(await eventually { disk.reads.all.count == 2 })

        let offMain = FileRead(isMainThread: false, policy: IOPOL_MATERIALIZE_DATALESS_FILES_OFF)
        #expect(disk.reads.all == [offMain, offMain])
    }

    @Test func aSlowProbeDoesNotHoldBackShow() async {
        let disk = FakeShelfDisk(present: [], gatedCall: 1, gatedAnswer: true)
        defer { disk.gate.signal() }
        var shownCount = 0
        let controller = makeController(disk: disk, shown: { shownCount += 1 })

        controller.add(paths: ["/tmp/shelf/slow.txt"], openShelf: true)
        #expect(controller.isVisible)
        #expect(shownCount == 1)
        #expect(controller.isEmpty)

        disk.gate.signal()
        #expect(await eventually { controller.count == 1 })
    }

    @Test func anOlderPruneAnswerIsDropped() async {
        // Call 1 stages the file, call 2 (the first prune) is held and finds it gone, call 3 (the
        // newer prune) finds it, call 4 stages a marker that lands after both prune answers.
        let disk = FakeShelfDisk(
            present: ["/tmp/shelf/kept.txt", "/tmp/shelf/marker.txt"], gatedCall: 2, gatedAnswer: false)
        defer { disk.gate.signal() }
        let controller = makeController(disk: disk)
        controller.add(paths: ["/tmp/shelf/kept.txt"], openShelf: false)
        #expect(await eventually { controller.count == 1 })

        controller.pruneMissing()
        controller.pruneMissing()
        disk.gate.signal()
        controller.add(paths: ["/tmp/shelf/marker.txt"], openShelf: false)

        #expect(await eventually { controller.count == 2 })
        #expect(controller.items.map(\.displayName) == ["kept.txt", "marker.txt"])
    }

    @Test func clearDropsAnAddStillBeingProbed() async {
        let disk = FakeShelfDisk(present: ["/tmp/shelf/marker.txt"], gatedCall: 1, gatedAnswer: true)
        defer { disk.gate.signal() }
        let controller = makeController(disk: disk)

        controller.add(paths: ["/tmp/shelf/late.txt"], openShelf: false)
        controller.clear()
        disk.gate.signal()
        controller.add(paths: ["/tmp/shelf/marker.txt"], openShelf: false)

        #expect(await eventually { controller.count == 1 })
        #expect(controller.items.map(\.displayName) == ["marker.txt"])
    }

    @Test func theDefaultProbeReadsKindAndSize() throws {
        let scratch = Scratch("file-shelf-probe")
        let file = scratch.url.appending(path: "five.txt")
        try Data("hello".utf8).write(to: file)
        let folder = scratch.sub("folder")

        let fileEntry = FileShelfController.readEntry(atPath: file.path(percentEncoded: false))
        let folderEntry = FileShelfController.readEntry(atPath: folder)
        let gone = scratch.url.appending(path: "gone").path(percentEncoded: false)
        let goneEntry = FileShelfController.readEntry(atPath: gone)

        #expect(fileEntry.exists)
        #expect(fileEntry.byteSize == 5)
        #expect(!fileEntry.isDirectory)
        #expect(folderEntry.exists)
        #expect(folderEntry.isDirectory)
        #expect(!goneEntry.exists)
    }

    @Test func rowIconsComeFromTheTypeNotTheFile() {
        let source = CountingTypeIcons()
        let view = FileShelfContentView(frame: NSRect(x: 0, y: 0, width: 320, height: 400))
        view.fileIcons = FileIcons(source: source)
        view.render(
            items: [
                FileShelfItem(url: URL(filePath: "/tmp/shelf/shot.png"), byteSize: 1, isDirectory: false),
                FileShelfItem(url: URL(filePath: "/tmp/shelf/dir-one"), isDirectory: true),
            ],
            summary: "2 items"
        )

        _ = view.tableView(view.table, viewFor: nil, row: 0)
        _ = view.tableView(view.table, viewFor: nil, row: 1)

        #expect(source.types == ["public.png", "public.folder"])
    }

    /// A staged app or document package is a directory on disk; it shows its type's icon, as the
    /// launcher's file rows do, not a plain folder.
    @Test func packagesShowTheirTypeIconNotAFolder() {
        let source = CountingTypeIcons()
        let view = FileShelfContentView(frame: NSRect(x: 0, y: 0, width: 320, height: 400))
        view.fileIcons = FileIcons(source: source)
        view.render(
            items: [
                FileShelfItem(url: URL(filePath: "/tmp/shelf/Notes.rtfd"), isDirectory: true),
                FileShelfItem(url: URL(filePath: "/tmp/shelf/node.js"), isDirectory: true),
            ],
            summary: "2 items"
        )

        _ = view.tableView(view.table, viewFor: nil, row: 0)
        _ = view.tableView(view.table, viewFor: nil, row: 1)

        #expect(source.types == ["com.apple.rtfd", "public.folder"])
        let app = FileShelfItem(url: URL(filePath: "/tmp/shelf/Flash.app"), isDirectory: true)
        let dotted = FileShelfItem(url: URL(filePath: "/tmp/shelf/v1.2"), isDirectory: true)
        let plain = FileShelfItem(url: URL(filePath: "/tmp/shelf/dir-one"), isDirectory: true)
        let hidden = FileShelfItem(url: URL(filePath: "/tmp/shelf/.bundle"), isDirectory: true)
        let file = FileShelfItem(url: URL(filePath: "/tmp/shelf/notes.txt"), byteSize: 1)
        #expect(!FileShelfContentView.showsFolderIcon(app))
        #expect(FileShelfContentView.showsFolderIcon(dotted))
        #expect(FileShelfContentView.showsFolderIcon(plain))
        #expect(FileShelfContentView.showsFolderIcon(hidden))
        #expect(!FileShelfContentView.showsFolderIcon(file))
        let scripted = FileShelfItem(url: URL(filePath: "/tmp/shelf/node.js"), isDirectory: true)
        #expect(FileShelfContentView.showsFolderIcon(scripted))
    }

    /// `app` asked as a plain extension is the declared file type, which is not a package; asked as
    /// a package it is the app bundle type.
    @Test func appExtensionIsADeclaredPackageType() {
        #expect(FileIcons.packageType(forExtension: "app")?.conforms(to: .package) == true)
        #expect(FileIcons.packageType(forExtension: "rtfd") != nil)
        #expect(FileIcons.packageType(forExtension: "js") == nil)
        #expect(FileIcons.packageType(forExtension: "2") == nil)
    }

    @Test func launcherActionsWireFilesSelectionAndBufferToFileShelf() {
        let fixture = ControllerFixture()
        var addedBatches: [[String]] = []
        fixture.controller.onAddPathsToFileShelf = { addedBatches.append($0) }

        // 1. Files row gets "Add to File Shelf" in Cmd+K and via Option+Cmd+B.
        let filePath = "/tmp/shelf-test-doc.pdf"
        let fileRow = ResultRow(title: "doc.pdf", subtitle: "/tmp", iconKey: filePath, kind: ResultRow.fileKind)
        fixture.core.state.withLock { state in
            state.itemKeys = ["files:0"]
            state.rowActions["files:0"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open")
            ]
        }
        fixture.controller.show()
        fixture.controller.enter(.files)
        fixture.session.textChanged("doc")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 1, rows: [fileRow]))

        #expect(fixture.controller.canAddSelectedRowToFileShelf)
        fixture.controller.openActions()
        #expect(fixture.controller.content.actionList.shown.contains { $0.name == FileShelfAction.title })
        fixture.controller.runAction(FileShelfAction.rowAction)
        #expect(addedBatches == [[filePath]])
        #expect(!fixture.controller.isShown)

        // 2. Finder Selection summary row adds all kept selection paths.
        let selPaths = ["/tmp/sel-1.png", "/tmp/sel-2.png"]
        fixture.controller.appObjects.keptSelectionPaths = { selPaths }
        let selRow = ResultRow(
            title: "2 items selected", subtitle: "Finder", iconKey: "", kind: ResultRow.fileSelectionKind)
        fixture.core.state.withLock { state in
            state.itemKeys = ["filesel:summary"]
            state.rowActions["filesel:summary"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open")
            ]
        }
        fixture.controller.show()
        fixture.controller.enter(.fileSelection)
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 2, rows: [selRow]))
        #expect(fixture.controller.canAddSelectedRowToFileShelf)
        #expect(fixture.controller.runRowShortcut(FileShelfAction.shortcut))
        #expect(addedBatches.last == selPaths)

        // 3. File Buffer row also supports "Add to File Shelf".
        let bufPath = "/tmp/buffer-item.txt"
        let bufRow = ResultRow(title: "buffer-item.txt", subtitle: "/tmp", iconKey: bufPath, kind: ResultRow.fileKind)
        fixture.core.state.withLock { state in
            state.itemKeys = ["filebuffer:0"]
            state.rowActions["filebuffer:0"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open")
            ]
        }
        fixture.controller.show()
        fixture.controller.enter(.fileBuffer)
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 3, rows: [bufRow]))
        #expect(fixture.controller.canAddSelectedRowToFileShelf)
        #expect(fixture.controller.addSelectedRowToFileShelf())
        #expect(addedBatches.last == [bufPath])

        // 4. Plain app row does NOT show "Add to File Shelf".
        let appRow = ResultRow(
            title: "Safari", subtitle: "Application", iconKey: "com.apple.Safari", kind: ResultRow.appKind)
        fixture.core.state.withLock { state in
            state.itemKeys = ["apps:com.apple.Safari"]
            state.rowActions["apps:com.apple.Safari"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open")
            ]
        }
        fixture.controller.show()
        fixture.session.enter(.root)
        fixture.session.textChanged("saf")
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 4, rows: [appRow]))
        #expect(!fixture.controller.canAddSelectedRowToFileShelf)
        fixture.controller.openActions()
        #expect(!fixture.controller.content.actionList.shown.contains { $0.name == FileShelfAction.title })
    }
}

import AppKit
import FlashCore
import Foundation
import Quartz
import Testing
import UniformTypeIdentifiers

@testable import FlashKit

private let notePath = "/Users/flash-test/Projects/flash-ui-note.txt"
private let folderPath = "/Users/flash-test/Projects/flash-ui-folder"

@MainActor
private func fileRows() -> [ResultRow] {
    [
        ResultRow(
            title: "flash-ui-note.txt", subtitle: "/Users/flash-test/Projects", iconKey: notePath,
            kind: ResultRow.fileKind),
        ResultRow(
            title: "flash-ui-folder", subtitle: "/Users/flash-test/Projects", iconKey: folderPath,
            kind: ResultRow.dirKind),
        ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind),
    ]
}

/// A launcher over a fake core and a fake preview panel, in the files scope with three rows.
@MainActor
private struct FilesFixture {
    let core = FakeCore()
    let performer = FakePerformer()
    let scheduler = ManualScheduler()
    let log = RecordingLogSink()
    let preview = FakePreviewPanel()
    let stat = FakeDiskStat([notePath: file, folderPath: folder])
    let session: SearchSession
    let controller: LauncherController
    let workspace = NotificationCenter()
    let copied = Box<[String]>([])
    let statuses = Box<[String?]>([])

    init() {
        session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler, notificationCenter: workspace,
                previewPanel: preview))
        controller.diskStat = stat
        controller.homeFolder = "/Users/flash-test"
        let copied = self.copied
        let statuses = self.statuses
        controller.onCopy = { copied.value.append($0) }
        controller.onActionStatus = { statuses.value.append($0) }
        core.state.withLock {
            $0.itemKeys = ["files:" + notePath, "files:" + folderPath, "apps:com.apple.Safari"]
            $0.rowActions["files:" + notePath] = Scripted.file
            $0.rowActions["files:" + folderPath] = Scripted.folder
            $0.rowActions["apps:com.apple.Safari"] = Scripted.appSearch
        }
    }

    func enter(rows: [ResultRow] = fileRows()) {
        controller.show()
        controller.enterFilesScope()
        controller.content.field.stringValue = "flash"
        controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: controller.content.field))
        session.deliver(FakeBlock(queryNo: session.latestQueryNo, rows: rows))
    }

    func command(_ selector: Selector) -> Bool {
        guard let editor = controller.content.field.currentEditor() as? NSTextView else {
            return controller.control(controller.content.field, textView: NSTextView(), doCommandBy: selector)
        }
        return controller.control(controller.content.field, textView: editor, doCommandBy: selector)
    }
}

@MainActor
@Suite struct FilesScopeTests {
    @Test func searchFilesRowEntersTheScope() {
        let f = FilesFixture()
        f.core.state.withLock { $0.answers = [.success(.showList("files"))] }
        f.controller.show()
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, titles: ["Search Files"]))
        f.controller.session(f.session, perform: .showList("files"), row: nil)
        #expect(f.session.scope == .files)
        #expect(f.controller.isShown, "the panel stays and lists files")
    }

    // The real-app step reads the hint through AX: the field's label carries it, as AX gives an
    // attributed placeholder no value of its own.
    @Test func scopePlaceholderReachesAccessibility() {
        let f = FilesFixture()
        f.controller.enterFilesScope()
        #expect(f.controller.content.field.placeholderAttributedString?.string == "Search files")
        #expect(f.controller.content.field.accessibilityLabel() == "Search files")
    }

    @Test func scopeHotkeyOpensThePanelInTheScope() {
        let f = FilesFixture()
        f.controller.enterFilesScope()
        #expect(f.controller.isShown)
        #expect(f.session.scope == .files)
    }

    @Test func emptyScopeShowsStatusAndMakesNoSearchCall() {
        let f = FilesFixture()
        f.controller.filesStatus = IndexStatus(state: .ready, entries: 412_300)
        f.controller.isFilesAccessDenied = true
        f.controller.enterFilesScope()
        #expect(f.core.state.withLock { $0.searches }.isEmpty)
        let text = f.controller.content.message.stringValue
        #expect(
            text
                == "Type to search your files and folders\nDesktop, Documents and Downloads are not searched: allow Full Disk Access in Settings > Files"
        )
        f.controller.filesStatus = IndexStatus(state: .scanning, scanned: 99)
        #expect(
            f.controller.content.message.stringValue
                == "Finding your files…\nDesktop, Documents and Downloads are not searched: allow Full Disk Access in Settings > Files"
        )
    }

    // The scope shows the failed and full lines as the menu does, before the state line.
    @Test func emptyScopeShowsFailedAndFullBeforeTheState() {
        let f = FilesFixture()
        f.controller.filesStatus = IndexStatus(state: .ready, entries: 412_300, isTruncated: true)
        f.controller.enterFilesScope()
        let lines = { f.controller.content.message.stringValue.components(separatedBy: "\n") }
        #expect(lines() == [FilesLine.full.text(scanned: 0)])
        f.controller.hasFilesFailed = true
        f.controller.isFilesAccessDenied = true
        f.controller.filesStatus = IndexStatus(state: .ready, entries: 412_300, isTruncated: true)
        #expect(lines().first == FilesLine.failed.text(scanned: 0))
        #expect(lines().count == 2, "the index line, then the access line")
        #expect(lines().last?.contains("Desktop, Documents and Downloads are not searched") == true)
    }

    @Test func escapeAndBackspaceLeaveTheScope() {
        let f = FilesFixture()
        f.controller.enterFilesScope()
        #expect(f.command(#selector(NSResponder.deleteBackward(_:))))
        #expect(f.session.scope == .root)
        f.controller.enterFilesScope()
        #expect(f.command(#selector(NSResponder.cancelOperation(_:))))
        #expect(f.session.scope == .root)
        #expect(f.controller.isShown, "the first Esc only leaves the scope")
    }

    @Test func subtitleShortensHome() {
        #expect(shortenedHome("/Users/flash-test/Projects", home: "/Users/flash-test") == "~/Projects")
        #expect(shortenedHome("/Users/flash-test", home: "/Users/flash-test/") == "~")
        #expect(shortenedHome("/Users/flash-tester/x", home: "/Users/flash-test") == "/Users/flash-tester/x")
        #expect(shortenedHome("/Applications", home: "/Users/flash-test") == "/Applications")
    }

    @Test func iconsByTypeNeverByFile() {
        let source = CountingTypeIcons()
        let icons = FileIcons(source: source)
        let look = NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        _ = icons.icon(name: "budget.xlsx", isFolder: false, appearance: look)
        _ = icons.icon(name: "other.xlsx", isFolder: false, appearance: look)
        _ = icons.icon(name: "Projects", isFolder: true, appearance: look)
        _ = icons.icon(name: "README", isFolder: false, appearance: look)
        #expect(source.types.count == 3, "one icon per type: xlsx, folder, data")
        #expect(source.types.contains("public.folder"))
        #expect(source.types.contains("public.data"))
    }

    // `xcodeproj` is declared only where Xcode is installed, so it is not asked here.
    @Test func packageNamesGetTheirDeclaredType() {
        let source = CountingTypeIcons()
        let icons = FileIcons(source: source)
        let look = NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        for name in ["Notes.rtfd", "Plugin.bundle", "Flash.app", "notes.txt", "odd.zzqx"] {
            _ = icons.icon(name: name, isFolder: false, appearance: look)
        }
        #expect(source.types.contains("com.apple.rtfd"))
        #expect(source.types.contains("com.apple.generic-bundle"))
        #expect(source.types.contains("public.plain-text"), "a declared file type is kept")
        let odd = FileIcons.type(forExtension: "zzqx")
        #expect(odd?.isDynamic == true)
        #expect(odd?.conforms(to: .package) == false, "an unknown file never gets a package icon")
        #expect(FileIcons.type(forExtension: "app")?.conforms(to: .application) == true)
    }

    /// The workspace's type icon as it is cost the "on" helper 20 MB of Core Animation memory over
    /// 20 root queries; one small bitmap per type does not.
    @Test func typeIconsAreKeptAsOneSmallBitmap() {
        let icons = FileIcons(source: LargeTypeIcons())
        let look = NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        let image = icons.icon(name: "budget.xlsx", isFolder: false, appearance: look)
        let pixels = image.representations.map { max($0.pixelsWide, $0.pixelsHigh) }
        #expect(pixels == [Int(FlashTokens.Icon.rasterSize)], "one bitmap at the cache size: \(pixels)")
        #expect(image.representations.allSatisfy { $0 is NSBitmapImageRep })
        #expect(image.size == NSSize(width: FlashTokens.Icon.rasterSize / 2, height: FlashTokens.Icon.rasterSize / 2))
        #expect(icons.icon(name: "other.xlsx", isFolder: false, appearance: look) === image, "one image per type")
    }

    @Test func iconCacheIsCapped() {
        let icons = FileIcons(source: CountingTypeIcons())
        let look = NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        for i in 0..<(FileIcons.capacity + 40) {
            _ = icons.icon(name: "f.ext\(i)", isFolder: false, appearance: look)
        }
        #expect(icons.cachedCount <= FileIcons.capacity)
    }

    @Test func enterOpensAndCommandEnterReveals() {
        let f = FilesFixture()
        f.enter()
        f.session.activate(pick: .primary)
        f.enter()
        f.session.activate(pick: .alternate)
        #expect(f.core.state.withLock { $0.picks } == [.primary, .alternate])
    }
}

@MainActor
@Suite struct FileActionsTests {
    @Test func openFailureTexts() {
        let fixture = ExecutorFixture()
        let stat = FakeDiskStat(["/r": folder])
        fixture.executor.diskStat = stat
        fixture.executor.fileRoots = { ["/r", "/Volumes/Gone"] }
        var gone: [String] = []
        fixture.executor.onFileGone = { gone.append($0) }
        fixture.performer.opensURLs = false
        fixture.executor.perform(.openFile("/r/missing.txt"), row: nil, origin: .panel)
        fixture.executor.perform(.openFile("/Volumes/Gone/a.txt"), row: nil, origin: .panel)
        stat.set("/r/there.txt", file)
        fixture.executor.perform(.openFile("/r/there.txt"), row: nil, origin: .panel)
        #expect(
            fixture.statuses.map(\.0) == [FileActionText.gone, FileActionText.diskGone, FileActionText.couldNotOpen])
        #expect(gone == ["/r/missing.txt"], "a missing file leaves the index at once")
        #expect(!fixture.log.lines.contains { $0.contains("/r/") }, "paths are never logged")
    }

    @Test func blockedRowIsCheckedBeforeOpenAndPreview() {
        let fixture = ExecutorFixture()
        let stat = FakeDiskStat(forbidden: ["/Users/flash-test/Desktop"])
        fixture.executor.diskStat = stat
        fixture.executor.isBlockedPath = { $0.hasPrefix("/Users/flash-test/Desktop") }
        fixture.executor.perform(.openFile("/Users/flash-test/Desktop/a.txt"), row: nil, origin: .panel)
        #expect(fixture.performer.urls.isEmpty)
        #expect(fixture.statuses.map(\.0) == [FileActionText.blocked])
        let f = FilesFixture()
        f.controller.isBlockedPath = { $0 == notePath }
        f.enter()
        f.controller.panel.perform(.quickLook)
        #expect(!f.preview.isVisible)
        #expect(f.statuses.value == [FileActionText.blocked])
    }

    @Test func copyPathWritesTheAbsolutePath() {
        let f = FilesFixture()
        f.enter()
        f.controller.runAction(Scripted.copyPath)
        #expect(f.copied.value == [notePath])
    }

    @Test func commandShiftCIsCopyPathOnFiles() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.copyName)
        #expect(f.copied.value == [notePath])
        // On an app row the same keys copy the name.
        f.session.moveSelection(by: 2)
        f.controller.panel.perform(.copyName)
        #expect(f.copied.value == [notePath, "Safari"])
    }

    @Test func actionListForFileRows() {
        let f = FilesFixture()
        f.enter()
        f.controller.openActions()
        #expect(
            f.controller.content.actionList.shown.map(\.name) == [
                "Open File", "Show in Finder", "Quick Look", "Copy Path",
            ])
    }

    @Test func footerVerbsForFilesAndFolders() {
        #expect(Scripted.file.first?.footer == "Open File")
        #expect(Scripted.folder.first?.footer == "Open Folder")
    }

    @Test func showListFilesRoutesToTheScope() {
        let fixture = ExecutorFixture()
        fixture.executor.perform(.showList("files"), row: nil, origin: .panel)
        #expect(fixture.lists.map(\.0) == ["files"])
    }
}

@MainActor
@Suite struct QuickLookTests {
    @Test func commandYTogglesOnFileRowsOnly() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        #expect(f.preview.isVisible)
        #expect(f.controller.quickLook.url?.path(percentEncoded: false) == notePath)
        f.controller.panel.perform(.quickLook)
        #expect(!f.preview.isVisible)
        f.session.moveSelection(by: 2)
        f.controller.panel.perform(.quickLook)
        #expect(!f.preview.isVisible, "an app row lists no Quick Look")
    }

    @Test func selectionChangeReloadsAndNonFileCloses() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        f.session.moveSelection(by: 1)
        #expect(f.controller.quickLook.url?.path(percentEncoded: false) == folderPath)
        #expect(f.preview.calls.filter { $0 == "reload" }.count >= 2)
        f.session.moveSelection(by: 1)
        #expect(!f.preview.isVisible)
    }

    // Moving the selection while the preview is open runs Cmd+Y's checks on the new row: a cloud
    // file is never handed to the preview (that would start its download), and a blocked row is
    // refused before any lstat. The preview closes with Cmd+Y's line.
    @Test func followChecksTheNewRowAsCommandYDoes() {
        let f = FilesFixture()
        let cloud = "/Users/flash-test/Projects/flash-ui-cloud.txt"
        let secret = "/Users/flash-test/Desktop/flash-ui-secret.txt"
        f.stat.set(cloud, DiskEntry(isDataless: true))
        f.controller.isBlockedPath = { $0.hasPrefix("/Users/flash-test/Desktop") }
        let rows = [
            fileRows()[0],
            ResultRow(title: "flash-ui-cloud.txt", subtitle: "", iconKey: cloud, kind: ResultRow.fileKind),
            fileRows()[0],
            ResultRow(title: "flash-ui-secret.txt", subtitle: "", iconKey: secret, kind: ResultRow.fileKind),
        ]
        f.core.state.withLock {
            $0.itemKeys = rows.map { "files:" + $0.iconKey }
            for row in rows { $0.rowActions["files:" + row.iconKey] = Scripted.file }
        }
        f.enter(rows: rows)
        f.controller.panel.perform(.quickLook)
        #expect(f.preview.isVisible)
        f.session.moveSelection(by: 1)
        #expect(!f.preview.isVisible)
        #expect(f.controller.quickLook.url?.path(percentEncoded: false) == notePath, "never handed the cloud file")
        #expect(f.statuses.value == [FileActionText.notDownloaded])
        f.session.moveSelection(by: 1)
        f.controller.panel.perform(.quickLook)
        #expect(f.preview.isVisible)
        f.session.moveSelection(by: 1)
        #expect(!f.preview.isVisible)
        #expect(f.statuses.value.last == FileActionText.blocked)
        #expect(!f.stat.asked.withLock { $0 }.contains(secret), "blocked first, before any lstat")
    }

    @Test func escapeClosesPreviewFirst() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        #expect(f.command(#selector(NSResponder.cancelOperation(_:))))
        #expect(!f.preview.isVisible)
        #expect(f.controller.isShown)
        #expect(f.session.scope == .files, "only the preview went")
    }

    @Test func hidingTheLauncherClosesThePreview() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        f.controller.hide(.escape)
        #expect(!f.preview.isVisible)
    }

    // The real preview is still on screen while it animates out, and takes the key the launcher
    // leaves; the hide closes it again, so it never outlives the launcher.
    @Test func hidingClosesAPreviewThatOutlivesItsFirstClose() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        #expect(f.preview.isVisible)
        f.preview.closesThatStay = 1
        f.controller.hide(.resignKey)
        #expect(!f.preview.isVisible)
    }

    /// The real preview can stay on screen through several closes (it animates out, and takes the
    /// key the launcher leaves): the hide keeps closing it on a short beat until it is gone, and
    /// each close first drops the preview's stale controller.
    @Test func hidingKeepsClosingThePreviewUntilItIsGone() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        f.preview.closesThatStay = 2
        f.controller.hide(.resignKey)
        let closes = { f.preview.calls.filter { $0 == "close" }.count }
        for _ in 0..<3 { f.scheduler.advance(by: LauncherController.previewCloseBeat) }
        #expect(!f.preview.isVisible)
        let once = closes()
        for _ in 0..<3 { f.scheduler.advance(by: LauncherController.previewCloseBeat) }
        #expect(closes() == once, "the chain stops once the preview is gone")
        #expect(Array(f.preview.calls.suffix(2)) == ["update", "close"])
    }

    @Test func thePreviewCloseChainIsCappedAndStopsOnShow() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        f.preview.closesThatStay = 1000
        let closes = { f.preview.calls.filter { $0 == "close" }.count }
        f.controller.hide(.resignKey)
        // The hide's own refresh runs at once and checks the preview too; only the chain is counted.
        f.scheduler.advance(by: .zero)
        let afterHide = closes()
        let beats = LauncherController.previewCloseTries + 10
        for _ in 0..<beats { f.scheduler.advance(by: LauncherController.previewCloseBeat) }
        // The chain's first close runs inside the hide, the rest one per beat, then it stops.
        #expect(closes() - afterHide == LauncherController.previewCloseTries - 1)
        f.controller.show()
        f.controller.hide(.resignKey)
        f.scheduler.advance(by: LauncherController.previewCloseBeat)
        f.controller.show()
        let shown = closes()
        for _ in 0..<beats { f.scheduler.advance(by: LauncherController.previewCloseBeat) }
        #expect(closes() == shown, "a show ends the chain")
    }

    /// After a scroll down the list, the selection back on row 0 brings the "Files" line above it
    /// into view too: a row never shows without its section's name.
    @Test func rowZeroShowsItsHeaderLineAfterAScroll() {
        let f = FilesFixture()
        let rows = (0..<20).map { ResultRow(title: "file \($0).txt", kind: ResultRow.fileKind) }
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        f.enter(rows: rows)
        f.controller.content.layoutSubtreeIfNeeded()
        f.session.moveSelection(by: 19)
        let table = f.controller.content.table
        #expect(!table.visibleRect.contains(table.rect(ofRow: 0)), "scrolled past the header")
        f.session.moveSelection(by: -19)
        #expect(f.session.selection == 0)
        #expect(table.visibleRect.contains(table.rect(ofRow: 0)), "the Files line is on screen")
    }

    /// A new block replaces the scope's rows while a lower row was selected: the selection lands on
    /// the first row, never on the "Files" header line, and ⌘K asks for that row of that block.
    @Test func aReplacedScopeBlockSelectsItsFirstRowNotTheHeader() {
        let f = FilesFixture()
        f.enter()
        _ = f.command(#selector(NSResponder.moveDown(_:)))
        #expect(f.session.selection == 1)
        f.controller.content.field.stringValue = "flash-ui-n"
        f.controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: f.controller.content.field))
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, blockNo: 7, rows: [fileRows()[0]]))
        #expect(f.controller.layout.lines == [.header("Files"), .row(0)])
        #expect(f.session.selection == 0)
        #expect(f.controller.content.table.selectedRow == 1, "the row's line, below the header")
        // A click on the header line moves nothing.
        f.controller.content.table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
        f.controller.tableViewSelectionDidChange(Notification(name: NSTableView.selectionDidChangeNotification))
        #expect(f.session.selection == 0)
        f.controller.panel.perform(.actions)
        let ref = f.core.state.withLock { $0.rowActionRefs.last }
        #expect(ref?.queryNo == f.session.latestQueryNo && ref?.blockNo == 7 && ref?.row == 0)
    }

    @Test func forwardedKeysMoveTheSelection() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        f.controller.previewKey(.down)
        #expect(f.session.selection == 1)
        f.controller.previewKey(.escape)
        #expect(!f.preview.isVisible)
    }

    @Test func resignKeyToThePreviewDoesNotHide() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        f.controller.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        #expect(f.controller.isShown, "the preview took the key; the launcher stays")
        f.controller.quickLook.close()
        f.controller.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        #expect(!f.controller.isShown, "without a preview a resign hides as before")
    }

    @Test func previewResignKeyHidesBothUnlessLauncherIsKey() {
        let f = FilesFixture()
        f.enter()
        f.controller.panel.perform(.quickLook)
        // The preview taking the key keeps both.
        f.controller.windowDidResignKey(Notification(name: NSWindow.didResignKeyNotification))
        #expect(f.controller.isShown)
        #expect(f.preview.isVisible)
        // Another app in front hides both.
        f.workspace.post(name: NSWorkspace.didActivateApplicationNotification, object: nil)
        #expect(!f.controller.isShown)
        #expect(!f.preview.isVisible)
    }

    @Test func dataSourceGivesOneFileURL() {
        let f = FilesFixture()
        f.enter()
        #expect(f.controller.quickLook.numberOfPreviewItems(in: nil) == 0)
        f.controller.panel.perform(.quickLook)
        #expect(f.controller.quickLook.numberOfPreviewItems(in: nil) == 1)
        let item = f.controller.quickLook.previewPanel(nil, previewItemAt: 0)
        #expect((item as? NSURL)?.path == notePath)
    }

    @Test func datalessFileShowsTheNotDownloadedLine() {
        let f = FilesFixture()
        f.stat.set(notePath, DiskEntry(isDataless: true))
        f.enter()
        f.controller.panel.perform(.quickLook)
        #expect(!f.preview.isVisible, "a preview would start the download")
        #expect(f.statuses.value == [FileActionText.notDownloaded])
    }

    @Test func controllerIsOwnedStrongly() {
        let f = FilesFixture()
        weak var controller = f.controller.quickLook
        #expect(controller != nil)
        #expect(controller === f.controller.quickLook)
    }

    // Once the preview itself is key the responder chain ends at the app's delegate, not at the
    // launcher, so the delegate answers like the launcher: in control whenever it is shown. The
    // test calls begin and end as the panel would; nothing is put on screen.
    @Test func appDelegateAlsoControlsThePreview() throws {
        let harness = DelegateHarness(scratch: Scratch("preview-delegate"))
        _ = harness.fakeWatchers()
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        #expect(!delegate.acceptsPreviewPanelControl(nil), "a hidden launcher has nothing to preview")
        controller.show()
        #expect(delegate.acceptsPreviewPanelControl(nil))
        #expect(controller.panel.acceptsPreviewPanelControl(nil), "the launcher gives the same answer")
        let preview = QLPreviewPanel.shared()!
        delegate.beginPreviewPanelControl(preview)
        #expect(controller.quickLook.isControlling)
        #expect(preview.dataSource === controller.quickLook)
        delegate.endPreviewPanelControl(preview)
        #expect(!controller.quickLook.isControlling)
        #expect(preview.dataSource == nil)
        controller.hide(.escape)
        #expect(!delegate.acceptsPreviewPanelControl(nil))
        delegate.shutdown()
    }

    @Test func onlyOnePresenterEverRuns() {
        #expect([PreviewMode.nonactivating, .activating].filter { $0 == shippedPreview }.count == 1)
    }

    @Test func previewKeysMapByKeyCode() {
        let esc = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
            characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53)
        #expect(esc.flatMap(QuickLookController.previewKey) == .escape)
    }
}

@MainActor
@Suite struct FilesSettingsTests {
    func model(_ core: FakeCore = FakeCore()) -> FilesSettingsModel {
        core.state.withLock {
            $0.settings["files.roots"] = "[\"~\", \"/Applications\"]"
            $0.settings["files.skip"] = "[\"node_modules\"]"
            $0.settings["files.skip_hidden"] = "true"
        }
        return FilesSettingsModel(core: core, home: "/Users/flash-test")
    }

    @Test func rootsAddRemoveWriteTomlArray() {
        let core = FakeCore()
        let m = model(core)
        #expect(m.roots.map(\.label) == ["Home", "/Applications"])
        m.pickFolder = { "/Volumes/Data/" }
        m.addRoot()
        m.removeRoot("/Applications")
        let writes = core.state.withLock { $0.setSettings }.filter { $0.0 == "files.roots" }.map(\.1)
        #expect(writes == ["[\"~\", \"/Applications\", \"/Volumes/Data\"]", "[\"~\", \"/Volumes/Data\"]"])
    }

    @Test func skipNamesAddRemoveAndCoreRefusal() {
        let core = FakeCore()
        let m = model(core)
        m.newSkip = "target"
        m.addSkip()
        #expect(core.state.withLock { $0.setSettings }.last?.1 == "[\"node_modules\", \"target\"]")
        core.state.withLock {
            $0.failNextWrite = FlashError(kind: .invalidArgument, message: "a name holds a path separator")
        }
        m.newSkip = "a/b"
        m.addSkip()
        #expect(m.error == "a name holds a path separator")
        #expect(m.newSkip == "a/b", "a refused name stays in the field")
    }

    @Test func skipHiddenToggleWrites() {
        let core = FakeCore()
        let m = model(core)
        m.setSkipHidden(false)
        #expect(core.state.withLock { $0.setSettings }.last! == ("files.skip_hidden", "false"))
    }

    @Test func rebuildCallsScan() {
        let m = model()
        var rebuilt = 0
        m.onRebuild = { rebuilt += 1 }
        m.rebuild()
        #expect(rebuilt == 1)
    }

    @Test func accessRowFollowsTheProbe() {
        let m = model()
        var granted = false
        m.snapshot = { FilesSnapshot(isAccessGranted: granted, status: nil, blocked: []) }
        m.refresh()
        #expect(m.accessText == FilesSettingsModel.deniedText)
        granted = true
        m.refresh()
        #expect(m.accessText == FilesSettingsModel.allowedText)
    }

    // A hand edit of `[files]` reaches the open page through the settings model's section reload.
    @Test func handEditRefreshesThePage() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings["files.roots"] = "[\"~\"]"
            $0.settings["files.skip"] = "[\"node_modules\"]"
            $0.settings["files.skip_hidden"] = "true"
        }
        let settings = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(settings.files.roots.map(\.label) == ["Home"])
        core.state.withLock {
            $0.settings["files.roots"] = "[\"~\", \"/Volumes/Work\"]"
            $0.settings["files.skip"] = "[\"node_modules\", \"target\"]"
            $0.settings["files.skip_hidden"] = "false"
        }
        settings.reload(section: "files")
        #expect(settings.files.roots.map(\.label) == ["Home", "/Volumes/Work"])
        #expect(settings.files.skip == ["node_modules", "target"])
        #expect(!settings.files.skipsHidden)
    }

    @Test func nonLocalAndBlockedRootsAreLabelled() {
        let core = FakeCore()
        let m = model(core)
        core.state.withLock {
            $0.settings["files.roots"] = "[\"~/Documents/x\", \"/Volumes/Share\", \"/Applications\"]"
        }
        m.snapshot = {
            FilesSnapshot(
                isAccessGranted: false, status: nil, blocked: ["/Users/flash-test/Documents"],
                nonLocal: ["/Volumes/Share"])
        }
        m.reload()
        #expect(m.roots.map(\.note) == [FilesSettingsModel.blockedNote, FilesSettingsModel.networkNote, nil])
    }
}

@MainActor
@Suite struct WelcomeFilesTests {
    @Test func welcomeFilesRowStates() {
        let f = PromptFixture(post: true, listen: true)
        let model = WelcomeModel(
            prompts: f.prompts, clipboard: FakeClipboard(), privacy: PasteboardPrivacy(), ownWrites: FakeOwnWrites(),
            probe: nil)
        var granted = false
        var opened = 0
        var answered = 0
        model.filesAccess = { granted }
        model.openFilesPane = { opened += 1 }
        model.onFilesAnswered = { answered += 1 }
        model.refresh()
        #expect(model.filesRow == .ask)
        #expect(model.isFilesUnanswered)
        model.allowFiles()
        #expect(model.filesRow == .waiting)
        #expect(opened == 1)
        granted = true
        model.refresh()
        #expect(model.filesRow == .allowed)
        #expect(answered == 1)
        model.skipFiles()
        #expect(model.filesRow == .skipped)
    }
}

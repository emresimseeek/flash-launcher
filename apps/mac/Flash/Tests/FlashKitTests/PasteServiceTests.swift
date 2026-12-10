import AppKit
import Carbon.HIToolbox
import FlashCore
import Testing

@testable import FlashKit

@MainActor
@Suite struct PasteServiceTests {
    @Test func restoreCountIsRememberedAndSkippedByTheWatcher() {
        let f = PasteFixture()
        f.paster.paste("temporary", restore: true)
        let written = f.pasteboard.changeCount
        #expect(f.paster.isOwnWrite(written))
        f.scheduler.advance(by: .milliseconds(300))
        let restored = f.pasteboard.changeCount
        #expect(restored == written + 1)
        #expect(f.paster.isOwnWrite(restored), "the restore's own count is skipped too")
        #expect(!f.paster.isOwnWrite(restored + 1), "the user's next copy is not")
    }

    @Test func restoreKeepsMarkerTypesAndAddsOnlyTheOwnMarker() throws {
        let f = PasteFixture()
        f.pasteboard.items = [
            SavedItem(entries: [
                ("public.utf8-plain-text", Data("secret".utf8)), (ClipMarkers.concealed, Data()),
            ])
        ]
        f.paster.paste("temporary", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        let item = try #require(f.pasteboard.restored.first?.first)
        let types = item.entries.map(\.type)
        #expect(types == ["public.utf8-plain-text", ClipMarkers.concealed, ClipMarkers.own])
        #expect(!types.contains(ClipMarkers.transient), "a restored copy is not temporary")
    }

    @Test func expansionPasteUsesTheTemporaryPaste() {
        let f = PasteFixture()
        #expect(f.paster.prepareTemporaryPaste())
        #expect(f.pasteboard.reads == 1, "the save happens before anything is erased")
        f.paster.paste("expanded", restore: true)
        #expect(f.pasteboard.reads == 1, "the prepared save is used, not a second read")
        #expect(f.pasteboard.writes.last?.markers == [ClipMarkers.transient, ClipMarkers.own])
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.first?.first?.entries.first?.data == Data("old".utf8))
    }

    @Test func overlappingPastesKeepTheOriginalClipboard() {
        let f = PasteFixture()
        f.paster.paste("one", restore: true)
        f.scheduler.advance(by: .milliseconds(100))
        #expect(f.paster.prepareTemporaryPaste(), "a pending restore's save carries over")
        f.paster.paste("two", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.count == 1)
        #expect(f.pasteboard.restored.first?.first?.entries.first?.data == Data("old".utf8))
    }

    @Test func secondPasteWithinTheRestoreDelayKeepsTheFirstSave() {
        let f = PasteFixture()
        f.paster.paste("one", restore: true)
        f.scheduler.advance(by: .milliseconds(200))
        f.paster.paste("two", restore: true)
        #expect(f.pasteboard.reads == 1, "Flash's own text is never saved as the user's clipboard")
        f.scheduler.advance(by: .milliseconds(200))
        #expect(f.pasteboard.restored.isEmpty, "the timer was re-armed by the second paste")
        f.scheduler.advance(by: .milliseconds(100))
        #expect(f.pasteboard.restored.count == 1)
        #expect(f.pasteboard.restored.first?.first?.entries.first?.data == Data("old".utf8))
    }

    @Test func pasteRunsTheWatcherCheckBeforeItsSave() {
        let f = PasteFixture()
        var order: [String] = []
        f.paster.beforeSave = { order.append("check at reads=\(f.pasteboard.reads)") }
        f.paster.paste("one", restore: true)
        #expect(order == ["check at reads=0"])
        _ = f.paster.prepareTemporaryPaste()
        #expect(order.count == 1, "a pending restore needs no new save, so no check")
    }

    @Test func defaultBehaviourWithoutProofKeepsTheZeroTenRule() {
        let f = PasteFixture()
        f.paster.privacy = PasteboardPrivacy()
        f.pasteboard.accessBehavior = PasteboardBehavior.default
        f.paster.paste("calc", restore: true)
        #expect(f.pasteboard.reads == 0, "PASTE_TEXT under Default without proof saves nothing")
    }

    @Test func defaultBehaviourFirstSaveIsTheExperiment() {
        let f = PasteFixture()
        let privacy = PasteboardPrivacy()
        f.paster.privacy = privacy
        f.pasteboard.accessBehavior = PasteboardBehavior.default
        #expect(f.paster.prepareTemporaryPaste(), "still Default right after: the read was silent")
        #expect(privacy.isSilentReadProven)
        f.paster.paste("expanded", restore: true)
        f.scheduler.advance(by: .milliseconds(300))
        #expect(f.pasteboard.restored.count == 1)
        // Proven for this launch: a later 0.10 paste restores too.
        f.paster.paste("calc", restore: true)
        #expect(f.pasteboard.reads == 2)
    }

    @Test func refusedPasteDropsThePreparedSave() {
        let f = PasteFixture()
        #expect(f.paster.prepareTemporaryPaste())
        f.access.granted = false
        #expect(f.paster.paste("snippet", restore: true) == .needsAccess)
        f.access.granted = true
        f.pasteboard.items = [SavedItem(entries: [("public.utf8-plain-text", Data("new".utf8))])]
        f.pasteboard.changeCount += 1
        #expect(f.paster.paste("snippet", restore: true) == .started)
        f.scheduler.advance(by: .milliseconds(400))
        #expect(
            f.pasteboard.restored.first?.first?.entries.first?.data == Data("new".utf8),
            "the user's newer copy comes back, never the stale save")
    }

    @Test func alertDuringTheWatcherCheckStopsTheSave() {
        let f = PasteFixture()
        let privacy = PasteboardPrivacy()
        f.paster.privacy = privacy
        f.pasteboard.accessBehavior = PasteboardBehavior.default
        // The watcher's check ran the experiment itself and its read raised the alert.
        f.paster.beforeSave = {
            privacy.contentRead(before: PasteboardBehavior.default, after: PasteboardBehavior.ask)
            f.pasteboard.accessBehavior = PasteboardBehavior.ask
        }
        #expect(!f.paster.prepareTemporaryPaste())
        #expect(f.pasteboard.reads == 0, "nothing is read under Ask")
    }

    @Test func askBehaviourRefusesThePreparedSave() {
        let f = PasteFixture()
        f.paster.privacy = PasteboardPrivacy()
        f.pasteboard.accessBehavior = PasteboardBehavior.ask
        #expect(!f.paster.prepareTemporaryPaste())
        #expect(f.pasteboard.reads == 0)
    }

    @Test func askAtStartThenAllowReadsNothingUntilTheRelaunch() {
        let f = PasteFixture()
        let privacy = PasteboardPrivacy()
        f.paster.privacy = privacy
        privacy.observe(PasteboardBehavior.ask)
        // The user moves Flash to Allow in the pane while it runs; macOS applies it only after a quit.
        f.pasteboard.accessBehavior = PasteboardBehavior.alwaysAllow
        #expect(!f.paster.prepareTemporaryPaste(), "before the watcher saw the move: the keyword stays")
        f.paster.paste("calc", restore: true)
        f.scheduler.advance(by: .seconds(1))
        #expect(f.pasteboard.reads == 0)
        privacy.observe(PasteboardBehavior.alwaysAllow)
        #expect(privacy.state == .relaunchNeeded)
        #expect(!f.paster.prepareTemporaryPaste(), "after the watcher saw it: still nothing until the relaunch")
        f.paster.paste("calc", restore: true)
        f.scheduler.advance(by: .seconds(1))
        #expect(f.pasteboard.reads == 0)
        #expect(f.pasteboard.restored.isEmpty)
    }

    @Test func denyAtStartThenDefaultRunsNoExperiment() {
        let f = PasteFixture()
        let privacy = PasteboardPrivacy()
        f.paster.privacy = privacy
        privacy.observe(PasteboardBehavior.alwaysDeny)
        f.pasteboard.accessBehavior = PasteboardBehavior.default
        privacy.observe(PasteboardBehavior.default)
        #expect(privacy.state == .relaunchNeeded)
        #expect(!f.paster.prepareTemporaryPaste())
        #expect(f.pasteboard.reads == 0)
        #expect(!privacy.hasRunExperiment, "a read before the relaunch is no proof either way")
    }

    @Test func clipPasteLeavesTheClipAndIsNotMarked() {
        let f = PasteFixture()
        let clip = ClipPayload(kind: .text, text: "from history")
        #expect(f.paster.pasteClip(clip) == .started)
        #expect(f.pasteboard.clipWrites == [clip])
        #expect(f.pasteboard.writes.isEmpty, "no marked temporary write")
        #expect(f.poster.posted.map(\.key.keyDown) == [true, false])
        f.scheduler.advance(by: .seconds(1))
        #expect(f.pasteboard.restored.isEmpty, "the clip stays on the clipboard")
    }

    @Test func copyClipPostsNoCommandVAndNeedsNoGrant() {
        let f = PasteFixture(granted: false)
        let clip = ClipPayload(kind: .text, text: "copied")
        #expect(f.paster.copyClip(clip) == .started)
        #expect(f.pasteboard.clipWrites == [clip])
        #expect(f.poster.posted.isEmpty)
        #expect(f.access.requests == 0)
    }

    @Test func missingClipFileShowsTheStatus() {
        let f = PasteFixture()
        f.pasteboard.isClipFileGone = true
        #expect(f.paster.pasteClip(ClipPayload(kind: .image, imagePath: "/gone.png")) == .fileGone)
        #expect(f.paster.copyClip(ClipPayload(kind: .image, imagePath: "/gone.png")) == .fileGone)
        #expect(f.poster.posted.isEmpty)
    }

    @Test func clipPasteWritesHtmlRtfFromSideFiles() throws {
        let scratch = Scratch("clip-side-files")
        let html = scratch.url.appending(path: "a.html")
        try Data("<b>x</b>".utf8).write(to: html)
        let clip = ClipPayload(
            kind: .text, text: "x", htmlPath: html.path(percentEncoded: false), rtfPath: "/flash-test-missing.rtf")
        let objects = try #require(clipObjects(clip) { try? Data(contentsOf: URL(filePath: $0)) })
        let item = try #require(objects.first as? NSPasteboardItem)
        #expect(item.string(forType: .string) == "x")
        #expect(item.data(forType: .html) == Data("<b>x</b>".utf8))
        #expect(item.data(forType: .rtf) == nil, "a missing side file is skipped")
    }

    @Test func clipPasteFilesAsUrls() throws {
        let scratch = Scratch("clip-files")
        let file = scratch.url.appending(path: "a.txt")
        try Data("a".utf8).write(to: file)
        let clip = ClipPayload(kind: .files, filePaths: [file.path(percentEncoded: false), "/flash-test-gone.txt"])
        let objects = try #require(clipObjects(clip) { _ in nil })
        #expect(objects.count == 1)
        #expect((objects.first as? NSURL)?.path == file.path(percentEncoded: false))
        #expect(clipObjects(ClipPayload(kind: .files, filePaths: ["/flash-test-gone.txt"])) { _ in nil } == nil)
    }

    @Test func everyActionKindRoutesToItsPerformer() async {
        let f = ExecutorFixture()
        let id = ExecutorFixture.clipID
        let all: [FlashAction] = [
            .openApp("/Applications/Safari.app"), .openFile("/tmp/x"), .openURL("https://example.com"),
            .copyText("c"), .pasteText("p"), .system("lock"), .showList("clipboard"), .pasteClip(id),
            .pasteCalcResult("4"), .revealFile("/tmp/x"), .flashCommand("settings"), .copyClip(id),
        ]
        for action in all {
            f.executor.perform(action, row: nil, origin: .panel)
        }
        #expect(await eventually { f.paster.pasted.count == 2 && f.paster.clipPastes.count == 1 })
        #expect(f.paster.clipCopies.count == 1)
        #expect(f.pasteboard.copies == ["c"])
        #expect(f.runner.ran == ["lock"])
        #expect(f.lists.map(\.0) == ["clipboard"])
        #expect(f.flashCommands == ["settings"])
    }

    @Test func pasteKeyFollowsLayout() {
        #expect(KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none).pasteKey() == 0x09)
        #expect(
            KeyLayout(primary: TableTranslator.turkishF, fallback: TableTranslator.none).pasteKey()
                == UInt16(kVK_ANSI_Period))
        #expect(KeyLayout(primary: TableTranslator.none, fallback: TableTranslator.none).pasteKey() == 0x09)
    }

    @Test func withoutPermissionPastePickOpensTheSheet() {
        let f = PasteFixture(granted: false)
        var opened = 0
        f.gate.onMissing = { opened += 1 }
        #expect(f.paster.paste("x", restore: true) == .needsAccess)
        #expect(f.paster.pasteClip(ClipPayload(kind: .text, text: "y")) == .needsAccess)
        #expect(opened == 2, "every paste pick asks again")
        #expect(f.access.requests == 0, "the sheet asks, not the bare prompt")
    }

    @Test func pasteIsNotReplayedAfterTheGrant() {
        let f = PasteFixture(granted: false)
        f.gate.onMissing = {}
        _ = f.paster.paste("x", restore: true)
        f.access.granted = true
        f.scheduler.advance(by: .seconds(5))
        #expect(f.pasteboard.writes.isEmpty, "the front app lost focus to the sheet; the user presses Enter again")
        #expect(f.poster.posted.isEmpty)
    }
}

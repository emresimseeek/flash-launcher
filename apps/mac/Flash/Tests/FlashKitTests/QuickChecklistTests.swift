import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Floating Always-on-Top Quick Checklist HUD")
@MainActor
struct QuickChecklistTests {
    @Test func crudCapsNormalizationReorderAndMarkdownExport() throws {
        let model = QuickChecklistModel()
        #expect(model.totalCount == 0)
        #expect(model.completedCount == 0)
        #expect(model.progressFraction == 0.0)
        #expect(model.headerTitle == "Checklist")
        #expect(model.exportMarkdown().isEmpty)

        // Whitespace-only input is rejected; newlines collapse; text clamps at 160 chars.
        #expect(model.add("   \n\t  ") == nil)
        let longRaw = "  " + String(repeating: "a", count: 200) + "\nline2  "
        let first = try #require(model.add(longRaw))
        #expect(first.text.count == QuickChecklistMetrics.maxTextLength)
        #expect(!first.text.contains("\n"))

        let second = try #require(model.add("Ship release notes"))
        let third = try #require(model.add("Verify checksums"))
        #expect(model.totalCount == 3)
        #expect(model.headerTitle == "Checklist \u{00B7} 0/3")

        // Move up/down and boundary guards.
        #expect(!model.move(id: first.id, direction: .up))
        #expect(!model.move(id: third.id, direction: .down))
        #expect(model.move(id: third.id, direction: .up))
        #expect(model.items.map(\.id) == [first.id, third.id, second.id])
        #expect(model.move(id: first.id, direction: .down))
        #expect(model.items.map(\.id) == [third.id, first.id, second.id])

        // Toggle completion and verify progress fraction + Markdown export.
        #expect(model.toggle(id: third.id))
        #expect(model.completedCount == 1)
        #expect(abs(model.progressFraction - (1.0 / 3.0)) < 0.001)
        #expect(model.headerTitle == "Checklist \u{00B7} 1/3")

        let md = model.exportMarkdown()
        #expect(md.contains("- [x] Verify checksums"))
        #expect(md.contains("- [ ] Ship release notes"))

        // Clear completed removes only done items.
        #expect(model.clearCompleted() == 1)
        #expect(model.totalCount == 2)
        #expect(model.completedCount == 0)

        // Remove single item, then verify 32-item hard cap.
        #expect(model.remove(id: first.id))
        #expect(model.totalCount == 1)

        model.clearAll()
        #expect(model.totalCount == 0)
        for index in 1...QuickChecklistMetrics.maxItems {
            #expect(model.add("Task \(index)") != nil)
        }
        #expect(model.totalCount == QuickChecklistMetrics.maxItems)
        #expect(model.add("Task 33 overflow") == nil)
        #expect(model.totalCount == QuickChecklistMetrics.maxItems)
    }

    @Test func atomicJsonFileStoreRoundTripAndCorruptFallback() throws {
        let scratch = Scratch("quick-checklist-store")
        let url = scratch.url.appending(path: QuickChecklistMetrics.storeFileName)
        let store = FileQuickChecklistStore(fileURL: url)

        // Missing file loads empty cleanly.
        #expect(store.load().isEmpty)

        let fixedDate = Date(timeIntervalSince1970: 1_760_000_000)
        let items = [
            QuickChecklistItem(text: "Draft spec", isDone: true, createdAt: fixedDate),
            QuickChecklistItem(text: "Run gate", isDone: false, createdAt: fixedDate),
        ]
        store.save(items)
        #expect(FileManager.default.fileExists(atPath: url.path(percentEncoded: false)))

        let reloaded = store.load()
        #expect(reloaded == items)

        // Corrupt JSON degrades safely to empty array.
        try Data("not-valid-json{".utf8).write(to: url, options: [.atomic])
        #expect(store.load().isEmpty)
    }

    @Test func concealedClipboardBlockedAndZeroTaskTextLogged() throws {
        let store = InMemoryQuickChecklistStore()
        let driver = RecordingQuickChecklistDriver()
        let log = RecordingLogSink()
        var clipText: String? = "SUPER_SECRET_TOKEN_999"
        var clipTypes: [String] = ["org.nspasteboard.ConcealedType", "public.utf8-plain-text"]
        var copiedMarkdown = ""

        let controller = QuickChecklistController(
            store: store,
            driver: driver,
            readClipboard: { (clipText, clipTypes) },
            copyText: { copiedMarkdown = $0 },
            log: log
        )

        // Concealed clipboard is rejected completely.
        #expect(controller.addFromClipboard() == nil)
        #expect(controller.model.totalCount == 0)

        // Plain clipboard text is accepted and persisted, but NEVER logged.
        clipText = "PRIVATE_TASK_TEXT_ALPHA"
        clipTypes = ["public.utf8-plain-text"]
        let added = try #require(controller.addFromClipboard())
        #expect(added.text == "PRIVATE_TASK_TEXT_ALPHA")
        #expect(store.saveCount == 1)

        #expect(controller.toggleItem(id: added.id))
        let md = controller.copyMarkdown()
        #expect(md == copiedMarkdown)
        #expect(md == "- [x] PRIVATE_TASK_TEXT_ALPHA\n")

        // Verify logs contain only counts and NEVER any task or secret text.
        #expect(
            log.lines.contains { $0.contains("quick_checklist") && $0.contains("total=1") && $0.contains("done=1") })
        for line in log.lines {
            #expect(!line.contains("SUPER_SECRET_TOKEN_999"))
            #expect(!line.contains("PRIVATE_TASK_TEXT_ALPHA"))
        }
    }

    @Test func livePanelZeroWindowWhileHiddenAndDraggableFloatingProperties() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveQuickChecklistDriver(screenFrameProvider: { visible }, ordersOnScreen: false)
        defer { liveDriver.tearDown() }

        // Zero panel while hidden.
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)

        let model = QuickChecklistModel()
        _ = model.add("Prepare demo")
        let second = try #require(model.add("Record clip"))
        _ = model.toggle(id: second.id)

        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true))
        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedItemCount == 2)
        #expect(panel.renderedHeaderTitle == "Checklist \u{00B7} 1/2")
        #expect(panel.isFloatingPanel)
        #expect(panel.becomesKeyOnlyIfNeeded)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        let docked = QuickChecklistModel.topRightFrame(in: visible)
        #expect(docked.origin.x == visible.maxX - QuickChecklistMetrics.panelWidth - QuickChecklistMetrics.screenMargin)
        #expect(
            docked.origin.y == visible.maxY - QuickChecklistMetrics.panelHeight - QuickChecklistMetrics.screenMargin)

        // Hiding releases the panel completely.
        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
    }

    @Test func appDelegateWiresQuickChecklistCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("quick-checklist-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let checklist = try #require(delegate.quickChecklist)
        #expect(!checklist.isShown)
        #expect(!delegate.model.isQuickChecklistVisible)

        // Open via Flash command.
        delegate.runFlashCommand("quick_checklist")
        #expect(checklist.isShown)
        #expect(delegate.model.isQuickChecklistVisible)

        // Add, toggle, export Markdown, and clear completed through commands & menu actions.
        let item = try #require(checklist.addItem("Ship v1"))
        #expect(checklist.toggleItem(id: item.id))
        #expect(delegate.model.quickChecklistSummary == "Checklist \u{00B7} 1/1")

        delegate.runFlashCommand("quick_checklist_copy")
        delegate.runFlashCommand("quick_checklist_clear_done")
        #expect(checklist.model.totalCount == 0)

        delegate.menuActions.toggleQuickChecklist()
        #expect(!checklist.isShown)
        #expect(!delegate.model.isQuickChecklistVisible)

        // Shutdown cleans up references cleanly.
        delegate.shutdown()
        #expect(delegate.quickChecklist == nil)
        #expect(!delegate.model.isQuickChecklistVisible)
    }
}

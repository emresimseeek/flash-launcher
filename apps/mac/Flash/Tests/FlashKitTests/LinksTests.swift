import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
@Suite("Links")
struct LinksTests {
    private static let lockKey = "commands:system.lock"
    private static let lockRow = ResultRow(
        title: "Lock Screen", subtitle: "", iconKey: "system.lock", accessory: "", kind: ResultRow.commandKind)
    private static let safariRow = ResultRow(
        title: "Safari", subtitle: "", iconKey: "com.apple.Safari", accessory: "", kind: ResultRow.appKind)
    private static let fileRow = ResultRow(
        title: "budget.pdf", subtitle: "/tmp/budget.pdf", iconKey: "/tmp/budget.pdf", accessory: "",
        kind: ResultRow.fileKind)

    private func configureLinks(on core: FakeCore) {
        core.state.withLock { state in
            state.parsedLinks["flash://item/commands%3Asystem.lock"] = .success(
                FlashLink(kind: .item, scope: .root, text: "", itemKey: Self.lockKey))
            state.parsedLinks["flash://search?text=budget&scope=files"] = .success(
                FlashLink(kind: .search, scope: .files, text: "budget", itemKey: ""))
            state.parsedLinks["flash://search?text=saf"] = .success(
                FlashLink(kind: .search, scope: .root, text: "saf", itemKey: ""))
            state.linkItems[Self.lockKey] = .success(Self.lockRow)
            state.itemKeys = [Self.lockKey]
            state.rowActions[Self.lockKey] = [
                RowAction(
                    kind: .activate, pick: .primary, shortcut: Shortcut(.enter),
                    title: "Run Command", footer: "Run Command"),
                RowAction(kind: .copyLink, pick: .primary, shortcut: nil, title: "Copy Link", footer: ""),
            ]
            state.answers = [.success(.system("lock"))]
        }
    }

    @Test func openURLRoutesSearchAndItemLinks() {
        let harness = DelegateHarness(scratch: Scratch("links-route"))
        configureLinks(on: harness.core)
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        let controller = delegate.controller!
        #expect(controller.isShown)
        #expect(controller.session.isLinkBlock)
        #expect(controller.session.selectedRow?.title == "Lock Screen")
        #expect(controller.layout.lines.first == .header("Opened from a link"))

        delegate.application(NSApplication.shared, open: [URL(string: "flash://search?text=budget&scope=files")!])
        #expect(controller.isShown)
        #expect(!controller.session.isLinkBlock)
        #expect(controller.session.scope == .files)
        #expect(controller.session.text == "budget")
        #expect(controller.content.field.stringValue == "budget")
        #expect(controller.session.isUnselected)
    }

    @Test func aLinkBeforeTheCoreIsHeld() {
        let harness = DelegateHarness(scratch: Scratch("links-before-core"))
        configureLinks(on: harness.core)
        let delegate = AppDelegate(services: harness.services)
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        // URL arrives before `start()` creates the core and controller.
        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        #expect(delegate.controller == nil)

        delegate.start()
        let controller = delegate.controller!
        #expect(controller.isShown)
        #expect(controller.session.isLinkBlock)
        #expect(controller.session.selectedRow?.title == "Lock Screen")
    }

    @Test func onlyTheLastURLOpens() {
        let harness = DelegateHarness(scratch: Scratch("links-last-url"))
        configureLinks(on: harness.core)
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(
            NSApplication.shared,
            open: [
                URL(string: "flash://item/commands%3Asystem.lock")!,
                URL(string: "flash://search?text=budget&scope=files")!,
            ])
        let controller = delegate.controller!
        #expect(!controller.session.isLinkBlock)
        #expect(controller.session.scope == .files)
        #expect(controller.session.text == "budget")
        #expect(harness.log.lines.contains { $0.contains("skipped 1") })
    }

    @Test func refusedLinksShowTheStatusLine() {
        let harness = DelegateHarness(scratch: Scratch("links-refused"))
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(
            NSApplication.shared, open: [URL(string: "flash://search?text=secret-link-token&scope=clipboard")!])
        let controller = delegate.controller!
        #expect(controller.isShown)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == "That link could not be opened")
        // Never logs the URL itself.
        #expect(!harness.log.lines.contains { $0.contains("secret-link-token") })
    }

    @Test func typingDropsTheLinkBlock() {
        let harness = DelegateHarness(scratch: Scratch("links-typing-drops"))
        configureLinks(on: harness.core)
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        let controller = delegate.controller!
        #expect(controller.session.isLinkBlock)

        controller.session.textChanged("saf")
        #expect(!controller.session.isLinkBlock)
        #expect(controller.session.scope == .root)
        #expect(controller.session.text == "saf")
    }

    @Test func copyLinkWritesAMarkedPasteboardItem() {
        let harness = DelegateHarness(scratch: Scratch("links-copy-marked"))
        configureLinks(on: harness.core)
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        let controller = delegate.controller!
        controller.performEntry(.copyLink)

        #expect(harness.pasteboard.markedCopies == ["flash://item/commands%3Asystem.lock"])
        #expect(harness.pasteboard.copies.isEmpty)
        #expect(harness.pasteboard.writes.last?.markers == [ClipMarkers.own])
    }

    @Test func aSearchLinkSelectsNoRow() {
        let harness = DelegateHarness(scratch: Scratch("links-search-unselected"))
        configureLinks(on: harness.core)
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://search?text=saf")!])
        let controller = delegate.controller!
        let session = controller.session
        #expect(session.isUnselected)
        #expect(session.selectedRow == nil)

        // Enter before the first block arrives is dropped, never held as pendingEnter.
        session.activate(pick: .primary)
        #expect(!session.hasPendingEnter)

        // Deliver first block: still unselected, and nothing activated.
        let q = session.latestQueryNo
        session.deliver(FakeBlock(queryNo: q, blockNo: 1, rows: [Self.safariRow]))
        #expect(session.isUnselected)
        #expect(session.selectedRow == nil)
        #expect(controller.content.table.selectedRowIndexes.isEmpty)
        #expect(harness.core.state.withLock { $0.activations.isEmpty })

        // Enter, ⌘K, and ⌘1 do nothing while unselected.
        session.activate(pick: .primary)
        controller.openActions()
        controller.openRow(0)
        #expect(!controller.actionsAreOpen)
        #expect(harness.core.state.withLock { $0.activations.isEmpty })

        // A later block of the same query keeps no selection.
        session.deliver(FakeBlock(queryNo: q, blockNo: 2, rows: [Self.safariRow, Self.fileRow]))
        #expect(session.isUnselected)
        #expect(session.selectedRow == nil)

        // First ↓ selects row 0; Enter then runs it.
        #expect(session.moveSelection(by: 1))
        #expect(!session.isUnselected)
        #expect(session.selection == 0)
        #expect(session.selectedRow?.title == "Safari")
        session.activate(pick: .primary)
        #expect(harness.core.state.withLock { $0.activations.count == 1 })

        // A typed key starts a normal search with row 0 selected.
        delegate.application(NSApplication.shared, open: [URL(string: "flash://search?text=saf")!])
        #expect(session.isUnselected)
        session.textChanged("safa")
        #expect(!session.isUnselected)
    }

    @Test func aHomeRefreshKeepsTheLinkBlock() {
        let harness = DelegateHarness(scratch: Scratch("links-home-refresh"))
        configureLinks(on: harness.core)
        harness.core.state.withLock { state in
            state.homeRows = [Self.safariRow]
        }
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        let controller = delegate.controller!
        let linkQueryNo = controller.session.block!.queryNo
        let linkBlockNo = controller.session.block!.blockNo

        // [ui], [home], and stale events between link show and Enter leave the link row intact.
        controller.homeInputsChanged()
        controller.session.refreshHome()
        controller.session.resultsStale(visible: true)
        harness.scheduler.advance(by: .seconds(5))

        #expect(controller.session.isLinkBlock)
        #expect(controller.session.selectedRow?.title == "Lock Screen")
        #expect(controller.session.block?.queryNo == linkQueryNo)
        #expect(controller.session.block?.blockNo == linkBlockNo)

        // Enter runs the linked item through its own block.
        controller.session.activate(pick: .primary)
        let activated = harness.core.state.withLock { $0.activations }
        #expect(activated.count == 1)
        #expect(activated[0].queryNo == linkQueryNo)
        #expect(activated[0].blockNo == linkBlockNo)
    }

    @Test func notFoundOnALinkBlockDoesNotSetPendingEnterOrSearch() {
        let harness = DelegateHarness(scratch: Scratch("links-not-found"))
        configureLinks(on: harness.core)
        harness.core.state.withLock { state in
            state.answers = [.failure(FlashError(kind: .notFound, message: "gone"))]
        }
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        let controller = delegate.controller!
        let searchesBefore = harness.core.state.withLock { $0.searches.count }

        controller.session.activate(pick: .primary)
        #expect(!controller.session.hasPendingEnter)
        #expect(harness.core.state.withLock { $0.searches.count } == searchesBefore)
        #expect(harness.log.lines.contains { $0.contains("a link row is gone") })
    }

    @Test func recallOlderIsNoOpOnALinkBlock() {
        let harness = DelegateHarness(scratch: Scratch("links-no-recall"))
        configureLinks(on: harness.core)
        harness.core.state.withLock { state in
            state.queryHistoryEntries = ["safari", "notes"]
        }
        let delegate = harness.start()
        defer { delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification)) }

        delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        let controller = delegate.controller!
        #expect(controller.session.isLinkBlock)
        #expect(controller.session.recallOlder() == nil)
        #expect(controller.session.isLinkBlock)
        #expect(controller.session.selectedRow?.title == "Lock Screen")
    }
}

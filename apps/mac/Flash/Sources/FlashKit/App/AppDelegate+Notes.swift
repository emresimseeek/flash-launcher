import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Exposes the floating Notes & Tasks window controller stored on `model` without growing `AppDelegate`.
    public var notesWindow: NotesWindowController? {
        get { model.notesWindow }
        set { model.notesWindow = newValue }
    }

    /// Wires the on-demand floating Markdown Notes & Tasks window and executor callback.
    func wireNotes(core: CoreClient, executor: ActionExecutor) {
        let exportHandler: (@MainActor (_ suggestedName: String, _ markdown: String) -> Bool)?
        if paths?.switches.recordsSystemCommands == true {
            exportHandler = { [weak self] _, _ in
                self?.probe.write("notes_export_md 1")
                return true
            }
        } else {
            exportHandler = nil
        }

        let windowCtrl = NotesWindowController(
            core: core,
            activator: services.activator,
            scheduler: services.scheduler,
            probe: probe,
            registry: hostedWindows,
            exportHandler: exportHandler
        )
        windowCtrl.orderFront = services.orderWindow
        notesWindow = windowCtrl

        executor.onOpenFlashNotesWindow = { [weak self] target in
            self?.openFlashNotesWindow(target: target)
        }
    }

    /// Opens or focuses the always-on-top floating Notes & Tasks window.
    public func openFlashNotesWindow(target: String = "") {
        controller?.hide(.action)
        notesWindow?.show(target: target)
    }

    func handleNotesChanged() {
        notesWindow?.handleNotesChanged()
    }

    func handleStoreNotice(_ notice: StoreNoticeEvent) {
        notifier?.notifyNow(
            identifier: "flash.store.\(notice.noticeId)",
            title: notice.title,
            body: notice.body
        )
    }

    func shutdownNotes() {
        notesWindow?.close()
        notesWindow = nil
    }
}

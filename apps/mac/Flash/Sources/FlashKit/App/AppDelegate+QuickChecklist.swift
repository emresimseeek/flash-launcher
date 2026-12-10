import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Floating Always-on-Top Quick Checklist controller stored on `model`.
    public var quickChecklist: QuickChecklistController? {
        get { model.quickChecklist }
        set { model.quickChecklist = newValue }
    }

    /// Wires Floating Quick Checklist HUD into `AppDelegate` with atomic JSON storage and zero idle panels.
    func wireQuickChecklist(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let usesMemoryStore = paths?.switches.usesMemorySettingsStore == true
        let store: any QuickChecklistStore
        if usesMemoryStore || isRecordMode {
            store = InMemoryQuickChecklistStore()
        } else if let dataFolder = paths?.dataFolder {
            store = FileQuickChecklistStore(
                fileURL: dataFolder.appending(path: QuickChecklistMetrics.storeFileName)
            )
        } else {
            store = InMemoryQuickChecklistStore()
        }

        let driver: any QuickChecklistDriver
        if isRecordMode {
            driver = RecordingQuickChecklistDriver()
        } else {
            driver = LiveQuickChecklistDriver()
        }

        let pasteboard = services.pasteboard
        let checklist = QuickChecklistController(
            store: store,
            driver: driver,
            readClipboard: {
                pasteboard.readPlainTextAndTypes()
            },
            copyText: { [weak self] text in
                if isRecordMode {
                    self?.probe.write("quick_checklist_copy chars=\(text.count)")
                } else {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(text, forType: .string)
                }
            },
            log: services.log
        )
        checklist.onStateChange = { [weak self] snapshot in
            self?.model.isQuickChecklistVisible = snapshot.isShown
            self?.model.quickChecklistSummary = self?.quickChecklist?.summaryText ?? QuickChecklistModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                self?.probe.write(
                    "quick_checklist shown=\(shownFlag) total=\(snapshot.totalCount) done=\(snapshot.completedCount)"
                )
            }
        }
        checklist.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        quickChecklist = checklist
        model.isQuickChecklistVisible = checklist.isShown
        model.quickChecklistSummary = checklist.summaryText
    }

    /// Toggles the Floating Quick Checklist HUD visibility.
    public func toggleQuickChecklist() {
        _ = quickChecklist?.toggle()
    }

    /// Exports checklist items as Markdown to the clipboard.
    public func copyQuickChecklistMarkdown() {
        _ = quickChecklist?.copyMarkdown()
    }

    /// Clears all completed items from the checklist.
    public func clearQuickChecklistDone() {
        _ = quickChecklist?.clearCompleted()
    }

    /// Tears down the floating panel and clears references on app shutdown.
    func shutdownQuickChecklist() {
        quickChecklist?.shutdown()
        quickChecklist = nil
        model.isQuickChecklistVisible = false
        model.quickChecklistSummary = QuickChecklistModel().summaryText
    }
}

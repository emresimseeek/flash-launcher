import AppKit
import FlashCore
import Foundation

extension LauncherController {
    /// Returns file paths for the currently selected row when it can be added to the File Shelf
    /// (Finder Selection, Files, File Buffer, Folder Browse, Downloads, Recent/Large Files, Screenshots).
    public var selectedFileShelfPaths: [String] {
        guard let row = session.selectedRow else { return [] }
        if row.kind == ResultRow.fileSelectionKind {
            return (appObjects.keptSelectionPaths?() ?? []).filter { !$0.isEmpty }
        }
        let isFileRow = row.kind == ResultRow.fileKind || row.kind == ResultRow.dirKind
        let isFileScope =
            session.scope == .files
            || session.scope == .fileSelection
            || session.scope == .fileBuffer
            || session.scope == .folderBrowse
            || session.scope == .downloads
            || session.scope == .recentFiles
            || session.scope == .largeFiles
            || session.scope == .screenshots
        guard isFileRow || isFileScope, !row.iconKey.isEmpty, row.iconKey.hasPrefix("/") else {
            return []
        }
        return [row.iconKey]
    }

    /// True when the currently selected row can be added to the floating File Shelf.
    public var canAddSelectedRowToFileShelf: Bool {
        !selectedFileShelfPaths.isEmpty
    }

    /// Appends the Swift-only "Add to File Shelf" action to the ⌘K action list for eligible file rows
    /// whenever a File Shelf handler is wired.
    func appendFileShelfAction(to actions: [RowAction]) -> [RowAction] {
        guard onAddPathsToFileShelf != nil,
            canAddSelectedRowToFileShelf,
            !actions.contains(where: FileShelfAction.isMatch)
        else {
            return actions
        }
        return actions + [FileShelfAction.rowAction]
    }

    /// Intercepts and runs "Add to File Shelf" before core dispatch.
    func runFileShelfActionIfMatched(_ action: RowAction) -> Bool {
        guard FileShelfAction.isMatch(action) else { return false }
        _ = addSelectedRowToFileShelf()
        return true
    }

    /// Handles the `⌥⌘B` shortcut directly when an eligible file or Finder selection row is selected.
    func runFileShelfShortcutIfMatched(_ shortcut: Shortcut) -> Bool {
        guard shortcut == FileShelfAction.shortcut, canAddSelectedRowToFileShelf else {
            return false
        }
        return addSelectedRowToFileShelf()
    }

    /// Adds the currently selected file(s) to the floating File Shelf and hides the launcher.
    @discardableResult
    public func addSelectedRowToFileShelf() -> Bool {
        let paths = selectedFileShelfPaths
        guard !paths.isEmpty else { return false }
        closeActions()
        hide(.action)
        onAddPathsToFileShelf?(paths)
        return true
    }
}

import AppKit
import Foundation

/// Performs summary-row actions (Show Info, Move to Trash, Open in Terminal) over the kept
/// file-selection paths.
@MainActor
public final class SelectionActions {
    private let showInfo: ShowInfoPerformer
    private let recordMode: Bool
    private let recycle: @MainActor ([URL], @escaping @MainActor (Error?) -> Void) -> Void
    private let openInTerminal: @MainActor (String) -> String?
    private let timingLine: (@Sendable (String) -> Void)?

    public init(
        showInfo: ShowInfoPerformer,
        recordMode: Bool,
        recycle: @escaping @MainActor ([URL], @escaping @MainActor (Error?) -> Void) -> Void =
            SelectionActions.defaultRecycle,
        openInTerminal: @escaping @MainActor (String) -> String?,
        timingLine: (@Sendable (String) -> Void)? = nil
    ) {
        self.showInfo = showInfo
        self.recordMode = recordMode
        self.recycle = recycle
        self.openInTerminal = openInTerminal
        self.timingLine = timingLine
    }

    public static func defaultRecycle(_ urls: [URL], done: @escaping @MainActor (Error?) -> Void) {
        NSWorkspace.shared.recycle(urls) { _, error in
            Task { @MainActor in
                done(error)
            }
        }
    }

    /// Opens Finder's Get Info windows for the kept selection paths (capped at `ShowInfoPerformer.summaryItemCap`).
    public func showInfoForSelection(
        paths: [String],
        done: @escaping @MainActor (ShowInfoOutcome) -> Void
    ) {
        showInfo.showInfo(paths: paths, capForSummary: true, done: done)
    }

    /// Moves every kept selection path to the Trash in one call, then calls `done(statusMessage, shouldReRead)`.
    public func moveToTrash(
        paths: [String],
        done: @escaping @MainActor (String?, Bool) -> Void
    ) {
        guard !paths.isEmpty else {
            done(nil, false)
            return
        }
        if recordMode {
            timingLine?("app_object trash items=\(paths.count)")
            done(nil, true)
            return
        }
        let urls = paths.map { URL(fileURLWithPath: $0) }
        recycle(urls) { error in
            if error != nil {
                done("Could not move items to Trash", false)
            } else {
                done(nil, true)
            }
        }
    }

    /// Opens Terminal at the single kept folder path.
    public func openTerminalForSelection(
        paths: [String],
        done: @escaping @MainActor (String?) -> Void
    ) {
        guard let folder = paths.first, paths.count == 1 else {
            done(nil)
            return
        }
        if recordMode {
            timingLine?("app_object terminal items=1")
            done(nil)
            return
        }
        done(openInTerminal(folder))
    }
}

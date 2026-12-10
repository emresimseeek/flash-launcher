import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the File Locksmith HUD controller stored on `model`.
    public var fileLocksmith: FileLocksmithController? {
        get { model.fileLocksmith }
        set { model.fileLocksmith = newValue }
    }

    /// Wires File Locksmith into `AppDelegate` with zero idle panels, timers, or scans.
    func wireFileLocksmith(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any FileLocksmithDriver
        if isRecordMode {
            driver = RecordingFileLocksmithDriver()
        } else {
            driver = LiveFileLocksmithDriver()
        }
        let locksmith = FileLocksmithController(
            driver: driver,
            log: services.log
        )
        locksmith.onStateChange = { [weak self] snapshot, action in
            self?.model.isFileLocksmithVisible = snapshot.isShown
            self?.model.fileLocksmithSummary =
                self?.fileLocksmith?.summaryText ?? FileLocksmithModel().summaryText
            if isRecordMode {
                self?.probe.write(
                    "file_locksmith scanned=\(snapshot.scannedProcessCount) holders=\(snapshot.holders.count) action=\(action)"
                )
            }
        }
        locksmith.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        fileLocksmith = locksmith
        model.isFileLocksmithVisible = locksmith.isShown
        model.fileLocksmithSummary = locksmith.summaryText
    }

    /// Toggles the File Locksmith HUD visibility.
    public func toggleFileLocksmith() {
        _ = fileLocksmith?.toggle()
    }

    /// Opens File Locksmith and inspects the file or folder path currently in the clipboard.
    public func inspectClipboardPathInFileLocksmith() {
        fileLocksmith?.inspectClipboardPath()
    }

    /// Unconditionally tears down the File Locksmith HUD and clears references on shutdown.
    func shutdownFileLocksmith() {
        fileLocksmith?.shutdown()
        fileLocksmith = nil
        model.isFileLocksmithVisible = false
        model.fileLocksmithSummary = FileLocksmithModel().summaryText
    }
}

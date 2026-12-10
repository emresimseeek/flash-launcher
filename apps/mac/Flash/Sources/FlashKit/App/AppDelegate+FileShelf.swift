import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the on-demand floating File Shelf controller stored on `model`.
    public var fileShelf: FileShelfController? {
        get { model.fileShelf }
        set { model.fileShelf = newValue }
    }

    /// Wires the floating drag-and-drop File Shelf into `LauncherController`.
    func wireFileShelf(controller: LauncherController) {
        let shelf = FileShelfController()
        if paths?.switches.recordsSystemCommands == true {
            shelf.presentPanel = { [weak self] _ in
                self?.probe.write("file_shelf shown")
            }
            shelf.hidePanel = { [weak self] _ in
                self?.probe.write("file_shelf hidden")
            }
            shelf.revealHandler = { [weak self] urls in
                self?.probe.write("file_shelf reveal count=\(urls.count)")
            }
        }
        fileShelf = shelf

        controller.onAddPathsToFileShelf = { [weak self] paths in
            self?.fileShelf?.add(paths: paths, openShelf: true)
        }
    }

    /// Closes the floating File Shelf and clears its callbacks on app shutdown.
    func shutdownFileShelf() {
        fileShelf?.shutdown()
        fileShelf = nil
    }
}

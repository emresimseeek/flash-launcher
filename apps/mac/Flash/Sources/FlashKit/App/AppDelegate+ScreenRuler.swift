import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the on-demand Screen Ruler controller stored on `model`.
    public var screenRuler: ScreenRulerController? {
        get { model.screenRuler }
        set { model.screenRuler = newValue }
    }

    /// Wires the transparent Screen Ruler overlay into `LauncherController`.
    func wireScreenRuler(controller: LauncherController) {
        let ruler = ScreenRulerController()
        if paths?.switches.recordsSystemCommands == true {
            ruler.presentPanel = { [weak self] _ in
                self?.probe.write("screen_ruler shown")
            }
            ruler.dismissPanel = { [weak self] _ in
                self?.probe.write("screen_ruler dismissed")
            }
            ruler.copyTextHandler = { [weak self] _ in
                self?.probe.write("screen_ruler copied")
            }
        }
        screenRuler = ruler

        controller.onOpenScreenRuler = { [weak self] in
            self?.openScreenRuler()
        }
    }

    /// Hides the launcher panel and activates the Screen Ruler overlay.
    public func openScreenRuler() {
        controller?.hide(.action)
        screenRuler?.show()
    }

    /// Dismisses the Screen Ruler overlay and clears its callbacks on app shutdown.
    func shutdownScreenRuler() {
        screenRuler?.shutdown()
        screenRuler = nil
    }
}

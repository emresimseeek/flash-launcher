import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Live Screen Annotation & Quick Drawing controller stored on `model`.
    public var screenDraw: ScreenDrawController? {
        get { model.screenDraw }
        set { model.screenDraw = newValue }
    }

    /// Wires Live Screen Annotation into `AppDelegate` with zero windows, timers, or observers while off.
    func wireScreenDraw(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any ScreenDrawDriver
        if isRecordMode {
            driver = RecordingScreenDrawDriver()
        } else {
            driver = MultiScreenDrawDriver()
        }
        let draw = ScreenDrawController(
            driver: driver,
            log: services.log
        )
        draw.onStateChange = { [weak self] snapshot in
            self?.model.isScreenDrawActive = snapshot.isActive
            self?.model.screenDrawSummary = self?.screenDraw?.summaryText ?? "Screen Draw \u{00B7} Off"
            if isRecordMode {
                let activeFlag = snapshot.isActive ? 1 : 0
                self?.probe.write(
                    "screen_draw active=\(activeFlag) tool=\(snapshot.tool.rawValue) strokes=\(snapshot.strokes.count)"
                )
            }
        }
        draw.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        screenDraw = draw
        model.isScreenDrawActive = draw.isActive
        model.screenDrawSummary = draw.summaryText
    }

    /// Toggles the Live Screen Annotation & Quick Drawing overlay on or off.
    public func toggleScreenDraw() {
        _ = screenDraw?.toggle()
    }

    /// Tears down all annotation overlays, observers, and references cleanly on app shutdown.
    func shutdownScreenDraw() {
        screenDraw?.shutdown()
        screenDraw = nil
        model.isScreenDrawActive = false
        model.screenDrawSummary = ScreenDrawModel().summaryText
    }
}

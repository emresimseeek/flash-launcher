import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Presentation Cursor Spotlight controller stored on `model`.
    public var cursorSpotlight: CursorSpotlightController? {
        get { model.cursorSpotlight }
        set { model.cursorSpotlight = newValue }
    }

    /// Wires Presentation Cursor Spotlight into `AppDelegate` with zero timers and zero panels while off.
    func wireCursorSpotlight(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any CursorSpotlightOverlayDriver
        let mouseLocationProvider: (@MainActor () -> NSPoint)?
        if isRecordMode {
            driver = RecordingCursorSpotlightDriver()
            mouseLocationProvider = { .zero }
        } else {
            driver = LiveCursorSpotlightDriver()
            mouseLocationProvider = nil
        }
        let spotlight = CursorSpotlightController(
            driver: driver,
            mouseLocationProvider: mouseLocationProvider,
            log: services.log
        )
        spotlight.onStateChange = { [weak self] snapshot in
            self?.model.isCursorSpotlightEnabled = snapshot.isEnabled
            self?.model.cursorSpotlightSummary = snapshot.summaryText
            if isRecordMode {
                let onFlag = snapshot.isEnabled ? 1 : 0
                let radiusInt = Int(snapshot.radius.rounded())
                self?.probe.write(
                    "cursor_spotlight enabled=\(onFlag) radius=\(radiusInt) style=\(snapshot.style.rawValue)"
                )
            }
        }
        spotlight.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        cursorSpotlight = spotlight
        model.isCursorSpotlightEnabled = spotlight.isEnabled
        model.cursorSpotlightSummary = spotlight.summaryText
    }

    /// Toggles Presentation Cursor Spotlight on or off.
    public func toggleCursorSpotlight() {
        _ = cursorSpotlight?.toggle()
    }

    /// Cycles the Cursor Spotlight visual style (`Champagne -> Amber -> Crimson`).
    public func cycleCursorSpotlightStyle() {
        _ = cursorSpotlight?.cycleStyle()
    }

    /// Applies a specific Cursor Spotlight style and enables the overlay.
    public func setCursorSpotlightStyle(_ style: CursorSpotlightStyle) {
        cursorSpotlight?.setStyle(style)
    }

    /// Increases or decreases the Cursor Spotlight ring radius by `CursorSpotlightMetrics.radiusStep`.
    public func adjustCursorSpotlightRadius(larger: Bool) {
        let delta = larger ? CursorSpotlightMetrics.radiusStep : -CursorSpotlightMetrics.radiusStep
        _ = cursorSpotlight?.adjustRadius(delta: delta)
    }

    /// Immediately stops cursor tracking, closes the overlay panel, and clears references on shutdown.
    func shutdownCursorSpotlight() {
        cursorSpotlight?.shutdown()
        cursorSpotlight = nil
        model.isCursorSpotlightEnabled = false
        model.cursorSpotlightSummary = CursorSpotlightModel().summaryText
    }
}

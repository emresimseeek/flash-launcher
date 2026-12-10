import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Quick Camera Mirror Pre-Meeting HUD controller stored on `model`.
    public var cameraMirror: CameraMirrorController? {
        get { model.cameraMirror }
        set { model.cameraMirror = newValue }
    }

    /// Wires Quick Camera Mirror HUD into `AppDelegate` with zero idle camera sessions or panels.
    func wireCameraMirror(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any CameraMirrorDriver
        if isRecordMode {
            driver = RecordingCameraMirrorDriver()
        } else {
            driver = LiveCameraMirrorDriver()
        }
        let mirror = CameraMirrorController(
            driver: driver,
            log: services.log
        )
        mirror.onStateChange = { [weak self] snapshot in
            self?.model.isCameraMirrorVisible = snapshot.isShown
            self?.model.isCameraMirrorRingLightOn = snapshot.isRingLightOn
            self?.model.cameraMirrorSummary = self?.cameraMirror?.summaryText ?? CameraMirrorModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let mirroredFlag = snapshot.isMirrored ? 1 : 0
                let ringFlag = snapshot.isRingLightOn ? 1 : 0
                self?.probe.write(
                    "camera_mirror shown=\(shownFlag) state=\(snapshot.state.rawValue) mirrored=\(mirroredFlag) shape=\(snapshot.shape.rawValue) ringLight=\(ringFlag)"
                )
            }
        }
        mirror.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        cameraMirror = mirror
        model.isCameraMirrorVisible = mirror.isShown
        model.isCameraMirrorRingLightOn = mirror.model.isRingLightOn
        model.cameraMirrorSummary = mirror.summaryText
    }

    /// Toggles the Quick Camera Mirror Pre-Meeting HUD visibility (and live capture).
    public func toggleCameraMirror() {
        _ = cameraMirror?.toggle()
    }

    /// Toggles the Camera Mirror ring-light rim illumination.
    public func toggleCameraMirrorRingLight() {
        _ = cameraMirror?.toggleRingLight()
    }

    /// Unconditionally stops camera capture, tears down panel, and clears references on shutdown.
    func shutdownCameraMirror() {
        cameraMirror?.shutdown()
        cameraMirror = nil
        model.isCameraMirrorVisible = false
        model.isCameraMirrorRingLightOn = false
        model.cameraMirrorSummary = CameraMirrorModel().summaryText
    }
}

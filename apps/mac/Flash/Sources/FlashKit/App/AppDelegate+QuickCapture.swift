import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Exposes the Quick Capture screenshot & annotation controller stored on `model`.
    public var quickCapture: QuickCaptureController? {
        get { model.quickCapture }
        set { model.quickCapture = newValue }
    }

    /// Wires the QuickCapture screenshot & annotation editor into `AppDelegate` with zero idle windows or timers.
    func wireQuickCapture(controller: LauncherController, paths: DataPaths) {
        let isRecordMode = paths.switches.recordsSystemCommands
        let driver: any QuickCaptureDriver
        if isRecordMode {
            driver = RecordingQuickCaptureDriver()
        } else {
            let access = makeScreenCaptureAccess(paths: paths)
            driver = LiveQuickCaptureDriver(
                screenAccess: access,
                recognizer: services.textRecognizer,
                onPinImage: { [weak self] image in
                    _ = self?.pinOverlay?.pin(image: image)
                }
            )
        }

        let editor = QuickCaptureController(driver: driver, log: services.log)
        editor.hideLauncher = { [weak controller] in
            controller?.hide(.action)
        }
        editor.onMissingScreenRecording = { [weak self] in
            self?.openPermissionSheet(trigger: .screenRecording)
        }
        editor.onStatus = { [weak controller] message in
            guard let controller else { return }
            let isFailure = message.hasPrefix("Couldn't") || message.hasPrefix("No text")
            let isProgress = message.hasSuffix("…")
            let style: PluginToastStyle = isFailure ? .failure : (isProgress ? .animated : .success)
            let icon = isFailure ? "x" : (isProgress ? "sparkles" : "check")
            let toast = PluginToastEvent(
                plugin: "flash.quickcapture",
                id: "quickcapture.hud",
                style: style,
                isHud: true,
                title: message,
                message: "",
                icon: icon
            )
            controller.handlePluginToast(toast)
        }
        quickCapture = editor
        editor.warmUp()
    }

    /// Starts the interactive QuickCapture screenshot & annotation overlay.
    public func startQuickScreenshot() {
        quickCapture?.start(instantCopy: false)
    }

    /// Starts the instant-copy area selection overlay (drag → release copies directly to clipboard).
    public func startQuickCopyArea() {
        quickCapture?.start(instantCopy: true)
    }

    /// Tears down any active QuickCapture overlay and releases memory on app shutdown.
    func shutdownQuickCapture() {
        quickCapture?.shutdown()
        quickCapture = nil
    }
}

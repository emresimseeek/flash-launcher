import CoreGraphics
import Foundation

/// Coordinates `ScreenRecorderModel` and `ScreenRecorderDriver` with strict RAM/frame caps (`300`
/// frames, `<= 960 px`), Screen Recording preflight checks, zero-idle timers/panels, and
/// numeric/enum-only logging (never logs file paths or window titles).
@MainActor
public final class ScreenRecorderController {
    public let model: ScreenRecorderModel
    private let driver: any ScreenRecorderDriver
    private let log: LogSink?
    private var sessionGeneration: UInt64 = 0

    /// Invoked whenever visibility, state, frame count, or saved byte count changes.
    public var onStateChange: (@MainActor (ScreenRecorderSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status message.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var hasActiveTimer: Bool {
        driver.hasActiveTimer
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: ScreenRecorderModel = ScreenRecorderModel(),
        driver: any ScreenRecorderDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onSelectRegion = { [weak self] r in self?.selectRegion(r) }
        driver.onSelectFPS = { [weak self] f in self?.selectFPS(f) }
        driver.onSelectDuration = { [weak self] d in self?.selectDuration(d) }
        driver.onToggleCountdown = { [weak self] in self?.toggleCountdown() }
        driver.onStartOrStop = { [weak self] in self?.toggleRecording() }
        driver.onOpenPermissions = { [weak self] in self?.openScreenRecordingSettings() }
        driver.onRevealSaved = { [weak self] in self?.revealSavedGIF() }
        driver.onCopySavedPath = { [weak self] in self?.copySavedGIFPath() }
        driver.onCountdownTick = { [weak self] in self?.handleCountdownTick() }
        driver.onCaptureTick = { [weak self] in self?.handleCaptureTick() }
        driver.onSystemInterrupt = { [weak self] in self?.handleSystemInterrupt() }
        driver.onClose = { [weak self] in self?.cancelAndHide() }
    }

    /// Toggles the Quick GIF Screen Recorder HUD open or closed.
    @discardableResult
    public func toggleHud() -> Bool {
        if driver.isShown {
            cancelAndHide()
            return false
        }
        show()
        return true
    }

    /// Opens the HUD without starting any timers or capture sessions.
    public func show() {
        model.setShown(true)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Starts recording (or stops/cancels if currently counting down or recording).
    public func toggleRecording() {
        switch model.state {
        case .recording:
            stopAndEncode()
        case .countdown:
            cancelActiveSession(message: "Countdown canceled")
        case .encoding:
            return
        case .idle, .saved, .permissionRequired, .error:
            startRecording()
        }
    }

    /// Checks Screen Recording permission first, then begins 3-2-1 countdown or live capture.
    public func startRecording() {
        guard driver.hasScreenRecordingPermission() else {
            driver.stopTimers()
            model.enterPermissionRequired()
            broadcast(action: "permission_required")
            return
        }
        sessionGeneration &+= 1
        if model.countdownEnabled {
            model.beginCountdown()
            driver.startCountdownTimer()
            broadcast(action: "countdown_start")
        } else {
            beginActiveCapture()
        }
    }

    /// Stops active capture and encodes buffered frames into an animated `GIF89a` file.
    public func stopAndEncode() {
        guard model.state == .recording else { return }
        driver.stopTimers()
        let captured = model.frames
        guard !captured.isEmpty else {
            model.markError("No frames were captured")
            broadcast(action: "empty_capture")
            return
        }
        let gen = sessionGeneration
        let fpsValue = model.fps.rawValue
        model.beginEncoding()
        broadcast(action: "encode_start")

        driver.encodeAndSaveGIF(frames: captured, fps: fpsValue) { [weak self] result in
            guard let self, self.sessionGeneration == gen else { return }
            switch result {
            case .success(let info):
                self.model.markSaved(url: info.url, bytes: info.byteCount)
                self.broadcast(action: "saved")
            case .failure:
                self.model.markError("Could not encode animated GIF")
                self.broadcast(action: "encode_failed")
            }
        }
    }

    /// Cancels any active countdown/recording, releases frame buffers, stops timers, and closes HUD.
    public func cancelAndHide() {
        sessionGeneration &+= 1
        driver.stopTimers()
        driver.hideOverlay()
        if model.state == .countdown || model.state == .recording || model.state == .encoding {
            model.resetToIdle(message: nil)
        }
        model.setShown(false)
        let snap = model.snapshot()
        emit(snap, action: "hide")
    }

    public func selectRegion(_ region: ScreenRecorderRegion) {
        model.selectRegion(region)
        broadcast(action: "region")
    }

    public func selectFPS(_ fps: ScreenRecorderFPS) {
        model.selectFPS(fps)
        broadcast(action: "fps")
    }

    public func selectDuration(_ duration: ScreenRecorderDuration) {
        model.selectDuration(duration)
        broadcast(action: "duration")
    }

    public func toggleCountdown() {
        model.toggleCountdown()
        broadcast(action: "countdown_toggle")
    }

    public func openScreenRecordingSettings() {
        driver.openScreenRecordingSettings()
        emit(model.snapshot(), action: "open_settings")
    }

    public func revealSavedGIF() {
        guard let url = model.savedFileURL else { return }
        driver.revealInFinder(url)
        emit(model.snapshot(), action: "reveal")
    }

    public func copySavedGIFPath() {
        guard let url = model.savedFileURL else { return }
        driver.copyPathToClipboard(url)
        model.setStatus("Copied GIF file path")
        broadcast(action: "copy_path")
    }

    /// Unconditionally stops timers, clears all frame buffers, tears down HUD, and clears callbacks.
    public func shutdown() {
        sessionGeneration &+= 1
        driver.onSelectRegion = nil
        driver.onSelectFPS = nil
        driver.onSelectDuration = nil
        driver.onToggleCountdown = nil
        driver.onStartOrStop = nil
        driver.onOpenPermissions = nil
        driver.onRevealSaved = nil
        driver.onCopySavedPath = nil
        driver.onCountdownTick = nil
        driver.onCaptureTick = nil
        driver.onSystemInterrupt = nil
        driver.onClose = nil
        driver.tearDown()
        model.clearForShutdown()
        onStateChange = nil
        onStatus = nil
    }

    private func beginActiveCapture() {
        model.beginRecording()
        driver.startCaptureTimer(fps: model.fps)
        broadcast(action: "recording_start")
    }

    private func cancelActiveSession(message: String) {
        sessionGeneration &+= 1
        driver.stopTimers()
        model.resetToIdle(message: message)
        broadcast(action: "cancel")
    }

    /// Stops any active recording or countdown immediately on system sleep or screen lock.
    public func handleSystemInterrupt() {
        switch model.state {
        case .recording:
            if model.frames.isEmpty {
                cancelActiveSession(message: "Recording stopped on lock or sleep")
            } else {
                stopAndEncode()
            }
        case .countdown:
            cancelActiveSession(message: "Recording stopped on lock or sleep")
        default:
            driver.stopTimers()
        }
    }

    private func handleCountdownTick() {
        guard model.state == .countdown else {
            driver.stopTimers()
            return
        }
        let finished = model.tickCountdown()
        if finished {
            beginActiveCapture()
        } else {
            broadcast(action: "countdown_tick")
        }
    }

    private func handleCaptureTick() {
        guard model.state == .recording else {
            driver.stopTimers()
            return
        }
        let gen = sessionGeneration
        driver.captureFrame(region: model.region) { [weak self] image in
            guard let self, self.sessionGeneration == gen, self.model.state == .recording else {
                return
            }
            guard let image else { return }
            let hitLimit = self.model.appendCapturedFrame(image)
            if hitLimit {
                self.stopAndEncode()
            } else {
                let snap = self.model.snapshot()
                if self.model.isShown || self.driver.isShown {
                    self.driver.showOrUpdate(snapshot: snap)
                }
                self.onStateChange?(snap, "frame")
            }
        }
    }

    private func broadcast(action: String) {
        let snap = model.snapshot()
        if model.isShown || driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: action)
    }

    private func emit(_ snap: ScreenRecorderSnapshot, action: String) {
        let line =
            "screen_recorder state=\(snap.state.rawValue) frames=\(snap.capturedFrameCount)"
            + " fps=\(snap.fps.rawValue) bytes=\(snap.savedFileBytes) action=\(action)"
        log?.write(.info, line)
        onStateChange?(snap, action)
    }
}

import Foundation

/// Coordinates `CameraMirrorModel` and `CameraMirrorDriver` with strict privacy lifecycle:
/// starts capture ONLY while visible, stops capture immediately on hide/Esc/shutdown, and
/// NEVER logs camera names, serial numbers, or hardware IDs.
@MainActor
public final class CameraMirrorController {
    public let model: CameraMirrorModel
    private let driver: any CameraMirrorDriver
    private let log: LogSink?

    /// Invoked whenever visibility, capture state, shape, size, mirroring, or ring light changes.
    public var onStateChange: (@MainActor (CameraMirrorSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains device names).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isSessionRunning: Bool {
        driver.isSessionRunning
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: CameraMirrorModel = CameraMirrorModel(),
        driver: any CameraMirrorDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onToggleMirror = { [weak self] in _ = self?.toggleMirror() }
        driver.onToggleShape = { [weak self] in _ = self?.toggleShape() }
        driver.onCycleSize = { [weak self] in _ = self?.cycleSize() }
        driver.onToggleRingLight = { [weak self] in _ = self?.toggleRingLight() }
        driver.onOpenCameraSettings = { [weak self] in self?.openCameraSettings() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Quick Camera Mirror HUD visibility (and live capture session).
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Opens the camera mirror HUD and starts local capture only when authorized.
    public func show() {
        let auth = driver.authorizationStatus()
        model.setPermission(auth)
        switch auth {
        case .authorized:
            let started = driver.startSession(mirrored: model.isMirrored)
            model.setState(started)
            let snap = model.snapshot(isShown: true)
            driver.showOrUpdate(snapshot: snap)
            logState(snap)
            onStateChange?(snap)
        case .notDetermined:
            model.setState(.permissionRequired)
            let snap = model.snapshot(isShown: true)
            driver.showOrUpdate(snapshot: snap)
            logState(snap)
            onStateChange?(snap)
            driver.requestAccess { [weak self] granted in
                guard let self, self.driver.isShown else { return }
                self.model.setPermission(granted ? .authorized : .denied)
                if granted {
                    let started = self.driver.startSession(mirrored: self.model.isMirrored)
                    self.model.setState(started)
                } else {
                    self.model.setState(.permissionRequired)
                }
                let updated = self.model.snapshot(isShown: true)
                self.driver.showOrUpdate(snapshot: updated)
                self.logState(updated)
                self.onStateChange?(updated)
            }
        case .denied:
            model.setState(.permissionRequired)
            let snap = model.snapshot(isShown: true)
            driver.showOrUpdate(snapshot: snap)
            logState(snap)
            onStateChange?(snap)
        case .unavailable:
            model.setState(.noCamera)
            let snap = model.snapshot(isShown: true)
            driver.showOrUpdate(snapshot: snap)
            logState(snap)
            onStateChange?(snap)
        }
    }

    /// Immediately stops camera capture (extinguishing the green LED) and destroys the panel.
    public func hide() {
        driver.stopSession()
        driver.hide()
        model.setState(.idle)
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Flips horizontal mirroring on or off.
    @discardableResult
    public func toggleMirror() -> Bool {
        let mirrored = model.toggleMirror()
        driver.updateMirroring(mirrored)
        broadcastIfShown()
        return mirrored
    }

    /// Switches between rounded-rectangle and circular mirror masks.
    @discardableResult
    public func toggleShape() -> CameraMirrorShape {
        let shape = model.toggleShape()
        broadcastIfShown()
        return shape
    }

    /// Cycles Compact (`240x240`), Medium (`320x320`), and Wide (`400x260`) frames.
    @discardableResult
    public func cycleSize() -> CameraMirrorSize {
        let size = model.cycleSize()
        broadcastIfShown()
        return size
    }

    /// Toggles the bright face-illuminating ring-light border (opens HUD if hidden when turning on).
    @discardableResult
    public func toggleRingLight() -> Bool {
        let on = model.toggleRingLight()
        if on, !driver.isShown {
            show()
            return on
        }
        broadcastIfShown()
        return on
    }

    /// Opens macOS System Settings > Privacy & Security > Camera.
    public func openCameraSettings() {
        driver.openCameraPrivacySettings()
    }

    /// Unconditionally stops camera capture, tears down the panel, and clears all callbacks on shutdown.
    public func shutdown() {
        driver.onToggleMirror = nil
        driver.onToggleShape = nil
        driver.onCycleSize = nil
        driver.onToggleRingLight = nil
        driver.onOpenCameraSettings = nil
        driver.onClose = nil
        driver.stopSession()
        driver.tearDown()
        model.setState(.idle)
        onStateChange = nil
        onStatus = nil
    }

    private func broadcastIfShown() {
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
    }

    private func logState(_ snap: CameraMirrorSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        let mirroredFlag = snap.isMirrored ? 1 : 0
        let ringFlag = snap.isRingLightOn ? 1 : 0
        log?.write(
            .info,
            "camera_mirror shown=\(shownFlag) state=\(snap.state.rawValue) mirrored=\(mirroredFlag) shape=\(snap.shape.rawValue) ringLight=\(ringFlag)"
        )
    }
}

import AVFoundation
import AppKit
import Foundation

/// Serial-queue-confined box owning the live `AVCaptureSession` so start/stop never blocks main.
private final class CaptureSessionBox: @unchecked Sendable {
    var session: AVCaptureSession?
}

/// Live driver owning lazy `CameraMirrorOverlayPanel` and strictly on-demand `AVCaptureSession`.
/// Holds `panel == nil`, `session == nil`, zero timers, zero background capture, and zero CPU while hidden.
@MainActor
public final class LiveCameraMirrorDriver: CameraMirrorDriver {
    public private(set) var panel: CameraMirrorOverlayPanel?
    public private(set) var isSessionRunning = false
    private var previewLayer: AVCaptureVideoPreviewLayer?
    private let sessionBox = CaptureSessionBox()
    private let sessionQueue = DispatchQueue(label: "com.flash.camera.mirror.session", qos: .userInitiated)
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemCamera: Bool

    public var onToggleMirror: (@MainActor () -> Void)?
    public var onToggleShape: (@MainActor () -> Void)?
    public var onCycleSize: (@MainActor () -> Void)?
    public var onToggleRingLight: (@MainActor () -> Void)?
    public var onOpenCameraSettings: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemCamera: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemCamera = usesSystemCamera
    }

    public func authorizationStatus() -> CameraMirrorPermission {
        guard usesSystemCamera else { return .unavailable }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: return .authorized
        case .notDetermined: return .notDetermined
        case .denied, .restricted: return .denied
        @unknown default: return .denied
        }
    }

    public func requestAccess(completion: @escaping @MainActor (Bool) -> Void) {
        guard usesSystemCamera else {
            completion(false)
            return
        }
        AVCaptureDevice.requestAccess(for: .video) { granted in
            Task { @MainActor in
                completion(granted)
            }
        }
    }

    public func startSession(mirrored: Bool) -> CameraMirrorState {
        stopSession()
        guard usesSystemCamera else { return .noCamera }
        guard let device = AVCaptureDevice.default(for: .video) else {
            return .noCamera
        }
        guard let input = try? AVCaptureDeviceInput(device: device) else {
            return .error
        }

        let session = AVCaptureSession()
        session.beginConfiguration()
        session.sessionPreset = .medium
        guard session.canAddInput(input) else {
            session.commitConfiguration()
            return .error
        }
        session.addInput(input)
        session.commitConfiguration()

        let layer = AVCaptureVideoPreviewLayer(session: session)
        layer.videoGravity = .resizeAspectFill
        Self.applyMirroring(mirrored, to: layer)
        previewLayer = layer
        panel?.attachPreviewLayer(layer)
        isSessionRunning = true

        let box = sessionBox
        nonisolated(unsafe) let sessionRef = session
        sessionQueue.async {
            box.session = sessionRef
            sessionRef.startRunning()
        }
        return .running
    }

    public func updateMirroring(_ mirrored: Bool) {
        guard let previewLayer else { return }
        Self.applyMirroring(mirrored, to: previewLayer)
    }

    public func stopSession() {
        isSessionRunning = false
        panel?.detachPreviewLayer()
        previewLayer?.session = nil
        previewLayer = nil

        let box = sessionBox
        sessionQueue.async {
            guard let active = box.session else { return }
            if active.isRunning {
                active.stopRunning()
            }
            active.beginConfiguration()
            for input in active.inputs {
                active.removeInput(input)
            }
            for output in active.outputs {
                active.removeOutput(output)
            }
            active.commitConfiguration()
            box.session = nil
        }
    }

    public func showOrUpdate(snapshot: CameraMirrorSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        let targetPanel = ensurePanel()
        if let previewLayer {
            targetPanel.attachPreviewLayer(previewLayer)
            Self.applyMirroring(snapshot.isMirrored, to: previewLayer)
        }
        targetPanel.showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        stopSession()
        panel?.tearDown()
        panel = nil
    }

    public func openCameraPrivacySettings() {
        guard usesSystemCamera else { return }
        NSWorkspace.shared.open(CameraMirrorMetrics.cameraPrivacySettingsURL)
    }

    public func tearDown() {
        hide()
    }

    private func ensurePanel() -> CameraMirrorOverlayPanel {
        if let panel {
            return panel
        }
        let created = CameraMirrorOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onToggleMirror = { [weak self] in self?.onToggleMirror?() }
        created.onToggleShape = { [weak self] in self?.onToggleShape?() }
        created.onCycleSize = { [weak self] in self?.onCycleSize?() }
        created.onToggleRingLight = { [weak self] in self?.onToggleRingLight?() }
        created.onOpenCameraSettings = { [weak self] in self?.onOpenCameraSettings?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    private static func applyMirroring(_ mirrored: Bool, to layer: AVCaptureVideoPreviewLayer) {
        guard let connection = layer.connection, connection.isVideoMirroringSupported else { return }
        connection.automaticallyAdjustsVideoMirroring = false
        connection.isVideoMirrored = mirrored
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
/// Never accesses real camera hardware or prompts TCC.
@MainActor
public final class RecordingCameraMirrorDriver: CameraMirrorDriver {
    public private(set) var isShown = false
    public private(set) var isSessionRunning = false
    public private(set) var startSessionCount = 0
    public private(set) var stopSessionCount = 0
    public private(set) var updateCount = 0
    public private(set) var openSettingsCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastMirrored: Bool?
    public private(set) var lastSnapshot: CameraMirrorSnapshot?

    public var seededPermission: CameraMirrorPermission = .authorized
    public var grantOnRequest = true
    public var seededStartState: CameraMirrorState = .running

    public var onToggleMirror: (@MainActor () -> Void)?
    public var onToggleShape: (@MainActor () -> Void)?
    public var onCycleSize: (@MainActor () -> Void)?
    public var onToggleRingLight: (@MainActor () -> Void)?
    public var onOpenCameraSettings: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func authorizationStatus() -> CameraMirrorPermission {
        seededPermission
    }

    public func requestAccess(completion: @escaping @MainActor (Bool) -> Void) {
        seededPermission = grantOnRequest ? .authorized : .denied
        completion(grantOnRequest)
    }

    public func startSession(mirrored: Bool) -> CameraMirrorState {
        startSessionCount += 1
        lastMirrored = mirrored
        isSessionRunning = (seededStartState == .running)
        return seededStartState
    }

    public func updateMirroring(_ mirrored: Bool) {
        lastMirrored = mirrored
    }

    public func stopSession() {
        stopSessionCount += 1
        isSessionRunning = false
    }

    public func showOrUpdate(snapshot: CameraMirrorSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
    }

    public func hide() {
        stopSession()
        isShown = false
    }

    public func openCameraPrivacySettings() {
        openSettingsCount += 1
    }

    public func tearDown() {
        stopSession()
        isShown = false
        tearDownCount += 1
    }
}

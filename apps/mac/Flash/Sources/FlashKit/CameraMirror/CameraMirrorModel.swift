import CoreGraphics
import Foundation

/// Mask geometry for the floating pre-meeting camera mirror HUD.
public enum CameraMirrorShape: String, Equatable, Sendable, CaseIterable {
    case roundedRect = "rounded_rect"
    case circle

    public var title: String {
        switch self {
        case .roundedRect: "Rounded"
        case .circle: "Circle"
        }
    }
}

/// Three quick frame sizes (`240x240`, `320x320`, `400x260`).
public enum CameraMirrorSize: String, Equatable, Sendable, CaseIterable {
    case compact
    case medium
    case wide

    public var title: String {
        switch self {
        case .compact: "Compact"
        case .medium: "Medium"
        case .wide: "Wide"
        }
    }

    public var frameSize: CGSize {
        switch self {
        case .compact:
            CGSize(width: CameraMirrorMetrics.compactSide, height: CameraMirrorMetrics.compactSide)
        case .medium:
            CGSize(width: CameraMirrorMetrics.mediumSide, height: CameraMirrorMetrics.mediumSide)
        case .wide:
            CGSize(width: CameraMirrorMetrics.wideWidth, height: CameraMirrorMetrics.wideHeight)
        }
    }
}

/// Video capture permission state mapped from `AVCaptureDevice.authorizationStatus(for: .video)`.
public enum CameraMirrorPermission: String, Equatable, Sendable {
    case authorized
    case notDetermined = "not_determined"
    case denied
    case unavailable
}

/// Live preview lifecycle state of the pre-meeting camera mirror.
public enum CameraMirrorState: String, Equatable, Sendable {
    case idle
    case running
    case permissionRequired = "permission_required"
    case noCamera = "no_camera"
    case error
}

/// Immutable snapshot rendered by `CameraMirrorOverlayPanel` and synced to `AppModel`.
/// Never carries camera names, serial numbers, or hardware IDs.
public struct CameraMirrorSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let state: CameraMirrorState
    public let permission: CameraMirrorPermission
    public let isMirrored: Bool
    public let shape: CameraMirrorShape
    public let size: CameraMirrorSize
    public let isRingLightOn: Bool
    public let statusTitle: String
    public let statusSubtitle: String
    public let showsSettingsButton: Bool

    public init(
        isShown: Bool,
        state: CameraMirrorState,
        permission: CameraMirrorPermission,
        isMirrored: Bool,
        shape: CameraMirrorShape,
        size: CameraMirrorSize,
        isRingLightOn: Bool,
        statusTitle: String,
        statusSubtitle: String,
        showsSettingsButton: Bool
    ) {
        self.isShown = isShown
        self.state = state
        self.permission = permission
        self.isMirrored = isMirrored
        self.shape = shape
        self.size = size
        self.isRingLightOn = isRingLightOn
        self.statusTitle = statusTitle
        self.statusSubtitle = statusSubtitle
        self.showsSettingsButton = showsSettingsButton
    }
}

/// Platform driver seam for the floating camera preview panel and strictly on-demand `AVCaptureSession`.
@MainActor
public protocol CameraMirrorDriver: AnyObject {
    var isShown: Bool { get }
    var isSessionRunning: Bool { get }
    var onToggleMirror: (@MainActor () -> Void)? { get set }
    var onToggleShape: (@MainActor () -> Void)? { get set }
    var onCycleSize: (@MainActor () -> Void)? { get set }
    var onToggleRingLight: (@MainActor () -> Void)? { get set }
    var onOpenCameraSettings: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func authorizationStatus() -> CameraMirrorPermission
    func requestAccess(completion: @escaping @MainActor (Bool) -> Void)
    func startSession(mirrored: Bool) -> CameraMirrorState
    func updateMirroring(_ mirrored: Bool)
    func stopSession()
    func showOrUpdate(snapshot: CameraMirrorSnapshot)
    func hide()
    func openCameraPrivacySettings()
    func tearDown()
}

/// Pure Swift state machine for Quick Camera Mirror shape, size, mirroring, ring light, and permissions.
@MainActor
public final class CameraMirrorModel {
    public private(set) var isMirrored = true
    public private(set) var shape: CameraMirrorShape = .roundedRect
    public private(set) var size: CameraMirrorSize = .medium
    public private(set) var isRingLightOn = false
    public private(set) var permission: CameraMirrorPermission = .notDetermined
    public private(set) var state: CameraMirrorState = .idle

    public init() {}

    /// Concise privacy-safe summary for the menu bar (never includes camera device names).
    public var summaryText: String {
        switch state {
        case .running:
            return isRingLightOn ? "Camera Mirror \u{00B7} Ring Light" : "Camera Mirror \u{00B7} Live"
        case .permissionRequired:
            return "Camera Mirror \u{00B7} Needs Access"
        case .noCamera:
            return "Camera Mirror \u{00B7} No Camera"
        case .error:
            return "Camera Mirror \u{00B7} Error"
        case .idle:
            return "Camera Mirror"
        }
    }

    /// Returns the active frame dimensions (forcing square dimensions when `.circle` mask is active).
    public nonisolated static func resolvedFrameSize(size: CameraMirrorSize, shape: CameraMirrorShape) -> CGSize {
        let base = size.frameSize
        if shape == .circle {
            let side = min(base.width, base.height)
            return CGSize(width: side, height: side)
        }
        return base
    }

    /// Computes corner radius for the active shape (`side / 2` for `.circle`, `18pt` for `.roundedRect`).
    public nonisolated static func cornerRadius(for frameSize: CGSize, shape: CameraMirrorShape) -> CGFloat {
        switch shape {
        case .roundedRect:
            return CameraMirrorMetrics.roundedRectCornerRadius
        case .circle:
            return min(frameSize.width, frameSize.height) / CameraMirrorMetrics.halfDivisor
        }
    }

    /// Computes a top-center docked AppKit frame below the webcam inside `visibleFrame`.
    public static func topCenterFrame(
        in visibleFrame: NSRect,
        size: CameraMirrorSize,
        shape: CameraMirrorShape
    ) -> NSRect {
        let dim = resolvedFrameSize(size: size, shape: shape)
        let x = (visibleFrame.minX + ((visibleFrame.width - dim.width) / CameraMirrorMetrics.halfDivisor)).rounded()
        let y = (visibleFrame.maxY - dim.height - CameraMirrorMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: dim.width, height: dim.height)
    }

    @discardableResult
    public func toggleMirror() -> Bool {
        isMirrored.toggle()
        return isMirrored
    }

    @discardableResult
    public func toggleShape() -> CameraMirrorShape {
        shape = (shape == .roundedRect) ? .circle : .roundedRect
        return shape
    }

    @discardableResult
    public func cycleSize() -> CameraMirrorSize {
        let all = CameraMirrorSize.allCases
        let nextIndex = ((all.firstIndex(of: size) ?? 0) + 1) % all.count
        size = all[nextIndex]
        return size
    }

    @discardableResult
    public func toggleRingLight() -> Bool {
        isRingLightOn.toggle()
        return isRingLightOn
    }

    public func setPermission(_ newPermission: CameraMirrorPermission) {
        permission = newPermission
    }

    public func setState(_ newState: CameraMirrorState) {
        state = newState
    }

    /// Builds an immutable `CameraMirrorSnapshot` for the floating HUD and `AppModel`.
    public func snapshot(isShown: Bool) -> CameraMirrorSnapshot {
        let title: String
        let subtitle: String
        let showSettings: Bool
        switch state {
        case .running, .idle:
            title = ""
            subtitle = ""
            showSettings = false
        case .permissionRequired:
            title = "Camera Access Needed"
            subtitle = "Allow Flash in Privacy & Security > Camera to preview locally."
            showSettings = true
        case .noCamera:
            title = "No Camera Found"
            subtitle = "Connect a camera or check Continuity Camera."
            showSettings = false
        case .error:
            title = "Camera Unavailable"
            subtitle = "Another app or macOS could not open the camera."
            showSettings = false
        }
        return CameraMirrorSnapshot(
            isShown: isShown,
            state: state,
            permission: permission,
            isMirrored: isMirrored,
            shape: shape,
            size: size,
            isRingLightOn: isRingLightOn,
            statusTitle: title,
            statusSubtitle: subtitle,
            showsSettingsButton: showSettings
        )
    }
}

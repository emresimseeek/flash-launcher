import CoreGraphics
import Foundation

/// Capture region presets matching Windows Pack-36 #03 parity.
public enum ScreenRecorderRegion: String, CaseIterable, Equatable, Sendable {
    case primaryScreen
    case activeWindow
    case center960x540
    case center640x480
    case mouseDisplay

    public var title: String {
        switch self {
        case .primaryScreen:
            return "Primary Screen"
        case .activeWindow:
            return "Active Window"
        case .center960x540:
            return "Center 960x540"
        case .center640x480:
            return "Center 640x480"
        case .mouseDisplay:
            return "Mouse Display"
        }
    }
}

/// Frame-rate presets (`5` / `10` / `15` fps).
public enum ScreenRecorderFPS: Int, CaseIterable, Equatable, Sendable {
    case fps5 = 5
    case fps10 = 10
    case fps15 = 15

    public var title: String {
        "\(rawValue) fps"
    }

    public var frameInterval: TimeInterval {
        ScreenRecorderMetrics.oneSecondInterval / TimeInterval(rawValue)
    }
}

/// Maximum recording duration presets (`15s` / `30s` / `60s`), bounded by `maxFrames = 300`.
public enum ScreenRecorderDuration: Int, CaseIterable, Equatable, Sendable {
    case sec15 = 15
    case sec30 = 30
    case sec60 = 60

    public var title: String {
        "\(rawValue)s"
    }
}

/// Lifecycle state of the Quick Animated GIF Screen Recorder.
public enum ScreenRecorderState: String, Equatable, Sendable {
    case idle
    case countdown
    case recording
    case encoding
    case saved
    case permissionRequired
    case error

    public var badgeTitle: String {
        switch self {
        case .idle:
            return "Ready"
        case .countdown:
            return "Countdown"
        case .recording:
            return "Recording"
        case .encoding:
            return "Encoding"
        case .saved:
            return "Saved"
        case .permissionRequired:
            return "Permission"
        case .error:
            return "Error"
        }
    }
}

/// Renderable snapshot handed from `ScreenRecorderController` to the HUD overlay panel.
/// Privacy rule: never exposes file paths or window titles in `summaryText` or `statusMessage`.
public struct ScreenRecorderSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let state: ScreenRecorderState
    public let region: ScreenRecorderRegion
    public let fps: ScreenRecorderFPS
    public let maxDuration: ScreenRecorderDuration
    public let countdownEnabled: Bool
    public let countdownRemaining: Int
    public let capturedFrameCount: Int
    public let effectiveMaxFrames: Int
    public let elapsedSeconds: Int
    public let savedFileBytes: Int
    public let hasSavedOutput: Bool
    public let statusMessage: String?
    public let summaryText: String

    public var formattedElapsed: String {
        let mins = elapsedSeconds / ScreenRecorderMetrics.secondsPerMinute
        let secs = elapsedSeconds % ScreenRecorderMetrics.secondsPerMinute
        return String(format: "%02d:%02d", mins, secs)
    }

    public init(
        isShown: Bool,
        state: ScreenRecorderState,
        region: ScreenRecorderRegion,
        fps: ScreenRecorderFPS,
        maxDuration: ScreenRecorderDuration,
        countdownEnabled: Bool,
        countdownRemaining: Int,
        capturedFrameCount: Int,
        effectiveMaxFrames: Int,
        elapsedSeconds: Int,
        savedFileBytes: Int,
        hasSavedOutput: Bool,
        statusMessage: String?,
        summaryText: String
    ) {
        self.isShown = isShown
        self.state = state
        self.region = region
        self.fps = fps
        self.maxDuration = maxDuration
        self.countdownEnabled = countdownEnabled
        self.countdownRemaining = countdownRemaining
        self.capturedFrameCount = capturedFrameCount
        self.effectiveMaxFrames = effectiveMaxFrames
        self.elapsedSeconds = elapsedSeconds
        self.savedFileBytes = savedFileBytes
        self.hasSavedOutput = hasSavedOutput
        self.statusMessage = statusMessage
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for the Quick Animated GIF Screen Recorder.
/// Enforces strict RAM caps (`maxFrames <= 300`, `maxWidth <= 960 px`) and clean state transitions.
@MainActor
public final class ScreenRecorderModel {
    public private(set) var isShown: Bool = false
    public private(set) var state: ScreenRecorderState = .idle
    public private(set) var region: ScreenRecorderRegion = .primaryScreen
    public private(set) var fps: ScreenRecorderFPS = .fps10
    public private(set) var maxDuration: ScreenRecorderDuration = .sec15
    public private(set) var countdownEnabled: Bool = true
    public private(set) var countdownRemaining: Int = 0
    public private(set) var frames: [CGImage] = []
    public private(set) var savedFileURL: URL?
    public private(set) var savedFileBytes: Int = 0
    public private(set) var statusMessage: String?

    public init() {}

    /// Effective frame ceiling bounded by both `maxDuration * fps` and hard RAM limit (`300`).
    public var effectiveMaxFrames: Int {
        min(maxDuration.rawValue * fps.rawValue, ScreenRecorderMetrics.maxFrames)
    }

    /// Elapsed recording seconds derived deterministically from captured frames and FPS.
    public var elapsedSeconds: Int {
        guard fps.rawValue > 0 else { return 0 }
        return frames.count / fps.rawValue
    }

    /// Privacy-safe menu summary (never contains file paths or window titles).
    public var summaryText: String {
        switch state {
        case .countdown:
            return "Recorder \u{00B7} \(countdownRemaining)s"
        case .recording:
            let mins = elapsedSeconds / ScreenRecorderMetrics.secondsPerMinute
            let secs = elapsedSeconds % ScreenRecorderMetrics.secondsPerMinute
            return String(format: "REC %02d:%02d", mins, secs)
        case .encoding:
            return "Recorder \u{00B7} Encoding"
        case .saved:
            return "Recorder \u{00B7} Saved"
        case .permissionRequired:
            return "Recorder \u{00B7} Permission"
        case .idle, .error:
            return "GIF Recorder"
        }
    }

    /// Computes the CoreGraphics display-space capture rectangle for `region`.
    public nonisolated static func captureRect(
        for region: ScreenRecorderRegion,
        primaryBounds: CGRect,
        mouseDisplayBounds: CGRect,
        activeWindowBounds: CGRect? = nil
    ) -> CGRect {
        switch region {
        case .primaryScreen:
            return primaryBounds
        case .activeWindow:
            if let activeWindowBounds, activeWindowBounds.width > 0, activeWindowBounds.height > 0 {
                return activeWindowBounds
            }
            return mouseDisplayBounds
        case .mouseDisplay:
            return mouseDisplayBounds
        case .center960x540:
            return centeredSubrect(
                width: ScreenRecorderMetrics.centerWideWidth,
                height: ScreenRecorderMetrics.centerWideHeight,
                inside: primaryBounds
            )
        case .center640x480:
            return centeredSubrect(
                width: ScreenRecorderMetrics.centerCompactWidth,
                height: ScreenRecorderMetrics.centerCompactHeight,
                inside: primaryBounds
            )
        }
    }

    public func setShown(_ shown: Bool) {
        isShown = shown
    }

    public func setStatus(_ message: String?) {
        statusMessage = message
    }

    public func selectRegion(_ region: ScreenRecorderRegion) {
        guard state != .recording, state != .countdown, state != .encoding else { return }
        self.region = region
        statusMessage = "Region set to \(region.title)"
    }

    public func selectFPS(_ fps: ScreenRecorderFPS) {
        guard state != .recording, state != .countdown, state != .encoding else { return }
        self.fps = fps
        statusMessage = "Frame rate set to \(fps.title)"
    }

    public func selectDuration(_ duration: ScreenRecorderDuration) {
        guard state != .recording, state != .countdown, state != .encoding else { return }
        self.maxDuration = duration
        statusMessage = "Max duration set to \(duration.title)"
    }

    public func toggleCountdown() {
        guard state != .recording, state != .countdown, state != .encoding else { return }
        countdownEnabled.toggle()
        statusMessage = countdownEnabled ? "3s countdown enabled" : "Countdown disabled"
    }

    public func enterPermissionRequired() {
        frames.removeAll()
        countdownRemaining = 0
        state = .permissionRequired
        statusMessage = "Screen Recording access is needed in System Settings"
    }

    public func beginCountdown() {
        frames.removeAll()
        savedFileURL = nil
        savedFileBytes = 0
        countdownRemaining = ScreenRecorderMetrics.countdownSeconds
        state = .countdown
        statusMessage = "Starting in \(countdownRemaining)..."
    }

    /// Advances countdown by 1 second; returns `true` when countdown completes and recording should begin.
    @discardableResult
    public func tickCountdown() -> Bool {
        guard state == .countdown else { return false }
        countdownRemaining -= 1
        if countdownRemaining <= 0 {
            countdownRemaining = 0
            return true
        }
        statusMessage = "Starting in \(countdownRemaining)..."
        return false
    }

    public func beginRecording() {
        frames.removeAll()
        frames.reserveCapacity(effectiveMaxFrames)
        savedFileURL = nil
        savedFileBytes = 0
        countdownRemaining = 0
        state = .recording
        statusMessage = "Recording \(region.title) at \(fps.title)..."
    }

    /// Appends one captured frame downscaled to `<= 960 px` in both dimensions so RAM stays bounded;
    /// returns `true` when the hard frame/duration limit has been reached.
    @discardableResult
    public func appendCapturedFrame(_ image: CGImage) -> Bool {
        guard state == .recording else { return false }
        if frames.count < effectiveMaxFrames {
            let scaled = AnimatedGifEncoder.downscaleIfNeeded(image)
            frames.append(scaled)
        }
        return frames.count >= effectiveMaxFrames
    }

    public func beginEncoding() {
        state = .encoding
        statusMessage = "Encoding \(frames.count) frames to GIF..."
    }

    public func markSaved(url: URL, bytes: Int) {
        frames.removeAll()
        savedFileURL = url
        savedFileBytes = max(0, bytes)
        state = .saved
        statusMessage = "Saved animated GIF (\(bytes) bytes)"
    }

    public func markError(_ message: String) {
        frames.removeAll()
        countdownRemaining = 0
        state = .error
        statusMessage = message
    }

    public func resetToIdle(message: String? = nil) {
        frames.removeAll()
        countdownRemaining = 0
        state = .idle
        statusMessage = message
    }

    public func clearForShutdown() {
        isShown = false
        frames.removeAll()
        savedFileURL = nil
        savedFileBytes = 0
        countdownRemaining = 0
        state = .idle
        statusMessage = nil
    }

    public func snapshot() -> ScreenRecorderSnapshot {
        ScreenRecorderSnapshot(
            isShown: isShown,
            state: state,
            region: region,
            fps: fps,
            maxDuration: maxDuration,
            countdownEnabled: countdownEnabled,
            countdownRemaining: countdownRemaining,
            capturedFrameCount: frames.count,
            effectiveMaxFrames: effectiveMaxFrames,
            elapsedSeconds: elapsedSeconds,
            savedFileBytes: savedFileBytes,
            hasSavedOutput: savedFileURL != nil,
            statusMessage: statusMessage,
            summaryText: summaryText
        )
    }

    private nonisolated static func centeredSubrect(
        width: CGFloat,
        height: CGFloat,
        inside bounds: CGRect
    ) -> CGRect {
        let clampedW = min(width, bounds.width)
        let clampedH = min(height, bounds.height)
        let x = bounds.minX + ((bounds.width - clampedW) / ScreenRecorderMetrics.halfDivisor).rounded()
        let y = bounds.minY + ((bounds.height - clampedH) / ScreenRecorderMetrics.halfDivisor).rounded()
        return CGRect(x: x, y: y, width: clampedW, height: clampedH)
    }
}

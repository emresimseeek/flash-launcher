import AppKit
import CoreGraphics
import Foundation
import ScreenCaptureKit

/// Result metadata returned after native `ImageIO` animated GIF encoding finishes.
public struct ScreenRecorderSaveInfo: Equatable, Sendable {
    public let url: URL
    public let byteCount: Int
    public let frameCount: Int

    public init(url: URL, byteCount: Int, frameCount: Int) {
        self.url = url
        self.byteCount = byteCount
        self.frameCount = frameCount
    }
}

/// Failure modes for GIF encoding and export.
public enum ScreenRecorderSaveError: Error, Equatable, Sendable {
    case emptyFrames
    case encodeFailed
    case writeFailed
}

/// Platform boundary for Screen Recording preflight, region frame capture, active-only timers,
/// native `ImageIO` GIF encoding/export, and the Space Black Matte HUD panel.
@MainActor
public protocol ScreenRecorderDriver: AnyObject {
    var isShown: Bool { get }
    var hasActiveTimer: Bool { get }
    var onSelectRegion: (@MainActor (ScreenRecorderRegion) -> Void)? { get set }
    var onSelectFPS: (@MainActor (ScreenRecorderFPS) -> Void)? { get set }
    var onSelectDuration: (@MainActor (ScreenRecorderDuration) -> Void)? { get set }
    var onToggleCountdown: (@MainActor () -> Void)? { get set }
    var onStartOrStop: (@MainActor () -> Void)? { get set }
    var onOpenPermissions: (@MainActor () -> Void)? { get set }
    var onRevealSaved: (@MainActor () -> Void)? { get set }
    var onCopySavedPath: (@MainActor () -> Void)? { get set }
    var onCountdownTick: (@MainActor () -> Void)? { get set }
    var onCaptureTick: (@MainActor () -> Void)? { get set }
    var onSystemInterrupt: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func hasScreenRecordingPermission() -> Bool
    func openScreenRecordingSettings()
    func captureFrame(region: ScreenRecorderRegion, completion: @escaping @MainActor (CGImage?) -> Void)
    func startCountdownTimer()
    func startCaptureTimer(fps: ScreenRecorderFPS)
    func stopTimers()
    func encodeAndSaveGIF(
        frames: [CGImage],
        fps: Int,
        completion: @escaping @MainActor (Result<ScreenRecorderSaveInfo, ScreenRecorderSaveError>) -> Void
    )
    func revealInFinder(_ url: URL)
    func copyPathToClipboard(_ url: URL)
    func showOrUpdate(snapshot: ScreenRecorderSnapshot)
    func hideOverlay()
    func tearDown()
}

/// Live macOS driver using `CGPreflightScreenCaptureAccess`, `ScreenCaptureKit`
/// (`SCScreenshotManager.captureImage(in:)`), and pure `ImageIO` `AnimatedGifEncoder`.
/// Holds zero timers, zero capture sessions, and zero panels while idle or hidden.
@MainActor
public final class LiveScreenRecorderDriver: ScreenRecorderDriver {
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let outputDirectoryProvider: () -> URL
    private let ordersOnScreen: Bool
    private let usesSystemCapture: Bool
    private let encodeQueue = DispatchQueue(label: "com.flash.screen-recorder.encode", qos: .userInitiated)
    private var overlay: ScreenRecorderOverlayPanel?
    private var countdownTimer: Timer?
    private var captureTimer: Timer?
    private var workspaceObservers: [any NSObjectProtocol] = []
    private var screenLockObserver: (any NSObjectProtocol)?
    private var isCaptureInFlight = false
    private var virtualTimerActive = false

    /// Exposes the HUD panel for zero-resource lifecycle checks (`nil` while hidden).
    public var hudPanel: ScreenRecorderOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var hasActiveTimer: Bool {
        if usesSystemCapture {
            return countdownTimer != nil || captureTimer != nil
        }
        return virtualTimerActive
    }

    public var onSelectRegion: (@MainActor (ScreenRecorderRegion) -> Void)?
    public var onSelectFPS: (@MainActor (ScreenRecorderFPS) -> Void)?
    public var onSelectDuration: (@MainActor (ScreenRecorderDuration) -> Void)?
    public var onToggleCountdown: (@MainActor () -> Void)?
    public var onStartOrStop: (@MainActor () -> Void)?
    public var onOpenPermissions: (@MainActor () -> Void)?
    public var onRevealSaved: (@MainActor () -> Void)?
    public var onCopySavedPath: (@MainActor () -> Void)?
    public var onCountdownTick: (@MainActor () -> Void)?
    public var onCaptureTick: (@MainActor () -> Void)?
    public var onSystemInterrupt: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        outputDirectoryProvider: (() -> URL)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemCapture: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.outputDirectoryProvider = outputDirectoryProvider ?? Self.defaultOutputDirectory
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemCapture = usesSystemCapture
    }

    public func hasScreenRecordingPermission() -> Bool {
        guard usesSystemCapture else { return true }
        return CGPreflightScreenCaptureAccess()
    }

    public func openScreenRecordingSettings() {
        guard usesSystemCapture else { return }
        _ = NSWorkspace.shared.open(ScreenRecorderMetrics.screenRecordingSettingsURL)
    }

    public func captureFrame(region: ScreenRecorderRegion, completion: @escaping @MainActor (CGImage?) -> Void) {
        guard usesSystemCapture, !isCaptureInFlight else {
            completion(nil)
            return
        }
        let fallbackRect = Self.resolveCaptureRect(for: region)
        guard fallbackRect.width > 0, fallbackRect.height > 0 else {
            completion(nil)
            return
        }
        let selfPID = ProcessInfo.processInfo.processIdentifier
        let frontmostPID = NSWorkspace.shared.frontmostApplication?.processIdentifier
        isCaptureInFlight = true
        Task { @MainActor [weak self] in
            let image = await Self.captureWithScreenCaptureKit(
                region: region,
                fallbackRect: fallbackRect,
                selfPID: selfPID,
                frontmostPID: frontmostPID
            )
            self?.isCaptureInFlight = false
            completion(image)
        }
    }

    public func startCountdownTimer() {
        stopTimers()
        guard usesSystemCapture else {
            virtualTimerActive = true
            return
        }
        installInterruptObservers()
        countdownTimer = Timer.scheduledTimer(
            withTimeInterval: ScreenRecorderMetrics.oneSecondInterval,
            repeats: true
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.onCountdownTick?()
            }
        }
    }

    public func startCaptureTimer(fps: ScreenRecorderFPS) {
        stopTimers()
        guard usesSystemCapture else {
            virtualTimerActive = true
            return
        }
        installInterruptObservers()
        captureTimer = Timer.scheduledTimer(
            withTimeInterval: fps.frameInterval,
            repeats: true
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.onCaptureTick?()
            }
        }
    }

    public func stopTimers() {
        virtualTimerActive = false
        countdownTimer?.invalidate()
        countdownTimer = nil
        captureTimer?.invalidate()
        captureTimer = nil
        removeInterruptObservers()
        isCaptureInFlight = false
    }

    public func encodeAndSaveGIF(
        frames: [CGImage],
        fps: Int,
        completion: @escaping @MainActor (Result<ScreenRecorderSaveInfo, ScreenRecorderSaveError>) -> Void
    ) {
        guard !frames.isEmpty else {
            completion(.failure(.emptyFrames))
            return
        }
        let outputDir = outputDirectoryProvider()
        let capturedFrames = frames
        encodeQueue.async {
            guard let gifData = AnimatedGifEncoder.encode(frames: capturedFrames, fps: fps) else {
                Task { @MainActor in completion(.failure(.encodeFailed)) }
                return
            }
            let url = AnimatedGifEncoder.uniqueExportURL(in: outputDir)
            guard AnimatedGifEncoder.writeGIF(gifData, to: url) else {
                Task { @MainActor in completion(.failure(.writeFailed)) }
                return
            }
            let info = ScreenRecorderSaveInfo(
                url: url,
                byteCount: gifData.count,
                frameCount: min(capturedFrames.count, ScreenRecorderMetrics.maxFrames)
            )
            Task { @MainActor in completion(.success(info)) }
        }
    }

    public func revealInFinder(_ url: URL) {
        guard usesSystemCapture else { return }
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    public func copyPathToClipboard(_ url: URL) {
        guard usesSystemCapture else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(url.path(percentEncoded: false), forType: .string)
    }

    public func showOrUpdate(snapshot: ScreenRecorderSnapshot) {
        let hud: ScreenRecorderOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = ScreenRecorderOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onSelectRegion = { [weak self] r in self?.onSelectRegion?(r) }
            created.onSelectFPS = { [weak self] f in self?.onSelectFPS?(f) }
            created.onSelectDuration = { [weak self] d in self?.onSelectDuration?(d) }
            created.onToggleCountdown = { [weak self] in self?.onToggleCountdown?() }
            created.onStartOrStop = { [weak self] in self?.onStartOrStop?() }
            created.onOpenPermissions = { [weak self] in self?.onOpenPermissions?() }
            created.onRevealSaved = { [weak self] in self?.onRevealSaved?() }
            created.onCopySavedPath = { [weak self] in self?.onCopySavedPath?() }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
    }

    public func hideOverlay() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        stopTimers()
        hideOverlay()
    }

    private func installInterruptObservers() {
        removeInterruptObservers()
        let wsCenter = NSWorkspace.shared.notificationCenter
        let names: [Notification.Name] = [
            NSWorkspace.willSleepNotification,
            NSWorkspace.screensDidSleepNotification,
            NSWorkspace.sessionDidResignActiveNotification,
        ]
        for name in names {
            let token = Self.observeNotification(center: wsCenter, name: name) { [weak self] in
                Task { @MainActor [weak self] in
                    self?.onSystemInterrupt?()
                }
            }
            workspaceObservers.append(token)
        }
        screenLockObserver = Self.observeNotification(
            center: DistributedNotificationCenter.default(),
            name: Notification.Name("com.apple.screenIsLocked")
        ) { [weak self] in
            Task { @MainActor [weak self] in
                self?.onSystemInterrupt?()
            }
        }
    }

    private func removeInterruptObservers() {
        let wsCenter = NSWorkspace.shared.notificationCenter
        for token in workspaceObservers {
            wsCenter.removeObserver(token)
        }
        workspaceObservers.removeAll()
        if let screenLockObserver {
            DistributedNotificationCenter.default().removeObserver(screenLockObserver)
            self.screenLockObserver = nil
        }
    }

    private nonisolated static func observeNotification(
        center: NotificationCenter,
        name: Notification.Name,
        onFire: @escaping @Sendable () -> Void
    ) -> any NSObjectProtocol {
        center.addObserver(forName: name, object: nil, queue: nil) { _ in
            onFire()
        }
    }

    /// Computes aspect-preserving pixel dimensions bounded by `maxDimension` (`960 px`) in both axes.
    internal nonisolated static func scaledCaptureDimensions(
        for rect: CGRect,
        maxDimension: Int = ScreenRecorderMetrics.maxGifWidthPx
    ) -> (width: Int, height: Int) {
        let rawW = max(1, Int(rect.width.rounded()))
        let rawH = max(1, Int(rect.height.rounded()))
        let maxSide = max(rawW, rawH)
        guard maxDimension > 0, maxSide > maxDimension else {
            return (rawW, rawH)
        }
        let scale = Double(maxDimension) / Double(maxSide)
        return (
            width: max(1, Int((Double(rawW) * scale).rounded())),
            height: max(1, Int((Double(rawH) * scale).rounded()))
        )
    }

    /// Captures via `ScreenCaptureKit` with `SCContentFilter` excluding Flash's own application
    /// (preventing self-capture of the HUD) and downscaling to `<= 960 px` before returning to main.
    private nonisolated static func captureWithScreenCaptureKit(
        region: ScreenRecorderRegion,
        fallbackRect: CGRect,
        selfPID: pid_t,
        frontmostPID: pid_t?
    ) async -> CGImage? {
        guard let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        else {
            return nil
        }
        let flashApps = content.applications.filter { $0.processID == selfPID }
        let config = SCStreamConfiguration()
        config.showsCursor = true

        let filter: SCContentFilter
        let targetRect: CGRect

        if region == .activeWindow,
            let targetWindow = selectActiveWindow(
                from: content.windows,
                frontmostPID: frontmostPID,
                selfPID: selfPID
            )
        {
            filter = SCContentFilter(desktopIndependentWindow: targetWindow)
            targetRect = targetWindow.frame
        } else {
            guard
                let display = content.displays.first(where: { $0.frame.intersects(fallbackRect) })
                    ?? content.displays.first
            else {
                return nil
            }
            filter = SCContentFilter(
                display: display,
                excludingApplications: flashApps,
                exceptingWindows: []
            )
            let localRect = CGRect(
                x: fallbackRect.minX - display.frame.minX,
                y: fallbackRect.minY - display.frame.minY,
                width: fallbackRect.width,
                height: fallbackRect.height
            ).intersection(CGRect(origin: .zero, size: display.frame.size))
            let captureLocal = localRect.isEmpty ? CGRect(origin: .zero, size: display.frame.size) : localRect
            config.sourceRect = captureLocal
            targetRect = captureLocal
        }

        let dims = scaledCaptureDimensions(for: targetRect)
        config.width = dims.width
        config.height = dims.height

        guard let rawImage = try? await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
        else {
            return nil
        }
        return AnimatedGifEncoder.downscaleIfNeeded(rawImage)
    }

    /// Picks the frontmost on-screen layer-0 window not belonging to Flash itself.
    private nonisolated static func selectActiveWindow(
        from windows: [SCWindow],
        frontmostPID: pid_t?,
        selfPID: pid_t
    ) -> SCWindow? {
        let candidates = windows.filter { win in
            guard win.isOnScreen, win.windowLayer == 0 else { return false }
            guard win.frame.width > ScreenRecorderMetrics.minWindowExtent,
                win.frame.height > ScreenRecorderMetrics.minWindowExtent
            else {
                return false
            }
            guard let ownerPID = win.owningApplication?.processID, ownerPID != selfPID else { return false }
            return true
        }
        if let frontmostPID, frontmostPID != selfPID,
            let match = candidates.first(where: { $0.owningApplication?.processID == frontmostPID })
        {
            return match
        }
        return candidates.first
    }

    private static func resolveCaptureRect(for region: ScreenRecorderRegion) -> CGRect {
        let primaryBounds = CGDisplayBounds(CGMainDisplayID())
        let mouseLocation = NSEvent.mouseLocation
        var mouseBounds = primaryBounds
        if let primaryScreen = NSScreen.screens.first {
            let primaryHeight = primaryScreen.frame.height
            if let matchingScreen = NSScreen.screens.first(where: { $0.frame.contains(mouseLocation) }) {
                let f = matchingScreen.frame
                let cgY = primaryHeight - (f.origin.y + f.height)
                mouseBounds = CGRect(x: f.origin.x, y: cgY, width: f.width, height: f.height)
            }
        }
        let activeBounds =
            region == .activeWindow
            ? resolveActiveWindowBounds(
                frontmostPID: NSWorkspace.shared.frontmostApplication?.processIdentifier,
                selfPID: ProcessInfo.processInfo.processIdentifier
            )
            : nil
        return ScreenRecorderModel.captureRect(
            for: region,
            primaryBounds: primaryBounds,
            mouseDisplayBounds: mouseBounds,
            activeWindowBounds: activeBounds
        )
    }

    /// Resolves the on-screen bounds of the active non-Flash window via `CGWindowListCopyWindowInfo`.
    internal nonisolated static func resolveActiveWindowBounds(
        frontmostPID: pid_t?,
        selfPID: pid_t
    ) -> CGRect? {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
            return nil
        }
        return selectActiveWindowBounds(from: list, frontmostPID: frontmostPID, selfPID: selfPID)
    }

    /// Pure selector over `CGWindowListCopyWindowInfo` dictionaries, testable without live windows.
    internal nonisolated static func selectActiveWindowBounds(
        from entries: [[String: Any]],
        frontmostPID: pid_t?,
        selfPID: pid_t
    ) -> CGRect? {
        var fallback: CGRect?
        for entry in entries {
            guard let layer = entry[kCGWindowLayer as String] as? Int, layer == 0 else { continue }
            guard let ownerNumber = entry[kCGWindowOwnerPID as String] as? NSNumber else { continue }
            let ownerPID = pid_t(ownerNumber.int32Value)
            guard ownerPID != selfPID else { continue }
            guard let boundsDict = entry[kCGWindowBounds as String] as? NSDictionary,
                let rect = CGRect(dictionaryRepresentation: boundsDict),
                rect.width > ScreenRecorderMetrics.minWindowExtent,
                rect.height > ScreenRecorderMetrics.minWindowExtent
            else {
                continue
            }
            if let frontmostPID, frontmostPID != selfPID, ownerPID == frontmostPID {
                return rect
            }
            if fallback == nil {
                fallback = rect
            }
        }
        return fallback
    }

    private static func defaultOutputDirectory() -> URL {
        FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never touches real ScreenCaptureKit, TCC, timers, or disk; encodes real GIF89a bytes in memory.
@MainActor
public final class RecordingScreenRecorderDriver: ScreenRecorderDriver {
    public var hasPermission: Bool = true
    public var stubCapturedFrames: [CGImage] = []
    public var simulatedSaveURL: URL = URL(fileURLWithPath: "/tmp/flash-recording-test.gif")
    public var forcedSaveError: ScreenRecorderSaveError?

    public private(set) var isShown: Bool = false
    public private(set) var hasActiveTimer: Bool = false
    public private(set) var countdownTimerStarts: Int = 0
    public private(set) var captureTimerStarts: Int = 0
    public private(set) var stopTimerCalls: Int = 0
    public private(set) var openSettingsCalls: Int = 0
    public private(set) var captureCalls: [ScreenRecorderRegion] = []
    public private(set) var lastEncodedGIFData: Data?
    public private(set) var revealedURLs: [URL] = []
    public private(set) var copiedPaths: [String] = []
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var lastSnapshot: ScreenRecorderSnapshot?
    private var nextStubFrameIndex = 0

    public var onSelectRegion: (@MainActor (ScreenRecorderRegion) -> Void)?
    public var onSelectFPS: (@MainActor (ScreenRecorderFPS) -> Void)?
    public var onSelectDuration: (@MainActor (ScreenRecorderDuration) -> Void)?
    public var onToggleCountdown: (@MainActor () -> Void)?
    public var onStartOrStop: (@MainActor () -> Void)?
    public var onOpenPermissions: (@MainActor () -> Void)?
    public var onRevealSaved: (@MainActor () -> Void)?
    public var onCopySavedPath: (@MainActor () -> Void)?
    public var onCountdownTick: (@MainActor () -> Void)?
    public var onCaptureTick: (@MainActor () -> Void)?
    public var onSystemInterrupt: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func hasScreenRecordingPermission() -> Bool {
        hasPermission
    }

    public func openScreenRecordingSettings() {
        openSettingsCalls += 1
    }

    public func captureFrame(region: ScreenRecorderRegion, completion: @escaping @MainActor (CGImage?) -> Void) {
        captureCalls.append(region)
        guard !stubCapturedFrames.isEmpty else {
            completion(nil)
            return
        }
        let frame = stubCapturedFrames[nextStubFrameIndex % stubCapturedFrames.count]
        nextStubFrameIndex += 1
        completion(frame)
    }

    public func startCountdownTimer() {
        hasActiveTimer = true
        countdownTimerStarts += 1
    }

    public func startCaptureTimer(fps: ScreenRecorderFPS) {
        hasActiveTimer = true
        captureTimerStarts += 1
    }

    public func stopTimers() {
        hasActiveTimer = false
        stopTimerCalls += 1
    }

    public func triggerCountdownTick() {
        onCountdownTick?()
    }

    public func triggerCaptureTick() {
        onCaptureTick?()
    }

    public func simulateSystemInterrupt() {
        onSystemInterrupt?()
    }

    public func encodeAndSaveGIF(
        frames: [CGImage],
        fps: Int,
        completion: @escaping @MainActor (Result<ScreenRecorderSaveInfo, ScreenRecorderSaveError>) -> Void
    ) {
        if let forcedSaveError {
            completion(.failure(forcedSaveError))
            return
        }
        guard !frames.isEmpty else {
            completion(.failure(.emptyFrames))
            return
        }
        guard let gifData = AnimatedGifEncoder.encode(frames: frames, fps: fps) else {
            completion(.failure(.encodeFailed))
            return
        }
        lastEncodedGIFData = gifData
        let info = ScreenRecorderSaveInfo(
            url: simulatedSaveURL,
            byteCount: gifData.count,
            frameCount: min(frames.count, ScreenRecorderMetrics.maxFrames)
        )
        completion(.success(info))
    }

    public func revealInFinder(_ url: URL) {
        revealedURLs.append(url)
    }

    public func copyPathToClipboard(_ url: URL) {
        copiedPaths.append(url.path(percentEncoded: false))
    }

    public func showOrUpdate(snapshot: ScreenRecorderSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hideOverlay() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        stopTimers()
        isShown = false
        tearDownCount += 1
    }
}

import AppKit
import CoreGraphics
import Foundation

/// Owns per-display Focus Dimmer surfaces and tracks frontmost app switches and display layout
/// changes. Allocates zero panels until enabled and closes every panel immediately on disable or
/// shutdown so nothing can remain stuck on screen.
@MainActor
public final class FocusDimController {
    /// Snapshot of one connected display used to reconcile per-screen dimming surfaces.
    public struct ScreenDescriptor: Equatable, Sendable {
        public let id: String
        public let frame: NSRect

        public init(id: String, frame: NSRect) {
            self.id = id
            self.frame = frame
        }
    }

    public private(set) var model: FocusDimModel
    public private(set) var surfaces: [String: any FocusDimSurfaceControlling] = [:]
    public private(set) var isCurrentlyDimming = false

    public var surfaceFactory: @MainActor (NSRect) -> any FocusDimSurfaceControlling
    public var screensProvider: @MainActor () -> [ScreenDescriptor]
    public var frontmostAppProvider: @MainActor () -> (bundleID: String?, pid: pid_t?)
    public var frontWindowNumberProvider: @MainActor (_ pid: pid_t, _ screenFrame: NSRect) -> Int?
    public var onStateChange: (@MainActor (FocusDimModel) -> Void)?
    public var onVisibilityChange: (@MainActor (_ dimmed: Bool, _ screenCount: Int) -> Void)?

    private let workspaceCenter: NotificationCenter
    private let appCenter: NotificationCenter
    private var activateObserver: NSObjectProtocol?
    private var screenObserver: NSObjectProtocol?

    public init(
        model: FocusDimModel = FocusDimModel(),
        surfaceFactory: (@MainActor (NSRect) -> any FocusDimSurfaceControlling)? = nil,
        screensProvider: (@MainActor () -> [ScreenDescriptor])? = nil,
        frontmostAppProvider: (@MainActor () -> (bundleID: String?, pid: pid_t?))? = nil,
        frontWindowNumberProvider: (@MainActor (_ pid: pid_t, _ screenFrame: NSRect) -> Int?)? = nil,
        workspaceCenter: NotificationCenter = NSWorkspace.shared.notificationCenter,
        appCenter: NotificationCenter = NotificationCenter.default
    ) {
        var initial = model
        if let ownID = Bundle.main.bundleIdentifier, !ownID.isEmpty {
            initial.exclude(bundleID: ownID)
        }
        self.model = initial
        self.surfaceFactory = surfaceFactory ?? { frame in FocusDimPanel(contentRect: frame) }
        self.screensProvider = screensProvider ?? Self.defaultScreens
        self.frontmostAppProvider = frontmostAppProvider ?? Self.defaultFrontmostApp
        self.frontWindowNumberProvider = frontWindowNumberProvider ?? Self.defaultFrontWindowNumber
        self.workspaceCenter = workspaceCenter
        self.appCenter = appCenter
    }

    public var isEnabled: Bool { model.isEnabled }
    public var opacity: Double { model.opacity }
    public var statusSummary: String { model.statusSummary }

    public func enable(animated: Bool = true) {
        model.setEnabled(true)
        installObserversIfNeeded()
        refresh(animated: animated)
        onStateChange?(model)
    }

    public func disable(animated: Bool = false) {
        model.setEnabled(false)
        removeObservers()
        teardownSurfaces()
        setDimmingState(false, screenCount: 0)
        onStateChange?(model)
    }

    public func toggle(animated: Bool = true) {
        if model.isEnabled {
            disable(animated: false)
        } else {
            enable(animated: animated)
        }
    }

    public func setOpacity(_ value: Double, animated: Bool = true) {
        model.setOpacity(value)
        if model.isEnabled {
            refresh(animated: animated)
        }
        onStateChange?(model)
    }

    public func stepUp(animated: Bool = true) {
        model.stepUp()
        if model.isEnabled {
            refresh(animated: animated)
        }
        onStateChange?(model)
    }

    public func stepDown(animated: Bool = true) {
        model.stepDown()
        if model.isEnabled {
            refresh(animated: animated)
        }
        onStateChange?(model)
    }

    public func applyPreset(_ preset: FocusDimPreset, animated: Bool = true) {
        model.applyPreset(preset)
        if model.isEnabled {
            refresh(animated: animated)
        }
        onStateChange?(model)
    }

    public func exclude(bundleID: String) {
        model.exclude(bundleID: bundleID)
        if model.isEnabled {
            refresh(animated: false)
        }
        onStateChange?(model)
    }

    public func include(bundleID: String) {
        model.include(bundleID: bundleID)
        if model.isEnabled {
            refresh(animated: false)
        }
        onStateChange?(model)
    }

    /// Reconciles per-screen dim surfaces against active displays and the frontmost application.
    public func refresh(animated: Bool = false) {
        guard model.isEnabled else {
            teardownSurfaces()
            setDimmingState(false, screenCount: 0)
            return
        }

        let screens = screensProvider()
        reconcileSurfaces(for: screens)

        let front = frontmostAppProvider()
        guard model.shouldDim(frontmostBundleID: front.bundleID) else {
            for surface in surfaces.values {
                surface.hide(animated: animated)
            }
            setDimmingState(false, screenCount: surfaces.count)
            return
        }

        let alpha = CGFloat(model.opacity)
        for screen in screens {
            guard let surface = surfaces[screen.id] else { continue }
            let belowWindow = front.pid.flatMap { frontWindowNumberProvider($0, screen.frame) }
            surface.show(opacity: alpha, animated: animated, belowWindowNumber: belowWindow)
        }
        setDimmingState(!screens.isEmpty, screenCount: screens.count)
    }

    /// Immediately removes observers and closes every dimming surface on app shutdown.
    public func shutdown() {
        removeObservers()
        teardownSurfaces()
        model.setEnabled(false)
        setDimmingState(false, screenCount: 0)
        onStateChange = nil
        onVisibilityChange = nil
    }

    private func reconcileSurfaces(for screens: [ScreenDescriptor]) {
        let validIDs = Set(screens.map(\.id))
        for staleID in surfaces.keys where !validIDs.contains(staleID) {
            surfaces.removeValue(forKey: staleID)?.closeImmediately()
        }
        for screen in screens {
            if let existing = surfaces[screen.id] {
                existing.update(frame: screen.frame)
            } else {
                surfaces[screen.id] = surfaceFactory(screen.frame)
            }
        }
    }

    private func teardownSurfaces() {
        for surface in surfaces.values {
            surface.closeImmediately()
        }
        surfaces.removeAll()
    }

    private func setDimmingState(_ dimmed: Bool, screenCount: Int) {
        let changed = isCurrentlyDimming != dimmed
        isCurrentlyDimming = dimmed
        if changed {
            onVisibilityChange?(dimmed, screenCount)
        }
    }

    private func installObserversIfNeeded() {
        if activateObserver == nil {
            activateObserver = workspaceCenter.addObserver(
                forName: NSWorkspace.didActivateApplicationNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                Task { @MainActor [weak self] in
                    self?.refresh(animated: false)
                }
            }
        }
        if screenObserver == nil {
            screenObserver = appCenter.addObserver(
                forName: NSApplication.didChangeScreenParametersNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                Task { @MainActor [weak self] in
                    self?.refresh(animated: false)
                }
            }
        }
    }

    private func removeObservers() {
        if let activateObserver {
            workspaceCenter.removeObserver(activateObserver)
            self.activateObserver = nil
        }
        if let screenObserver {
            appCenter.removeObserver(screenObserver)
            self.screenObserver = nil
        }
    }

    private static func defaultScreens() -> [ScreenDescriptor] {
        NSScreen.screens.enumerated().map { index, screen in
            let number =
                (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
            let id = number.map { "display-\($0)" } ?? "display-idx-\(index)"
            return ScreenDescriptor(id: id, frame: screen.frame)
        }
    }

    private static func defaultFrontmostApp() -> (bundleID: String?, pid: pid_t?) {
        guard let app = NSWorkspace.shared.frontmostApplication else {
            return (nil, nil)
        }
        return (app.bundleIdentifier, app.processIdentifier)
    }

    /// Finds the frontmost normal-layer window number belonging to `pid` (requiring zero TCC
    /// permissions) so the dim panel orders strictly behind the active app's window.
    private static func defaultFrontWindowNumber(for pid: pid_t, on screenFrame: NSRect) -> Int? {
        guard
            let list = CGWindowListCopyWindowInfo(
                [.optionOnScreenOnly, .excludeDesktopElements],
                kCGNullWindowID
            ) as? [[String: Any]]
        else {
            return nil
        }
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        var fallbackMatch: Int?
        for entry in list {
            guard
                let ownerPID = entry[kCGWindowOwnerPID as String] as? Int32,
                ownerPID == pid,
                let layer = entry[kCGWindowLayer as String] as? Int,
                layer == 0,
                let windowNumber = entry[kCGWindowNumber as String] as? Int,
                windowNumber > 0
            else {
                continue
            }
            if fallbackMatch == nil {
                fallbackMatch = windowNumber
            }
            if let boundsDict = entry[kCGWindowBounds as String] as? NSDictionary,
                let cgRect = CGRect(dictionaryRepresentation: boundsDict),
                primaryHeight > 0
            {
                let appKitY = primaryHeight - cgRect.origin.y - cgRect.height
                let appKitRect = NSRect(x: cgRect.origin.x, y: appKitY, width: cgRect.width, height: cgRect.height)
                if appKitRect.intersects(screenFrame) {
                    return windowNumber
                }
            }
        }
        return fallbackMatch
    }
}

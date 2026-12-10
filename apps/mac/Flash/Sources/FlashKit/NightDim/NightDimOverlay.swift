import AppKit
import Foundation

/// Borderless, shadowless, click-through overlay panel covering one `NSScreen`.
/// Never accepts key/main focus and passes all pointer and keyboard events straight through.
@MainActor
public final class NightDimOverlayWindow: NSPanel {
    private let ordersOnScreen: Bool
    public private(set) var appliedTint: NightDimOverlayTint?
    public private(set) var surfaceFrame: NSRect
    public private(set) var isShown = false

    public init(contentRect: NSRect, ordersOnScreen: Bool = true) {
        self.ordersOnScreen = ordersOnScreen
        self.surfaceFrame = contentRect
        super.init(
            contentRect: contentRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .screenSaver
        hidesOnDeactivate = false
        ignoresMouseEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.nightdim.overlay")
        setAccessibilityLabel("Night Warmth and Extra Dim Overlay")
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    public func apply(tint: NightDimOverlayTint, frame newFrame: NSRect) {
        appliedTint = tint
        surfaceFrame = newFrame
        if frame != newFrame {
            setFrame(newFrame, display: false)
        }
        backgroundColor = NightDimMetrics.overlayColor(
            red: tint.red,
            green: tint.green,
            blue: tint.blue,
            alpha: tint.alpha
        )
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func tearDown() {
        appliedTint = nil
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }
}

/// Multi-monitor click-through overlay driver that creates one `NightDimOverlayWindow` per attached display
/// and automatically syncs windows on `NSApplication.didChangeScreenParametersNotification`.
/// Holds zero overlay windows, zero observers, and zero timers while disabled.
@MainActor
public final class MultiScreenNightDimDriver: NightDimDriver {
    public private(set) var windows: [NightDimOverlayWindow] = []
    private let screenFramesProvider: @MainActor () -> [NSRect]
    private let notificationCenter: NotificationCenter
    private let ordersWindowsOnScreen: Bool
    private var screenObserver: NSObjectProtocol?
    private var lastTint: NightDimOverlayTint?

    public var overlayCount: Int {
        windows.count
    }

    public var isActive: Bool {
        lastTint != nil && !windows.isEmpty
    }

    public init(
        screenFramesProvider: (@MainActor () -> [NSRect])? = nil,
        notificationCenter: NotificationCenter = .default,
        ordersWindowsOnScreen: Bool = true
    ) {
        self.screenFramesProvider = screenFramesProvider ?? { NSScreen.screens.map(\.frame) }
        self.notificationCenter = notificationCenter
        self.ordersWindowsOnScreen = ordersWindowsOnScreen
    }

    public func apply(tint: NightDimOverlayTint) {
        lastTint = tint
        installScreenObserverIfNeeded()
        reconcileWindows(tint: tint)
    }

    public func removeAll() {
        lastTint = nil
        removeScreenObserver()
        for window in windows {
            window.tearDown()
        }
        windows.removeAll()
    }

    /// Re-synchronizes overlay windows against current attached display frames when active.
    public func syncScreens() {
        guard let tint = lastTint else { return }
        reconcileWindows(tint: tint)
    }

    private func reconcileWindows(tint: NightDimOverlayTint) {
        let frames = screenFramesProvider()
        while windows.count > frames.count {
            let extra = windows.removeLast()
            extra.tearDown()
        }
        while windows.count < frames.count {
            let rect = frames[windows.count]
            let created = NightDimOverlayWindow(
                contentRect: rect,
                ordersOnScreen: ordersWindowsOnScreen
            )
            windows.append(created)
        }
        for (window, rect) in zip(windows, frames) {
            window.apply(tint: tint, frame: rect)
        }
    }

    private func installScreenObserverIfNeeded() {
        guard screenObserver == nil else { return }
        screenObserver = notificationCenter.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    self?.syncScreens()
                }
            } else {
                Task { @MainActor [weak self] in
                    self?.syncScreens()
                }
            }
        }
    }

    private func removeScreenObserver() {
        if let screenObserver {
            notificationCenter.removeObserver(screenObserver)
            self.screenObserver = nil
        }
    }
}

/// Headless recording driver used in `--system-runner record` and unit tests without touching WindowServer.
@MainActor
public final class RecordingNightDimDriver: NightDimDriver {
    public var simulatedScreenCount: Int
    public private(set) var isActive = false
    public private(set) var overlayCount = 0
    public private(set) var applyCalls: [NightDimOverlayTint] = []
    public private(set) var removeCount = 0
    public private(set) var lastTint: NightDimOverlayTint?

    public init(simulatedScreenCount: Int = 1) {
        self.simulatedScreenCount = max(1, simulatedScreenCount)
    }

    public func apply(tint: NightDimOverlayTint) {
        isActive = true
        overlayCount = simulatedScreenCount
        lastTint = tint
        applyCalls.append(tint)
    }

    public func removeAll() {
        isActive = false
        overlayCount = 0
        lastTint = nil
        removeCount += 1
    }
}

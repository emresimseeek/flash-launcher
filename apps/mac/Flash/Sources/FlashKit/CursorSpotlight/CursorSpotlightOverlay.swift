import AppKit
import Foundation

/// Transparent, borderless, shadowless, click-through `NSPanel` rendering the cursor spotlight ring.
/// Never accepts focus and passes every pointer and keyboard event straight through.
@MainActor
public final class CursorSpotlightOverlayPanel: NSPanel {
    private let ringView: CursorSpotlightRingView
    private let ordersOnScreen: Bool
    public private(set) var surfaceFrame: NSRect
    public private(set) var isShown = false

    public init(contentRect: NSRect, ordersOnScreen: Bool = true) {
        self.ordersOnScreen = ordersOnScreen
        self.surfaceFrame = contentRect
        self.ringView = CursorSpotlightRingView(frame: NSRect(origin: .zero, size: contentRect.size))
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
        setAccessibilityIdentifier("flash.cursorspotlight.overlay")
        setAccessibilityLabel("Presentation Cursor Spotlight")
        contentView = ringView
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    public func configure(radius: CGFloat, style: CursorSpotlightStyle, frame newFrame: NSRect) {
        surfaceFrame = newFrame
        ringView.configure(radius: radius, style: style)
        ringView.frame = NSRect(origin: .zero, size: newFrame.size)
        if frame != newFrame {
            setFrame(newFrame, display: false)
        }
        ringView.needsDisplay = true
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func move(to newFrame: NSRect) {
        guard surfaceFrame != newFrame else { return }
        surfaceFrame = newFrame
        setFrameOrigin(newFrame.origin)
    }

    public func tearDown() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }
}

/// Custom anti-aliased `NSBezierPath` ring and soft halo view drawn with `CursorSpotlightMetrics` tokens.
@MainActor
private final class CursorSpotlightRingView: NSView {
    private var radius: CGFloat = CursorSpotlightMetrics.defaultRadius
    private var style: CursorSpotlightStyle = .champagneRing

    override var isOpaque: Bool { false }

    func configure(radius: CGFloat, style: CursorSpotlightStyle) {
        self.radius = radius
        self.style = style
    }

    override func draw(_ dirtyRect: NSRect) {
        let centerX = bounds.midX
        let centerY = bounds.midY
        let diameter = radius * CursorSpotlightMetrics.diameterMultiplier
        let ovalRect = NSRect(
            x: centerX - radius,
            y: centerY - radius,
            width: diameter,
            height: diameter
        )

        if let fill = CursorSpotlightMetrics.fillColor(for: style) {
            fill.setFill()
            NSBezierPath(ovalIn: ovalRect).fill()
        }

        let haloPath = NSBezierPath(ovalIn: ovalRect)
        haloPath.lineWidth = CursorSpotlightMetrics.haloStrokeWidth
        CursorSpotlightMetrics.haloColor(for: style).setStroke()
        haloPath.stroke()

        let ringPath = NSBezierPath(ovalIn: ovalRect)
        ringPath.lineWidth = CursorSpotlightMetrics.ringStrokeWidth
        CursorSpotlightMetrics.strokeColor(for: style).setStroke()
        ringPath.stroke()
    }
}

/// Live click-through spotlight driver that tracks `NSEvent.mouseLocation` at ~60 Hz ONLY while active.
/// Holds zero panels, zero timers, and zero CPU while hidden.
@MainActor
public final class LiveCursorSpotlightDriver: CursorSpotlightOverlayDriver {
    public private(set) var panel: CursorSpotlightOverlayPanel?
    private var trackingTimer: Timer?
    private var activeRadius: CGFloat = CursorSpotlightMetrics.defaultRadius
    private let mouseLocationProvider: @MainActor () -> NSPoint
    private let ordersOnScreen: Bool
    private let startsTimer: Bool

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var isTracking: Bool {
        trackingTimer != nil
    }

    public var currentFrame: NSRect {
        panel?.surfaceFrame ?? .zero
    }

    public init(
        mouseLocationProvider: (@MainActor () -> NSPoint)? = nil,
        ordersOnScreen: Bool = true,
        startsTimer: Bool = true
    ) {
        self.mouseLocationProvider = mouseLocationProvider ?? { NSEvent.mouseLocation }
        self.ordersOnScreen = ordersOnScreen
        self.startsTimer = startsTimer
    }

    public func showOrUpdate(radius: CGFloat, style: CursorSpotlightStyle, around point: NSPoint) {
        activeRadius = CursorSpotlightModel.clampRadius(radius)
        let targetFrame = CursorSpotlightModel.bounds(around: point, radius: activeRadius)
        let targetPanel: CursorSpotlightOverlayPanel
        if let existing = panel {
            targetPanel = existing
        } else {
            let created = CursorSpotlightOverlayPanel(
                contentRect: targetFrame,
                ordersOnScreen: ordersOnScreen
            )
            panel = created
            targetPanel = created
        }
        targetPanel.configure(radius: activeRadius, style: style, frame: targetFrame)
        startTrackingTimerIfNeeded()
    }

    public func hide() {
        trackingTimer?.invalidate()
        trackingTimer = nil
        panel?.tearDown()
        panel = nil
    }

    /// Manually polls cursor position once (also called by the ~60 Hz timer while active).
    public func trackCursorTick() {
        guard let panel, panel.isShown else { return }
        let point = mouseLocationProvider()
        let nextFrame = CursorSpotlightModel.bounds(around: point, radius: activeRadius)
        panel.move(to: nextFrame)
    }

    private func startTrackingTimerIfNeeded() {
        guard startsTimer, trackingTimer == nil else { return }
        let timer = Timer.scheduledTimer(
            withTimeInterval: CursorSpotlightMetrics.trackingInterval,
            repeats: true
        ) { [weak self] _ in
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    self?.trackCursorTick()
                }
            } else {
                Task { @MainActor [weak self] in
                    self?.trackCursorTick()
                }
            }
        }
        timer.tolerance = CursorSpotlightMetrics.timerTolerance
        trackingTimer = timer
    }
}

/// Headless recording driver used in `--system-runner record` and unit tests with zero timers or panels.
@MainActor
public final class RecordingCursorSpotlightDriver: CursorSpotlightOverlayDriver {
    public private(set) var isShown = false
    public private(set) var isTracking = false
    public private(set) var currentFrame: NSRect = .zero
    public private(set) var showCount = 0
    public private(set) var hideCount = 0
    public private(set) var lastRadius: CGFloat?
    public private(set) var lastStyle: CursorSpotlightStyle?
    public private(set) var lastPoint: NSPoint?

    public init() {}

    public func showOrUpdate(radius: CGFloat, style: CursorSpotlightStyle, around point: NSPoint) {
        isShown = true
        isTracking = true
        showCount += 1
        lastRadius = radius
        lastStyle = style
        lastPoint = point
        currentFrame = CursorSpotlightModel.bounds(around: point, radius: radius)
    }

    public func hide() {
        isShown = false
        isTracking = false
        currentFrame = .zero
        hideCount += 1
    }
}

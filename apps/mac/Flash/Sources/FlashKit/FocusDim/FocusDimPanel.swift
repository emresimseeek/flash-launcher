import AppKit
import Foundation

/// Abstraction over a per-display dimming surface so `FocusDimController` can be verified
/// headlessly without ordering windows onto the live WindowServer.
@MainActor
public protocol FocusDimSurfaceControlling: AnyObject {
    var surfaceFrame: NSRect { get }
    var currentOpacity: CGFloat { get }
    var isShown: Bool { get }
    var orderedBelowWindowNumber: Int? { get }

    func update(frame: NSRect)
    func show(opacity: CGFloat, animated: Bool, belowWindowNumber: Int?)
    func hide(animated: Bool)
    func closeImmediately()
}

/// Borderless, shadowless, click-through `NSPanel` painted in Space Black (`#060606`) that sits at
/// `.normal` level directly beneath the frontmost application's window so inactive background
/// windows are softly dimmed while Flash's floating panels and the active window remain crisp.
@MainActor
public final class FocusDimPanel: NSPanel, FocusDimSurfaceControlling {
    public private(set) var isShown = false
    public private(set) var currentOpacity: CGFloat = 0
    public private(set) var orderedBelowWindowNumber: Int?

    public init(contentRect: NSRect) {
        super.init(
            contentRect: contentRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = false
        level = .normal
        hidesOnDeactivate = false
        ignoresMouseEvents = true
        collectionBehavior = [.canJoinAllSpaces, .stationary, .ignoresCycle, .fullScreenAuxiliary]
        isOpaque = false
        backgroundColor = FocusDimMetrics.dimColor
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        alphaValue = 0
        setAccessibilityIdentifier("flash.focusdim.panel")
        setAccessibilityLabel("Focus Dimmer")
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public var surfaceFrame: NSRect { frame }

    public func update(frame newFrame: NSRect) {
        if frame != newFrame {
            setFrame(newFrame, display: false)
        }
    }

    public func show(opacity: CGFloat, animated: Bool, belowWindowNumber: Int?) {
        orderedBelowWindowNumber = belowWindowNumber
        currentOpacity = opacity
        isShown = true

        if let belowWindowNumber, belowWindowNumber > 0 {
            order(.below, relativeTo: belowWindowNumber)
        } else {
            orderBack(nil)
        }

        if animated {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = FocusDimMetrics.fadeDuration
                animator().alphaValue = opacity
            }
        } else {
            alphaValue = opacity
        }
    }

    public func hide(animated: Bool) {
        currentOpacity = 0
        isShown = false
        orderedBelowWindowNumber = nil

        if animated {
            NSAnimationContext.runAnimationGroup(
                { context in
                    context.duration = FocusDimMetrics.fadeDuration
                    animator().alphaValue = 0
                },
                completionHandler: { [weak self] in
                    Task { @MainActor [weak self] in
                        guard let self, !self.isShown else { return }
                        self.orderOut(nil)
                    }
                }
            )
        } else {
            alphaValue = 0
            orderOut(nil)
        }
    }

    public func closeImmediately() {
        currentOpacity = 0
        isShown = false
        orderedBelowWindowNumber = nil
        alphaValue = 0
        orderOut(nil)
    }
}

/// Headless recording surface used in `--system-runner record` mode and logic tests so zero
/// WindowServer panels are ever created or ordered on screen.
@MainActor
public final class RecordingFocusDimSurface: FocusDimSurfaceControlling {
    public private(set) var surfaceFrame: NSRect
    public private(set) var currentOpacity: CGFloat = 0
    public private(set) var isShown = false
    public private(set) var orderedBelowWindowNumber: Int?
    public private(set) var closeCount = 0

    public init(frame: NSRect) {
        self.surfaceFrame = frame
    }

    public func update(frame: NSRect) {
        surfaceFrame = frame
    }

    public func show(opacity: CGFloat, animated: Bool, belowWindowNumber: Int?) {
        currentOpacity = opacity
        isShown = true
        orderedBelowWindowNumber = belowWindowNumber
    }

    public func hide(animated: Bool) {
        currentOpacity = 0
        isShown = false
        orderedBelowWindowNumber = nil
    }

    public func closeImmediately() {
        currentOpacity = 0
        isShown = false
        orderedBelowWindowNumber = nil
        closeCount += 1
    }
}

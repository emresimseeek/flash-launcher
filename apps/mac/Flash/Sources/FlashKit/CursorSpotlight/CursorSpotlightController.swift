import AppKit
import Foundation

/// Coordinates `CursorSpotlightModel` and `CursorSpotlightOverlayDriver` with privacy-safe logging
/// (enabled state, radius in points, and style name only; never logs cursor coordinates or app names).
@MainActor
public final class CursorSpotlightController {
    public let model: CursorSpotlightModel
    private let driver: any CursorSpotlightOverlayDriver
    private let mouseLocationProvider: @MainActor () -> NSPoint
    private let log: LogSink?

    /// Invoked whenever enabled state, ring radius, or visual style changes.
    public var onStateChange: (@MainActor (CursorSpotlightSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isEnabled: Bool {
        model.isEnabled
    }

    public var radius: CGFloat {
        model.radius
    }

    public var style: CursorSpotlightStyle {
        model.style
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: CursorSpotlightModel = CursorSpotlightModel(),
        driver: any CursorSpotlightOverlayDriver,
        mouseLocationProvider: (@MainActor () -> NSPoint)? = nil,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.mouseLocationProvider = mouseLocationProvider ?? { NSEvent.mouseLocation }
        self.log = log
    }

    /// Toggles Presentation Cursor Spotlight on or off around the current cursor location.
    @discardableResult
    public func toggle() -> Bool {
        let enabled = model.toggle()
        syncDriverAndNotify(announceStatus: true)
        return enabled
    }

    /// Enables Presentation Cursor Spotlight immediately.
    public func enable() {
        model.setEnabled(true)
        syncDriverAndNotify(announceStatus: true)
    }

    /// Disables Presentation Cursor Spotlight and stops any cursor tracking timer immediately.
    public func disable() {
        model.setEnabled(false)
        syncDriverAndNotify(announceStatus: true)
    }

    /// Cycles to the next style (`Champagne -> Amber -> Crimson -> Champagne`) and enables if off.
    @discardableResult
    public func cycleStyle() -> CursorSpotlightStyle {
        let nextStyle = model.cycleStyle()
        model.setEnabled(true)
        syncDriverAndNotify(announceStatus: true)
        return nextStyle
    }

    /// Selects a specific style and enables the spotlight overlay.
    public func setStyle(_ newStyle: CursorSpotlightStyle) {
        model.setStyle(newStyle)
        model.setEnabled(true)
        syncDriverAndNotify(announceStatus: true)
    }

    /// Adjusts the spotlight ring radius by `delta` points (clamped to `24...120` pt).
    @discardableResult
    public func adjustRadius(delta: CGFloat) -> CGFloat {
        let updated = model.adjustRadius(delta: delta)
        syncDriverAndNotify(announceStatus: model.isEnabled)
        return updated
    }

    /// Unconditionally stops tracking, removes the overlay panel, and clears callbacks on app quit.
    public func shutdown() {
        model.setEnabled(false)
        driver.hide()
        onStateChange = nil
        onStatus = nil
    }

    private func syncDriverAndNotify(announceStatus: Bool) {
        let snap = model.snapshot()
        if snap.isEnabled {
            let cursor = mouseLocationProvider()
            driver.showOrUpdate(radius: snap.radius, style: snap.style, around: cursor)
        } else {
            driver.hide()
        }
        let radiusInt = Int(snap.radius.rounded())
        log?.write(
            .info,
            "cursor_spotlight enabled=\(snap.isEnabled ? 1 : 0) radius=\(radiusInt) style=\(snap.style.rawValue)"
        )
        onStateChange?(snap)
        if announceStatus {
            onStatus?(snap.summaryText)
        }
    }
}

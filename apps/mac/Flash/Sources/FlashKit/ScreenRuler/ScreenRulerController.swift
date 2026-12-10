import AppKit
import Foundation

/// Owns the transparent full-screen Screen Ruler overlay and its in-memory measurement model.
/// Allocates zero panel state until activated and cleans up cleanly on dismiss or shutdown.
@MainActor
public final class ScreenRulerController {
    public private(set) var model: ScreenRulerModel
    public private(set) var panel: ScreenRulerPanel?
    public private(set) var isActive = false
    public private(set) var feedbackText: String?

    public var presentPanel: @MainActor (ScreenRulerPanel) -> Void
    public var dismissPanel: @MainActor (ScreenRulerPanel) -> Void
    public var copyTextHandler: @MainActor (String) -> Void
    public var screenProvider: @MainActor () -> (frame: NSRect, scaleFactor: CGFloat)
    /// Optional status callback (never receives user data or paths).
    public var onStatus: (@MainActor (String) -> Void)?

    public init(
        maxSaved: Int = ScreenRulerMetrics.maxSavedMeasurements,
        presentPanel: (@MainActor (ScreenRulerPanel) -> Void)? = nil,
        dismissPanel: (@MainActor (ScreenRulerPanel) -> Void)? = nil,
        copyTextHandler: (@MainActor (String) -> Void)? = nil,
        screenProvider: (@MainActor () -> (frame: NSRect, scaleFactor: CGFloat))? = nil
    ) {
        self.model = ScreenRulerModel(maxSaved: maxSaved)
        self.presentPanel =
            presentPanel ?? { panel in
                panel.makeKeyAndOrderFront(nil)
                panel.orderFrontRegardless()
            }
        self.dismissPanel = dismissPanel ?? { panel in panel.orderOut(nil) }
        self.copyTextHandler = copyTextHandler ?? Self.defaultCopyText
        self.screenProvider = screenProvider ?? Self.defaultScreen
    }

    public var savedMeasurements: [ScreenRulerMeasurement] { model.savedMeasurements }
    public var currentMeasurement: ScreenRulerMeasurement? { model.currentMeasurement }

    /// Activates the transparent full-screen Screen Ruler overlay on the current display.
    public func show() {
        let display = screenProvider()
        model.scaleFactor = display.scaleFactor
        feedbackText = nil
        let active = ensurePanel(frame: display.frame)
        active.setFrame(display.frame, display: false)
        active.render(model: model, feedbackText: feedbackText)
        isActive = true
        presentPanel(active)
    }

    /// Dismisses the Screen Ruler overlay cleanly while keeping any saved session history intact.
    public func dismiss() {
        guard let panel else {
            isActive = false
            return
        }
        isActive = false
        feedbackText = nil
        if model.isDragging {
            _ = model.endDrag(at: model.cursorPoint, shiftHeld: model.isShiftHeld)
        }
        dismissPanel(panel)
    }

    public func toggle() {
        if isActive {
            dismiss()
        } else {
            show()
        }
    }

    public func updateCursor(_ point: CGPoint, shiftHeld: Bool) {
        model.updateCursor(point, shiftHeld: shiftHeld)
        panel?.render(model: model, feedbackText: feedbackText)
    }

    public func beginDrag(at point: CGPoint, shiftHeld: Bool) {
        feedbackText = nil
        model.beginDrag(at: point, shiftHeld: shiftHeld)
        panel?.render(model: model, feedbackText: feedbackText)
    }

    public func updateDrag(to point: CGPoint, shiftHeld: Bool) {
        model.updateDrag(to: point, shiftHeld: shiftHeld)
        panel?.render(model: model, feedbackText: feedbackText)
    }

    @discardableResult
    public func endDrag(at point: CGPoint, shiftHeld: Bool) -> ScreenRulerMeasurement? {
        let committed = model.endDrag(at: point, shiftHeld: shiftHeld)
        panel?.render(model: model, feedbackText: feedbackText)
        return committed
    }

    public func setShiftHeld(_ shiftHeld: Bool) {
        model.setShiftHeld(shiftHeld)
        panel?.render(model: model, feedbackText: feedbackText)
    }

    /// Copies the active or most recent measurement in `format` and returns the copied string.
    @discardableResult
    public func copyCurrent(_ format: ScreenRulerCopyFormat) -> String? {
        guard let measurement = model.currentMeasurement else { return nil }
        let formatted = measurement.formatted(format)
        copyTextHandler(formatted)
        feedbackText = "Copied \(formatted)"
        panel?.render(model: model, feedbackText: feedbackText)
        onStatus?("Copied measurement")
        return formatted
    }

    public func clearSaved() {
        model.clearSaved()
        feedbackText = nil
        panel?.render(model: model, feedbackText: feedbackText)
    }

    /// Dismisses the overlay, releases callbacks, and clears memory on app shutdown.
    public func shutdown() {
        if let panel {
            dismissPanel(panel)
            panel.releaseCallbacks()
        }
        panel = nil
        isActive = false
        feedbackText = nil
        model.reset()
    }

    private func ensurePanel(frame: NSRect) -> ScreenRulerPanel {
        if let existing = panel {
            return existing
        }
        let created = ScreenRulerPanel(contentRect: frame)
        created.onDismiss = { [weak self] in self?.dismiss() }
        created.onCursorMoved = { [weak self] point, shift in self?.updateCursor(point, shiftHeld: shift) }
        created.onDragBegan = { [weak self] point, shift in self?.beginDrag(at: point, shiftHeld: shift) }
        created.onDragUpdated = { [weak self] point, shift in self?.updateDrag(to: point, shiftHeld: shift) }
        created.onDragEnded = { [weak self] point, shift in _ = self?.endDrag(at: point, shiftHeld: shift) }
        created.onShiftChanged = { [weak self] shift in self?.setShiftHeld(shift) }
        created.onCopy = { [weak self] format in _ = self?.copyCurrent(format) }
        created.onClearSaved = { [weak self] in self?.clearSaved() }
        panel = created
        return created
    }

    private static func defaultCopyText(_ text: String) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }

    private static func defaultScreen() -> (frame: NSRect, scaleFactor: CGFloat) {
        let pointer = NSEvent.mouseLocation
        let screen =
            NSScreen.screens.first(where: { $0.frame.contains(pointer) })
            ?? NSScreen.main
            ?? NSScreen.screens.first
        if let screen {
            return (screen.frame, screen.backingScaleFactor)
        }
        return (
            NSRect(
                x: 0,
                y: 0,
                width: ScreenRulerMetrics.fallbackScreenWidth,
                height: ScreenRulerMetrics.fallbackScreenHeight
            ),
            ScreenRulerMetrics.defaultScaleFactor
        )
    }
}

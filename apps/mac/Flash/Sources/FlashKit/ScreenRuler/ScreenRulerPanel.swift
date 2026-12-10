import AppKit
import Carbon.HIToolbox
import Foundation

/// Borderless, transparent full-screen `NSPanel` hosting the interactive Screen Ruler canvas.
/// Uses only mouse coordinates and AppKit drawing, requiring zero Screen Recording permission.
@MainActor
public final class ScreenRulerPanel: NSPanel {
    public let canvasView: ScreenRulerCanvasView

    public var onDismiss: (@MainActor () -> Void)?
    public var onCursorMoved: (@MainActor (CGPoint, Bool) -> Void)?
    public var onDragBegan: (@MainActor (CGPoint, Bool) -> Void)?
    public var onDragUpdated: (@MainActor (CGPoint, Bool) -> Void)?
    public var onDragEnded: (@MainActor (CGPoint, Bool) -> Void)?
    public var onShiftChanged: (@MainActor (Bool) -> Void)?
    public var onCopy: (@MainActor (ScreenRulerCopyFormat) -> Void)?
    public var onClearSaved: (@MainActor () -> Void)?

    public init(contentRect: NSRect) {
        self.canvasView = ScreenRulerCanvasView(frame: NSRect(origin: .zero, size: contentRect.size))
        super.init(
            contentRect: contentRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        appearance = NSAppearance(named: .darkAqua)
        level = .floating
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        acceptsMouseMovedEvents = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.screenruler.panel")
        setAccessibilityLabel("Screen Ruler")
        contentView = canvasView

        canvasView.onCursorMoved = { [weak self] point, shift in self?.onCursorMoved?(point, shift) }
        canvasView.onDragBegan = { [weak self] point, shift in self?.onDragBegan?(point, shift) }
        canvasView.onDragUpdated = { [weak self] point, shift in self?.onDragUpdated?(point, shift) }
        canvasView.onDragEnded = { [weak self] point, shift in self?.onDragEnded?(point, shift) }
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func render(model: ScreenRulerModel, feedbackText: String?) {
        canvasView.render(model: model, feedbackText: feedbackText)
    }

    public func releaseCallbacks() {
        onDismiss = nil
        onCursorMoved = nil
        onDragBegan = nil
        onDragUpdated = nil
        onDragEnded = nil
        onShiftChanged = nil
        onCopy = nil
        onClearSaved = nil
        canvasView.releaseCallbacks()
    }

    public override func cancelOperation(_ sender: Any?) {
        onDismiss?()
    }

    public override func flagsChanged(with event: NSEvent) {
        onShiftChanged?(event.modifierFlags.contains(.shift))
        super.flagsChanged(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if handleShortcut(event) {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public override func keyDown(with event: NSEvent) {
        if handleShortcut(event) {
            return
        }
        super.keyDown(with: event)
    }

    /// Handles Screen Ruler shortcuts:
    /// - `Esc` / `⌘W`: dismiss overlay
    /// - `C`: copy compact `W×H`
    /// - `⌘C`: copy CSS dimensions (`width: ...; height: ...;`)
    /// - `⇧C`: copy pixel dimensions (`W × H px @2x`)
    /// - `⌥C`: copy Swift `CGSize(width: ..., height: ...)`
    /// - `⌫`: clear saved measurements
    @discardableResult
    public func handleShortcut(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let keyCode = Int(event.keyCode)

        if keyCode == kVK_Escape && mods.isEmpty {
            onDismiss?()
            return true
        }
        if (keyCode == kVK_Delete || keyCode == kVK_ForwardDelete) && mods.isEmpty {
            onClearSaved?()
            return true
        }
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""
        if chars == "w", mods == .command {
            onDismiss?()
            return true
        }
        guard chars == "c", !mods.contains(.control) else {
            return false
        }
        if mods == .command {
            onCopy?(.css)
            return true
        }
        if mods == .shift {
            onCopy?(.dimensionsPx)
            return true
        }
        if mods == .option {
            onCopy?(.swiftCGSize)
            return true
        }
        if mods.isEmpty {
            onCopy?(.compactDimensions)
            return true
        }
        return false
    }
}

/// Full-screen transparent canvas rendering Space Black Matte crosshairs, tick-marked ruler guides,
/// and the live measurement HUD pill.
@MainActor
public final class ScreenRulerCanvasView: NSView {
    private let hintPill = NSView()
    private let hintLabel = NSTextField(
        labelWithString:
            "Drag to measure \u{00B7} Shift lock axis \u{00B7} C copy W\u{00D7}H \u{00B7} \u{2318}C copy CSS \u{00B7} Esc close"
    )
    private let hudPill = NSView()
    public let primaryLabel = NSTextField(labelWithString: "")
    public let secondaryLabel = NSTextField(labelWithString: "")
    public let detailLabel = NSTextField(labelWithString: "")

    public private(set) var model = ScreenRulerModel()
    public private(set) var feedbackText: String?

    public var onCursorMoved: (@MainActor (CGPoint, Bool) -> Void)?
    public var onDragBegan: (@MainActor (CGPoint, Bool) -> Void)?
    public var onDragUpdated: (@MainActor (CGPoint, Bool) -> Void)?
    public var onDragEnded: (@MainActor (CGPoint, Bool) -> Void)?

    public override var isFlipped: Bool { true }

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("flash.screenruler.canvas")

        hintPill.wantsLayer = true
        hintPill.layer?.cornerRadius = ScreenRulerMetrics.hintPillRadius
        hintPill.layer?.borderWidth = ScreenRulerMetrics.hudBorderWidth
        hintPill.setAccessibilityIdentifier("flash.screenruler.hint")
        addSubview(hintPill)

        hintLabel.font = FlashFont.badge
        hintLabel.textColor = FlashColor.textSecondary
        hintLabel.alignment = .center
        hintPill.addSubview(hintLabel)

        hudPill.wantsLayer = true
        hudPill.layer?.cornerRadius = ScreenRulerMetrics.hudCornerRadius
        hudPill.layer?.borderWidth = ScreenRulerMetrics.hudBorderWidth
        hudPill.setAccessibilityIdentifier("flash.screenruler.hud")
        addSubview(hudPill)

        primaryLabel.font = FlashFont.code
        primaryLabel.textColor = FlashColor.textPrimary
        primaryLabel.setAccessibilityIdentifier("flash.screenruler.primary")
        hudPill.addSubview(primaryLabel)

        secondaryLabel.font = FlashFont.keycap
        secondaryLabel.textColor = FlashColor.accentText
        secondaryLabel.setAccessibilityIdentifier("flash.screenruler.secondary")
        hudPill.addSubview(secondaryLabel)

        detailLabel.font = FlashFont.badge
        detailLabel.textColor = FlashColor.textSecondary
        detailLabel.setAccessibilityIdentifier("flash.screenruler.detail")
        hudPill.addSubview(detailLabel)

        addTrackingArea(
            NSTrackingArea(
                rect: .zero,
                options: [.mouseMoved, .activeAlways, .inVisibleRect],
                owner: self,
                userInfo: nil
            )
        )
        resolveColors()
        updateHUDLabels()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public func render(model: ScreenRulerModel, feedbackText: String?) {
        self.model = model
        self.feedbackText = feedbackText
        updateHUDLabels()
        needsLayout = true
        needsDisplay = true
    }

    public func releaseCallbacks() {
        onCursorMoved = nil
        onDragBegan = nil
        onDragUpdated = nil
        onDragEnded = nil
    }

    public override func resetCursorRects() {
        addCursorRect(bounds, cursor: .crosshair)
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
        needsDisplay = true
    }

    public func resolveColors() {
        let bg = ScreenRulerMetrics.hudBackground(for: self)
        let border = ScreenRulerMetrics.hudBorder(for: self)
        hintPill.layer?.backgroundColor = bg
        hintPill.layer?.borderColor = border
        hudPill.layer?.backgroundColor = bg
        hudPill.layer?.borderColor = border
    }

    public override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        onCursorMoved?(point, event.modifierFlags.contains(.shift))
    }

    public override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        onDragBegan?(point, event.modifierFlags.contains(.shift))
    }

    public override func mouseDragged(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        onDragUpdated?(point, event.modifierFlags.contains(.shift))
    }

    public override func mouseUp(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        onDragEnded?(point, event.modifierFlags.contains(.shift))
    }

    private func updateHUDLabels() {
        if let active = model.currentMeasurement {
            primaryLabel.stringValue = active.ptSummary
            secondaryLabel.stringValue = active.pxSummary
            detailLabel.stringValue = feedbackText ?? active.detailSummary
        } else {
            let xPt = Int(model.cursorPoint.x.rounded())
            let yPt = Int(model.cursorPoint.y.rounded())
            primaryLabel.stringValue = "X \(xPt) \u{00B7} Y \(yPt) pt"
            let xPx = Int((model.cursorPoint.x * model.scaleFactor).rounded())
            let yPx = Int((model.cursorPoint.y * model.scaleFactor).rounded())
            let sample = ScreenRulerMeasurement(
                start: .zero,
                end: .zero,
                scaleFactor: model.scaleFactor
            )
            secondaryLabel.stringValue = "\(xPx), \(yPx) px @\(sample.scaleLabel)"
            detailLabel.stringValue = feedbackText ?? "Drag to measure"
        }
    }

    public override func layout() {
        super.layout()
        let hintTextW = RowLayout.textWidth(hintLabel)
        let hintLineH = FlashFont.lineHeight(FlashFont.badge)
        let hintW = min(
            hintTextW + ScreenRulerMetrics.hintPillPadH * ScreenRulerMetrics.halfDivisor,
            max(bounds.width - ScreenRulerMetrics.hudEdgeMargin * ScreenRulerMetrics.halfDivisor, 0)
        )
        let hintH = ScreenRulerMetrics.hintPillHeight
        hintPill.frame = NSRect(
            x: RowLayout.centred(hintW, in: bounds.width),
            y: ScreenRulerMetrics.hintPillTopMargin,
            width: hintW,
            height: hintH
        )
        hintLabel.frame = NSRect(
            x: ScreenRulerMetrics.hintPillPadH,
            y: RowLayout.centred(hintLineH, in: hintH),
            width: max(hintW - ScreenRulerMetrics.hintPillPadH * ScreenRulerMetrics.halfDivisor, 0),
            height: hintLineH
        )

        let pW = RowLayout.textWidth(primaryLabel)
        let sW = RowLayout.textWidth(secondaryLabel)
        let dW = RowLayout.textWidth(detailLabel)
        let contentW = max(pW, max(sW, dW))
        let hudW = min(
            max(
                contentW + ScreenRulerMetrics.hudPadH * ScreenRulerMetrics.halfDivisor,
                ScreenRulerMetrics.hudMinWidth
            ),
            ScreenRulerMetrics.hudMaxWidth
        )
        let pH = FlashFont.lineHeight(FlashFont.code)
        let sH = FlashFont.lineHeight(FlashFont.keycap)
        let dH = FlashFont.lineHeight(FlashFont.badge)
        let gap = ScreenRulerMetrics.hudLineGap
        let hudH =
            ScreenRulerMetrics.hudPadV * ScreenRulerMetrics.halfDivisor
            + pH + gap + sH + gap + dH

        let anchor = model.currentMeasurement?.end ?? model.cursorPoint
        let margin = ScreenRulerMetrics.hudEdgeMargin
        let offset = ScreenRulerMetrics.hudOffset
        var hudX = anchor.x + offset
        if hudX + hudW > bounds.width - margin {
            hudX = anchor.x - offset - hudW
        }
        hudX = min(max(hudX, margin), max(bounds.width - margin - hudW, margin))

        var hudY = anchor.y + offset
        if hudY + hudH > bounds.height - margin {
            hudY = anchor.y - offset - hudH
        }
        hudY = min(max(hudY, margin), max(bounds.height - margin - hudH, margin))

        hudPill.frame = NSRect(x: hudX, y: hudY, width: hudW, height: hudH)

        let labelW = max(hudW - ScreenRulerMetrics.hudPadH * ScreenRulerMetrics.halfDivisor, 0)
        var cursorY = ScreenRulerMetrics.hudPadV
        primaryLabel.frame = NSRect(x: ScreenRulerMetrics.hudPadH, y: cursorY, width: labelW, height: pH)
        cursorY += pH + gap
        secondaryLabel.frame = NSRect(x: ScreenRulerMetrics.hudPadH, y: cursorY, width: labelW, height: sH)
        cursorY += sH + gap
        detailLabel.frame = NSRect(x: ScreenRulerMetrics.hudPadH, y: cursorY, width: labelW, height: dH)
    }

    public override func draw(_ dirtyRect: NSRect) {
        ScreenRulerMetrics.backdropScrimColor.setFill()
        bounds.fill()

        drawCrosshair(at: model.cursorPoint)

        for saved in model.savedMeasurements {
            drawMeasurement(saved, isActive: false)
        }
        if let active = model.activeMeasurement {
            drawMeasurement(active, isActive: true)
        }
    }

    private func drawCrosshair(at point: CGPoint) {
        let path = NSBezierPath()
        path.lineWidth = ScreenRulerMetrics.crosshairLineWidth
        path.setLineDash(
            ScreenRulerMetrics.dashPattern,
            count: ScreenRulerMetrics.dashPattern.count,
            phase: ScreenRulerMetrics.dashPhase
        )
        path.move(to: CGPoint(x: 0, y: point.y))
        path.line(to: CGPoint(x: bounds.width, y: point.y))
        path.move(to: CGPoint(x: point.x, y: 0))
        path.line(to: CGPoint(x: point.x, y: bounds.height))
        ScreenRulerMetrics.crosshairColor.setStroke()
        path.stroke()
    }

    private func drawMeasurement(_ measurement: ScreenRulerMeasurement, isActive: Bool) {
        let rect = measurement.rect
        if rect.width > 0 && rect.height > 0 {
            if isActive {
                ScreenRulerMetrics.selectionFillColor.setFill()
                rect.fill()
            }
            let boxPath = NSBezierPath(rect: rect)
            boxPath.lineWidth = ScreenRulerMetrics.selectionBorderWidth
            let boxStroke = isActive ? ScreenRulerMetrics.accentColor : ScreenRulerMetrics.savedLineColor
            boxStroke.setStroke()
            boxPath.stroke()

            if isActive {
                drawRulerTicks(in: rect)
            }
        }

        let span = NSBezierPath()
        span.lineWidth = ScreenRulerMetrics.measureLineWidth
        span.move(to: measurement.start)
        span.line(to: measurement.end)
        let stroke = isActive ? ScreenRulerMetrics.measureLineColor : ScreenRulerMetrics.savedLineColor
        stroke.setStroke()
        span.stroke()

        drawEndpoint(at: measurement.start, stroke: stroke)
        drawEndpoint(at: measurement.end, stroke: stroke)
    }

    private func drawRulerTicks(in rect: CGRect) {
        let step = ScreenRulerMetrics.tickStep
        let major = ScreenRulerMetrics.majorTickStep
        let ticks = NSBezierPath()
        ticks.lineWidth = ScreenRulerMetrics.selectionBorderWidth

        var offset = step
        while offset < rect.width {
            let isMajor = offset.truncatingRemainder(dividingBy: major) == 0
            let length = isMajor ? ScreenRulerMetrics.majorTickLength : ScreenRulerMetrics.minorTickLength
            let x = rect.minX + offset
            ticks.move(to: CGPoint(x: x, y: rect.minY))
            ticks.line(to: CGPoint(x: x, y: min(rect.minY + length, rect.maxY)))
            offset += step
        }

        offset = step
        while offset < rect.height {
            let isMajor = offset.truncatingRemainder(dividingBy: major) == 0
            let length = isMajor ? ScreenRulerMetrics.majorTickLength : ScreenRulerMetrics.minorTickLength
            let y = rect.minY + offset
            ticks.move(to: CGPoint(x: rect.minX, y: y))
            ticks.line(to: CGPoint(x: min(rect.minX + length, rect.maxX), y: y))
            offset += step
        }

        ScreenRulerMetrics.tickColor.setStroke()
        ticks.stroke()
    }

    private func drawEndpoint(at point: CGPoint, stroke: NSColor) {
        let radius = ScreenRulerMetrics.endpointRadius
        let diameter = radius * ScreenRulerMetrics.halfDivisor
        let dot = NSBezierPath(
            ovalIn: CGRect(
                x: point.x - radius,
                y: point.y - radius,
                width: diameter,
                height: diameter
            )
        )
        ScreenRulerMetrics.endpointFillColor.setFill()
        dot.fill()
        dot.lineWidth = ScreenRulerMetrics.measureLineWidth
        stroke.setStroke()
        dot.stroke()
    }
}

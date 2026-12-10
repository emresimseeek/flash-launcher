import AppKit
import CoreGraphics
import Foundation

/// Full-screen interactive QuickCapture canvas view displaying the frozen Retina display image,
/// darkened outside scrim, crisp selection box with 8 resize handles, live annotations (including
/// real-time pixelation previews), inline text editor, and anchored floating toolbars.
@MainActor
public final class QuickCaptureOverlayView: NSView, NSTextFieldDelegate {
    private enum DragMode {
        case none
        case selecting
        case movingSelection(lastPoint: CGPoint)
        case resizing(QuickCaptureHandle)
        case annotating
    }

    private var frozenImage: CGImage?
    private var snapshot: QuickCaptureSnapshot
    private var toolbarLayout: QuickCaptureToolbarLayout?
    private var hoveredRole: QuickCaptureToolbarHitTarget.Role?
    private var hoveredHandle: QuickCaptureHandle?
    private var blurCache: [CGRect: CGImage] = [:]
    private var dragMode: DragMode = .none
    private var trackingArea: NSTrackingArea?
    private var inlineTextField: NSTextField?
    private var inlineTextOrigin: CGPoint?

    public var onBeginSelection: (@MainActor (CGPoint) -> Void)?
    public var onUpdateSelection: (@MainActor (CGPoint) -> Void)?
    public var onEndSelection: (@MainActor () -> Void)?
    public var onMoveSelection: (@MainActor (CGPoint) -> Void)?
    public var onResizeSelection: (@MainActor (QuickCaptureHandle, CGPoint) -> Void)?
    public var onSelectTool: (@MainActor (QuickCaptureTool) -> Void)?
    public var onToggleColorPicker: (@MainActor () -> Void)?
    public var onSelectInk: (@MainActor (QuickCaptureInk) -> Void)?
    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?
    public var onBeginAnnotation: (@MainActor (CGPoint) -> Void)?
    public var onContinueAnnotation: (@MainActor (CGPoint, Bool) -> Void)?
    public var onEndAnnotation: (@MainActor () -> Void)?
    public var onCommitText: (@MainActor (String, CGPoint) -> Void)?
    public var onUndo: (@MainActor () -> Void)?
    public var onRedo: (@MainActor () -> Void)?
    public var onAction: (@MainActor (QuickCaptureActionButton) -> Void)?

    public var isEditingInlineText: Bool { inlineTextField != nil }

    public init(frame: NSRect, frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        self.frozenImage = frozenImage
        self.snapshot = snapshot
        super.init(frame: frame)
        wantsLayer = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    public override var acceptsFirstResponder: Bool { true }

    public func update(frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        if self.frozenImage !== frozenImage {
            blurCache.removeAll()
        }
        self.frozenImage = frozenImage
        self.snapshot = snapshot
        if let selection = snapshot.selection, dragModeIsNotSelecting, !snapshot.instantCopy {
            self.toolbarLayout = QuickCaptureToolbarLayout.compute(
                selection: selection,
                canvasSize: bounds.size,
                snapshot: snapshot
            )
        } else {
            self.toolbarLayout = nil
        }
        needsDisplay = true
    }

    private var dragModeIsNotSelecting: Bool {
        if case .selecting = dragMode { return false }
        return true
    }

    public override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea {
            removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseMoved, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        self.trackingArea = area
    }

    // MARK: - Inline Text Editing

    public func commitInlineTextIfNeeded() {
        guard let field = inlineTextField, let origin = inlineTextOrigin else { return }
        let text = field.stringValue
        field.removeFromSuperview()
        inlineTextField = nil
        inlineTextOrigin = nil
        window?.makeFirstResponder(self)
        onCommitText?(text, origin)
    }

    public func cancelInlineText() {
        guard let field = inlineTextField else { return }
        field.removeFromSuperview()
        inlineTextField = nil
        inlineTextOrigin = nil
        window?.makeFirstResponder(self)
    }

    private func beginInlineText(at point: CGPoint) {
        commitInlineTextIfNeeded()
        let fontSize =
            QuickCaptureMetrics.textBaseFontSize
            + (snapshot.thickness - QuickCaptureMetrics.minThickness) * QuickCaptureMetrics.textThicknessFontScale
        let fieldHeight = max(
            QuickCaptureMetrics.textEditorHeight,
            fontSize + QuickCaptureMetrics.textEditorPadY + QuickCaptureMetrics.textEditorPadY
                + QuickCaptureMetrics.badgePadY)
        let field = NSTextField(
            frame: NSRect(
                x: point.x,
                y: point.y - fieldHeight * 0.5,
                width: QuickCaptureMetrics.textEditorMinWidth,
                height: fieldHeight
            )
        )
        field.font = QuickCaptureMetrics.annotationTextFont(size: fontSize)
        field.textColor = snapshot.ink.nsColor
        field.backgroundColor = QuickCaptureMetrics.textFieldBg
        field.drawsBackground = true
        field.isBezeled = false
        field.focusRingType = .none
        field.placeholderString = "Type note…"
        field.delegate = self
        field.wantsLayer = true
        field.layer?.cornerRadius = QuickCaptureMetrics.badgeCornerRadius
        field.layer?.borderColor = QuickCaptureMetrics.toolbarBorder.cgColor
        field.layer?.borderWidth = QuickCaptureMetrics.toolbarBorderWidth
        addSubview(field)
        inlineTextField = field
        inlineTextOrigin = CGPoint(x: point.x, y: field.frame.minY)
        window?.makeFirstResponder(field)
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if commandSelector == #selector(NSResponder.insertNewline(_:)) {
            commitInlineTextIfNeeded()
            return true
        }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
            cancelInlineText()
            return true
        }
        return false
    }

    public func controlTextDidChange(_ obj: Notification) {
        guard let field = inlineTextField else { return }
        let attrs: [NSAttributedString.Key: Any] = [
            .font: field.font ?? NSFont.systemFont(ofSize: QuickCaptureMetrics.textBaseFontSize)
        ]
        let measured = (field.stringValue as NSString).size(withAttributes: attrs).width
        let targetW = max(QuickCaptureMetrics.textEditorMinWidth, measured + QuickCaptureMetrics.textEditorExtraWidth)
        let maxW = max(
            QuickCaptureMetrics.textEditorMinWidth,
            bounds.width - field.frame.minX - QuickCaptureMetrics.toolbarScreenMargin)
        var f = field.frame
        f.size.width = min(targetW, maxW)
        field.frame = f
    }

    // MARK: - Mouse & Scroll Events

    public override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let hit = toolbarLayout?.hitTest(point)
        let handle =
            (hit == nil && toolbarLayout?.contains(point) != true)
            ? snapshot.selection.flatMap { hitHandle(at: point, in: $0) }
            : nil
        if hit?.role != hoveredRole || handle != hoveredHandle {
            hoveredRole = hit?.role
            hoveredHandle = handle
            needsDisplay = true
        }
        updateCursor(at: point, toolbarHit: hit)
    }

    public override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)

        if let hit = toolbarLayout?.hitTest(point) {
            commitInlineTextIfNeeded()
            guard hit.isEnabled else { return }
            handleToolbarClick(hit.role)
            return
        }

        if let layout = toolbarLayout, layout.contains(point) {
            return
        }

        if isEditingInlineText {
            commitInlineTextIfNeeded()
            return
        }

        if let selection = snapshot.selection {
            if let handle = hitHandle(at: point, in: selection) {
                dragMode = .resizing(handle)
                return
            }
            if selection.contains(point) {
                if snapshot.tool == .text {
                    beginInlineText(at: point)
                    return
                }
                if snapshot.tool != .select {
                    dragMode = .annotating
                    onBeginAnnotation?(point)
                    return
                }
                if event.clickCount == QuickCaptureMetrics.doubleClickCount {
                    onAction?(.copy)
                    return
                }
                dragMode = .movingSelection(lastPoint: point)
                return
            }
        }

        // Clicking outside selection starts a fresh region drag.
        dragMode = .selecting
        toolbarLayout = nil
        onBeginSelection?(point)
    }

    public override func mouseDragged(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let shift = event.modifierFlags.contains(.shift)
        switch dragMode {
        case .selecting:
            onUpdateSelection?(point)
        case .movingSelection(let last):
            let delta = CGPoint(x: point.x - last.x, y: point.y - last.y)
            dragMode = .movingSelection(lastPoint: point)
            onMoveSelection?(delta)
        case .resizing(let handle):
            onResizeSelection?(handle, point)
        case .annotating:
            onContinueAnnotation?(point, shift)
        case .none:
            break
        }
    }

    public override func mouseUp(with event: NSEvent) {
        let mode = dragMode
        dragMode = .none
        switch mode {
        case .selecting:
            onEndSelection?()
        case .annotating:
            onEndAnnotation?()
        case .movingSelection, .resizing, .none:
            break
        }
    }

    public override func scrollWheel(with event: NSEvent) {
        guard abs(event.scrollingDeltaY) > 0.5 else { return }
        let delta = event.scrollingDeltaY > 0 ? QuickCaptureMetrics.thicknessStep : -QuickCaptureMetrics.thicknessStep
        onAdjustThickness?(delta)
    }

    private func handleToolbarClick(_ role: QuickCaptureToolbarHitTarget.Role) {
        switch role {
        case .tool(let tool):
            onSelectTool?(tool)
        case .toggleColorPicker:
            onToggleColorPicker?()
        case .pickInk(let ink):
            onSelectInk?(ink)
        case .undo:
            onUndo?()
        case .redo:
            onRedo?()
        case .action(let action):
            onAction?(action)
        }
    }

    private func hitHandle(at point: CGPoint, in rect: CGRect) -> QuickCaptureHandle? {
        let r = QuickCaptureMetrics.handleHitRadius
        for handle in QuickCaptureHandle.allCases {
            let pos = handle.position(in: rect)
            if hypot(point.x - pos.x, point.y - pos.y) <= r {
                return handle
            }
        }
        return nil
    }

    private func updateCursor(at point: CGPoint, toolbarHit: QuickCaptureToolbarHitTarget?) {
        if toolbarHit != nil || toolbarLayout?.contains(point) == true {
            NSCursor.arrow.set()
            return
        }
        if let selection = snapshot.selection {
            if let handle = hitHandle(at: point, in: selection) {
                switch handle {
                case .left, .right: NSCursor.resizeLeftRight.set()
                case .top, .bottom: NSCursor.resizeUpDown.set()
                case .topLeft, .bottomRight, .topRight, .bottomLeft: NSCursor.crosshair.set()
                }
                return
            }
            if selection.contains(point) {
                if snapshot.tool == .select {
                    NSCursor.openHand.set()
                } else if snapshot.tool == .text {
                    NSCursor.iBeam.set()
                } else {
                    NSCursor.crosshair.set()
                }
                return
            }
        }
        NSCursor.crosshair.set()
    }

    // MARK: - Drawing

    public override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }

        // 1. Frozen full-screen Retina image.
        if let image = frozenImage {
            ctx.draw(image, in: bounds)
        }

        // 2. Dark scrim covering everything outside the selection rectangle.
        ctx.saveGState()
        ctx.setFillColor(QuickCaptureMetrics.scrimColor.cgColor)
        if let selection = snapshot.selection, selection.width >= 1, selection.height >= 1 {
            let path = CGMutablePath()
            path.addRect(bounds)
            path.addRect(selection)
            ctx.addPath(path)
            ctx.fillPath(using: .evenOdd)
        } else {
            ctx.fill(bounds)
        }
        ctx.restoreGState()

        // 3. No selection yet → top-center subtle instruction pill.
        guard let selection = snapshot.selection, selection.width >= 1, selection.height >= 1 else {
            drawHintPill(in: ctx)
            return
        }

        // 4. Clip annotations to the selected region for 1:1 WYSIWYG accuracy.
        ctx.saveGState()
        ctx.clip(to: selection)
        let allItems = snapshot.annotations + (snapshot.activeAnnotation.map { [$0] } ?? [])

        // Render live blur/pixelation regions directly from the frozen image.
        if let fullImage = frozenImage {
            for item in allItems {
                if case .blur(let blurRect) = item.kind {
                    drawBlurPreview(blurRect, fullImage: fullImage, in: ctx)
                }
            }
        }

        for item in allItems {
            if case .blur = item.kind { continue }
            QuickCaptureRenderer.drawAnnotation(item, in: ctx)
        }
        ctx.restoreGState()

        // 5. Crisp selection border, 8 resize handles, and live dimensions badge.
        drawSelectionChrome(selection, in: ctx)

        // 6. Floating QuickCapture toolbars (hidden mid-drag while creating a fresh selection).
        if let layout = toolbarLayout {
            layout.draw(in: ctx, snapshot: snapshot, hoveredRole: hoveredRole, canvasSize: bounds.size)
        }
    }

    private func drawBlurPreview(_ blurRect: CGRect, fullImage: CGImage, in ctx: CGContext) {
        guard blurRect.width >= 2, blurRect.height >= 2 else { return }
        let roundedKey = CGRect(
            x: blurRect.minX.rounded(),
            y: blurRect.minY.rounded(),
            width: blurRect.width.rounded(),
            height: blurRect.height.rounded()
        )
        let pixelated: CGImage?
        if let cached = blurCache[roundedKey] {
            pixelated = cached
        } else if let rendered = QuickCaptureRenderer.render(
            fullImage: fullImage,
            canvasSize: bounds.size,
            selection: roundedKey,
            annotations: [
                QuickCaptureAnnotation(
                    kind: .blur(roundedKey), ink: .black, thickness: QuickCaptureMetrics.defaultThickness)
            ]
        ) {
            if blurCache.count > QuickCaptureMetrics.maxAnnotations {
                blurCache.removeAll()
            }
            blurCache[roundedKey] = rendered
            pixelated = rendered
        } else {
            pixelated = nil
        }
        guard let pixelated else { return }
        ctx.draw(pixelated, in: blurRect)
        if case .annotating = dragMode {
            ctx.saveGState()
            ctx.setStrokeColor(QuickCaptureMetrics.blurPreviewBorderColor.cgColor)
            ctx.setLineWidth(QuickCaptureMetrics.handleStrokeWidth)
            ctx.setLineDash(phase: 0, lengths: QuickCaptureMetrics.selectionBorderDash)
            ctx.stroke(blurRect)
            ctx.restoreGState()
        }
    }

    private func drawSelectionChrome(_ selection: CGRect, in ctx: CGContext) {
        ctx.saveGState()
        ctx.setStrokeColor(QuickCaptureMetrics.selectionBorderColor.cgColor)
        ctx.setLineWidth(QuickCaptureMetrics.selectionBorderWidth)
        ctx.setLineDash(phase: 0, lengths: QuickCaptureMetrics.selectionBorderDash)
        ctx.stroke(selection)
        ctx.restoreGState()

        // 8 resize handles (enlarge + accent tint on hover for tactile feedback).
        ctx.saveGState()
        ctx.setStrokeColor(QuickCaptureMetrics.handleStrokeColor.cgColor)
        ctx.setLineWidth(QuickCaptureMetrics.handleStrokeWidth)
        for handle in QuickCaptureHandle.allCases {
            let isHot = hoveredHandle == handle
            let hs = isHot ? QuickCaptureMetrics.handleHoverSize : QuickCaptureMetrics.handleSize
            let p = handle.position(in: selection)
            let r = CGRect(x: (p.x - hs * 0.5).rounded(), y: (p.y - hs * 0.5).rounded(), width: hs, height: hs)
            let path = CGPath(
                roundedRect: r,
                cornerWidth: QuickCaptureMetrics.handleCornerRadius,
                cornerHeight: QuickCaptureMetrics.handleCornerRadius,
                transform: nil
            )
            ctx.setFillColor(
                (isHot ? QuickCaptureMetrics.handleHoverFillColor : QuickCaptureMetrics.handleFillColor).cgColor)
            ctx.addPath(path)
            ctx.fillPath()
            ctx.addPath(path)
            ctx.strokePath()
        }
        ctx.restoreGState()

        // Dimensions + active tool/thickness badge above top-left of selection.
        let scale = window?.backingScaleFactor ?? 1
        let pxW = Int((selection.width * scale).rounded())
        let pxH = Int((selection.height * scale).rounded())
        let text: String
        if !dragModeIsNotSelecting {
            text = snapshot.instantCopy ? "\(pxW) × \(pxH) px  ·  Release to Copy" : "\(pxW) × \(pxH) px"
        } else if snapshot.tool == .select {
            text = "\(pxW) × \(pxH) px  ·  Double-click or ↵ Copy"
        } else {
            let pt = Int(snapshot.thickness.rounded())
            text = "\(pxW) × \(pxH) px  ·  \(snapshot.tool.title)  ·  \(pt) pt"
        }
        let font = QuickCaptureMetrics.badgeFont
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: QuickCaptureMetrics.badgeTextColor,
        ]
        let attr = NSAttributedString(string: text, attributes: attrs)
        let size = attr.size()
        let badgeW = size.width + QuickCaptureMetrics.badgePadX + QuickCaptureMetrics.badgePadX
        let badgeH = size.height + QuickCaptureMetrics.badgePadY + QuickCaptureMetrics.badgePadY
        let preferredY = selection.maxY + QuickCaptureMetrics.badgeGap
        let badgeY: CGFloat
        if preferredY + badgeH <= bounds.height - QuickCaptureMetrics.toolbarScreenMargin {
            badgeY = preferredY
        } else {
            badgeY = max(
                QuickCaptureMetrics.toolbarScreenMargin, selection.maxY - badgeH - QuickCaptureMetrics.badgeGap)
        }
        let badgeX = max(
            QuickCaptureMetrics.toolbarScreenMargin,
            min(bounds.width - QuickCaptureMetrics.toolbarScreenMargin - badgeW, selection.minX)
        )
        let badgeRect = CGRect(
            x: badgeX.rounded(), y: badgeY.rounded(), width: badgeW.rounded(), height: badgeH.rounded())
        drawPill(badgeRect, cornerRadius: QuickCaptureMetrics.badgeCornerRadius, in: ctx)

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        attr.draw(
            at: CGPoint(
                x: badgeRect.minX + QuickCaptureMetrics.badgePadX, y: badgeRect.minY + QuickCaptureMetrics.badgePadY))
        NSGraphicsContext.restoreGraphicsState()
    }

    private func drawHintPill(in ctx: CGContext) {
        let text =
            snapshot.instantCopy
            ? "Drag to select area to copy  ·  A Full Screen  ·  Esc Cancel"
            : "Drag to select area  ·  A Full Screen  ·  Esc Cancel"
        let font = QuickCaptureMetrics.hintFont
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: QuickCaptureMetrics.badgeTextColor,
        ]
        let attr = NSAttributedString(string: text, attributes: attrs)
        let size = attr.size()
        let pillW = size.width + QuickCaptureMetrics.hintPadX + QuickCaptureMetrics.hintPadX
        let pillH = size.height + QuickCaptureMetrics.hintPadY + QuickCaptureMetrics.hintPadY
        let rect = CGRect(
            x: ((bounds.width - pillW) * 0.5).rounded(),
            y: (bounds.height - QuickCaptureMetrics.hintTopInset - pillH).rounded(),
            width: pillW.rounded(),
            height: pillH.rounded()
        )
        drawPill(rect, cornerRadius: QuickCaptureMetrics.hintCornerRadius, in: ctx)

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        attr.draw(at: CGPoint(x: rect.minX + QuickCaptureMetrics.hintPadX, y: rect.minY + QuickCaptureMetrics.hintPadY))
        NSGraphicsContext.restoreGraphicsState()
    }

    private func drawPill(_ rect: CGRect, cornerRadius: CGFloat, in ctx: CGContext) {
        let path = CGPath(roundedRect: rect, cornerWidth: cornerRadius, cornerHeight: cornerRadius, transform: nil)
        ctx.saveGState()
        ctx.setFillColor(QuickCaptureMetrics.badgeBackground.cgColor)
        ctx.addPath(path)
        ctx.fillPath()
        ctx.setStrokeColor(QuickCaptureMetrics.badgeBorder.cgColor)
        ctx.setLineWidth(QuickCaptureMetrics.toolbarBorderWidth)
        ctx.addPath(path)
        ctx.strokePath()
        ctx.restoreGState()
    }
}

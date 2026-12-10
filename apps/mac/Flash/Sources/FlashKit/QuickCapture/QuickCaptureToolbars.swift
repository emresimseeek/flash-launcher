import AppKit
import CoreGraphics
import Foundation

/// Action buttons shown on the horizontal bottom toolbar anchored to the QuickCapture selection.
public enum QuickCaptureActionButton: CaseIterable, Equatable, Sendable {
    case copy
    case save
    case pin
    case ocr
    case close

    public var title: String {
        switch self {
        case .copy: return "Copy"
        case .save: return "Save"
        case .pin: return "Pin"
        case .ocr: return "OCR"
        case .close: return ""
        }
    }

    public var tooltip: String {
        switch self {
        case .copy: return "Copy to Clipboard (⌘C / Enter)"
        case .save: return "Save PNG… (⌘S)"
        case .pin: return "Pin to Screen (⌘P)"
        case .ocr: return "Copy Text via OCR (⌘O)"
        case .close: return "Cancel (Esc)"
        }
    }

    public var symbolName: String {
        switch self {
        case .copy: return "doc.on.doc"
        case .save: return "square.and.arrow.down"
        case .pin: return "pin"
        case .ocr: return "text.viewfinder"
        case .close: return "xmark"
        }
    }

    public var isPrimary: Bool { self == .copy }
}

/// Interactive button hit-targets computed for the two floating QuickCapture toolbars.
public struct QuickCaptureToolbarHitTarget: Equatable, Sendable {
    public enum Role: Equatable, Sendable {
        case tool(QuickCaptureTool)
        case toggleColorPicker
        case pickInk(QuickCaptureInk)
        case undo
        case redo
        case action(QuickCaptureActionButton)
    }

    public let rect: CGRect
    public let role: Role
    public let isEnabled: Bool
}

/// Pure layout & CoreGraphics renderer for the QuickCapture vertical tools strip,
/// horizontal actions strip, and color swatch popover.
public struct QuickCaptureToolbarLayout: Equatable, Sendable {
    public let toolsBarRect: CGRect
    public let actionsBarRect: CGRect
    public let colorPopoverRect: CGRect?
    public let targets: [QuickCaptureToolbarHitTarget]

    public func hitTest(_ point: CGPoint) -> QuickCaptureToolbarHitTarget? {
        targets.first { $0.rect.contains(point) }
    }

    public func contains(_ point: CGPoint) -> Bool {
        if toolsBarRect.contains(point) || actionsBarRect.contains(point) { return true }
        if let pop = colorPopoverRect, pop.contains(point) { return true }
        return false
    }

    /// Computes anchored QuickCapture toolbar frames relative to `selection`, automatically flipping
    /// and clamping inside `canvasSize` so controls never clip off-screen.
    public static func compute(
        selection: CGRect,
        canvasSize: CGSize,
        snapshot: QuickCaptureSnapshot
    ) -> QuickCaptureToolbarLayout {
        let pad = QuickCaptureMetrics.toolbarPadding
        let btn = QuickCaptureMetrics.toolbarButtonSize
        let gap = QuickCaptureMetrics.toolbarButtonSpacing
        let divSpace = QuickCaptureMetrics.toolbarDividerThickness + gap + gap
        let margin = QuickCaptureMetrics.toolbarScreenMargin
        let barGap = QuickCaptureMetrics.toolbarGap

        // Vertical tools strip: 7 tools + divider + color swatch + undo + redo (10 buttons + 1 divider).
        let toolsCount = QuickCaptureTool.drawingTools.count
        let utilCount = 3
        let toolsHeight =
            pad + pad
            + CGFloat(toolsCount) * btn + CGFloat(toolsCount - 1) * gap
            + divSpace
            + CGFloat(utilCount) * btn + CGFloat(utilCount - 1) * gap
        let toolsWidth = pad + pad + btn

        // Prefer right of selection; flip to left if it overflows screen right margin; else tuck inside right edge.
        let rightCandidate = selection.maxX + barGap
        let leftCandidate = selection.minX - barGap - toolsWidth
        let toolsX: CGFloat
        if rightCandidate + toolsWidth <= canvasSize.width - margin {
            toolsX = rightCandidate
        } else if leftCandidate >= margin {
            toolsX = leftCandidate
        } else {
            toolsX = max(margin, min(canvasSize.width - margin - toolsWidth, selection.maxX - toolsWidth - barGap))
        }
        let idealToolsY = selection.minY
        let toolsY = max(margin, min(canvasSize.height - margin - toolsHeight, idealToolsY))
        let toolsBarRect = CGRect(x: toolsX.rounded(), y: toolsY.rounded(), width: toolsWidth, height: toolsHeight)

        // Horizontal actions strip: Copy, Save, Pin, OCR | Close.
        let actionWidths = QuickCaptureActionButton.allCases.map { actionWidth(for: $0) }
        let totalActionButtons = actionWidths.reduce(0, +)
        let actionsWidth =
            pad + pad
            + totalActionButtons
            + CGFloat(QuickCaptureActionButton.allCases.count - 1) * gap
            + divSpace
        let actionsHeight = pad + pad + QuickCaptureMetrics.toolbarActionHeight

        // Prefer below selection aligned to right edge; flip above if near bottom; else tuck inside bottom edge.
        let belowCandidate = selection.minY - barGap - actionsHeight
        let aboveCandidate = selection.maxY + barGap
        let actionsY: CGFloat
        if belowCandidate >= margin {
            actionsY = belowCandidate
        } else if aboveCandidate + actionsHeight <= canvasSize.height - margin {
            actionsY = aboveCandidate
        } else {
            actionsY = max(margin, min(canvasSize.height - margin - actionsHeight, selection.minY + barGap))
        }
        let idealActionsX = selection.maxX - actionsWidth
        let actionsX = max(margin, min(canvasSize.width - margin - actionsWidth, idealActionsX))
        let actionsBarRect = CGRect(
            x: actionsX.rounded(),
            y: actionsY.rounded(),
            width: actionsWidth.rounded(),
            height: actionsHeight
        )

        var targets: [QuickCaptureToolbarHitTarget] = []

        // Populate vertical tools strip top-to-bottom (AppKit y decreases downward).
        var cursorY = toolsBarRect.maxY - pad - btn
        let colX = toolsBarRect.minX + pad
        for tool in QuickCaptureTool.drawingTools {
            targets.append(
                QuickCaptureToolbarHitTarget(
                    rect: CGRect(x: colX, y: cursorY, width: btn, height: btn),
                    role: .tool(tool),
                    isEnabled: true
                )
            )
            cursorY -= (btn + gap)
        }
        cursorY -= (QuickCaptureMetrics.toolbarDividerThickness + gap)
        let colorBtnRect = CGRect(x: colX, y: cursorY, width: btn, height: btn)
        targets.append(QuickCaptureToolbarHitTarget(rect: colorBtnRect, role: .toggleColorPicker, isEnabled: true))
        cursorY -= (btn + gap)
        targets.append(
            QuickCaptureToolbarHitTarget(
                rect: CGRect(x: colX, y: cursorY, width: btn, height: btn),
                role: .undo,
                isEnabled: snapshot.canUndo
            )
        )
        cursorY -= (btn + gap)
        targets.append(
            QuickCaptureToolbarHitTarget(
                rect: CGRect(x: colX, y: cursorY, width: btn, height: btn),
                role: .redo,
                isEnabled: snapshot.canRedo
            )
        )

        // Optional horizontal color popover anchored beside the color swatch button.
        var colorPopoverRect: CGRect?
        if snapshot.showColorPicker {
            let popPad = QuickCaptureMetrics.swatchPopoverPadding
            let popGap = QuickCaptureMetrics.swatchPopoverSpacing
            let swatchBtn = QuickCaptureMetrics.toolbarButtonSize
            let inkCount = QuickCaptureInk.allCases.count
            let popW = popPad + popPad + CGFloat(inkCount) * swatchBtn + CGFloat(inkCount - 1) * popGap
            let popH = popPad + popPad + swatchBtn
            let leftOfBar = toolsBarRect.minX - barGap - popW
            let rightOfBar = toolsBarRect.maxX + barGap
            let popX: CGFloat
            if leftOfBar >= margin {
                popX = leftOfBar
            } else {
                popX = min(canvasSize.width - margin - popW, rightOfBar)
            }
            let popY = max(margin, min(canvasSize.height - margin - popH, colorBtnRect.midY - popH * 0.5))
            let popRect = CGRect(x: popX.rounded(), y: popY.rounded(), width: popW, height: popH)
            colorPopoverRect = popRect
            var sx = popRect.minX + popPad
            for ink in QuickCaptureInk.allCases {
                targets.append(
                    QuickCaptureToolbarHitTarget(
                        rect: CGRect(x: sx, y: popRect.minY + popPad, width: swatchBtn, height: swatchBtn),
                        role: .pickInk(ink),
                        isEnabled: true
                    )
                )
                sx += (swatchBtn + popGap)
            }
        }

        // Populate horizontal actions strip left-to-right.
        var cursorX = actionsBarRect.minX + pad
        let rowY = actionsBarRect.minY + pad
        for (idx, action) in QuickCaptureActionButton.allCases.enumerated() {
            if action == .close {
                cursorX += (QuickCaptureMetrics.toolbarDividerThickness + gap)
            }
            let w = actionWidths[idx]
            targets.append(
                QuickCaptureToolbarHitTarget(
                    rect: CGRect(x: cursorX, y: rowY, width: w, height: QuickCaptureMetrics.toolbarActionHeight),
                    role: .action(action),
                    isEnabled: true
                )
            )
            cursorX += (w + gap)
        }

        return QuickCaptureToolbarLayout(
            toolsBarRect: toolsBarRect,
            actionsBarRect: actionsBarRect,
            colorPopoverRect: colorPopoverRect,
            targets: targets
        )
    }

    private static func actionWidth(for action: QuickCaptureActionButton) -> CGFloat {
        if action.title.isEmpty {
            return QuickCaptureMetrics.toolbarActionHeight
        }
        let font = QuickCaptureMetrics.actionLabelFont
        let textW = (action.title as NSString).size(withAttributes: [.font: font]).width.rounded(.up)
        return QuickCaptureMetrics.toolbarActionPadX + QuickCaptureMetrics.toolbarIconPointSize
            + QuickCaptureMetrics.toolbarPadding + textW + QuickCaptureMetrics.toolbarActionPadX
    }

    /// Renders both floating toolbars, the optional color swatch popover, and the active hover tooltip into `ctx`.
    public func draw(
        in ctx: CGContext,
        snapshot: QuickCaptureSnapshot,
        hoveredRole: QuickCaptureToolbarHitTarget.Role?,
        canvasSize: CGSize
    ) {
        drawBarShell(toolsBarRect, in: ctx)
        drawBarShell(actionsBarRect, in: ctx)
        if let pop = colorPopoverRect {
            drawBarShell(pop, in: ctx)
        }

        // Draw subtle dividers inside both bars.
        drawDividers(in: ctx)

        for target in targets {
            let isHovered = (hoveredRole == target.role) && target.isEnabled
            switch target.role {
            case .tool(let tool):
                let isActive = snapshot.tool == tool
                drawIconButton(
                    in: target.rect,
                    symbol: tool.symbolName,
                    isActive: isActive,
                    isHovered: isHovered,
                    isEnabled: true,
                    ctx: ctx
                )
            case .toggleColorPicker:
                drawSwatchButton(
                    in: target.rect,
                    ink: snapshot.ink,
                    isSelected: snapshot.showColorPicker,
                    isHovered: isHovered,
                    ctx: ctx
                )
            case .pickInk(let ink):
                drawSwatchButton(
                    in: target.rect,
                    ink: ink,
                    isSelected: snapshot.ink == ink,
                    isHovered: isHovered,
                    ctx: ctx
                )
            case .undo:
                drawIconButton(
                    in: target.rect,
                    symbol: "arrow.uturn.backward",
                    isActive: false,
                    isHovered: isHovered,
                    isEnabled: target.isEnabled,
                    ctx: ctx
                )
            case .redo:
                drawIconButton(
                    in: target.rect,
                    symbol: "arrow.uturn.forward",
                    isActive: false,
                    isHovered: isHovered,
                    isEnabled: target.isEnabled,
                    ctx: ctx
                )
            case .action(let action):
                drawActionButton(in: target.rect, action: action, isHovered: isHovered, ctx: ctx)
            }
        }

        if let hoveredRole,
            let hoveredTarget = targets.first(where: { $0.role == hoveredRole && $0.isEnabled }),
            let tip = tooltipText(for: hoveredRole, snapshot: snapshot)
        {
            drawTooltip(tip, for: hoveredTarget, canvasSize: canvasSize, in: ctx)
        }
    }

    private func tooltipText(for role: QuickCaptureToolbarHitTarget.Role, snapshot: QuickCaptureSnapshot) -> String? {
        switch role {
        case .tool(let tool): return tool.title
        case .toggleColorPicker:
            let pt = Int(snapshot.thickness.rounded())
            return "Color: \(snapshot.ink.title) · \(pt) pt (C / Scroll)"
        case .pickInk(let ink): return ink.title
        case .undo: return "Undo (⌘Z)"
        case .redo: return "Redo (⌘⇧Z)"
        case .action(let action): return action.tooltip
        }
    }

    private func drawTooltip(
        _ text: String,
        for target: QuickCaptureToolbarHitTarget,
        canvasSize: CGSize,
        in ctx: CGContext
    ) {
        let attrs: [NSAttributedString.Key: Any] = [
            .font: QuickCaptureMetrics.tooltipFont,
            .foregroundColor: QuickCaptureMetrics.badgeTextColor,
        ]
        let label = NSAttributedString(string: text, attributes: attrs)
        let size = label.size()
        let tipW = size.width + QuickCaptureMetrics.tooltipPadX + QuickCaptureMetrics.tooltipPadX
        let tipH = size.height + QuickCaptureMetrics.tooltipPadY + QuickCaptureMetrics.tooltipPadY
        let margin = QuickCaptureMetrics.toolbarScreenMargin
        let gap = QuickCaptureMetrics.tooltipGap

        let tipRect: CGRect
        if case .action = target.role {
            let tx = max(margin, min(canvasSize.width - margin - tipW, target.rect.midX - tipW * 0.5))
            let below = actionsBarRect.minY - gap - tipH
            let ty = below >= margin ? below : actionsBarRect.maxY + gap
            tipRect = CGRect(x: tx.rounded(), y: ty.rounded(), width: tipW.rounded(), height: tipH.rounded())
        } else {
            let rightX = toolsBarRect.maxX + gap
            let leftX = toolsBarRect.minX - gap - tipW
            let tx = (rightX + tipW <= canvasSize.width - margin) ? rightX : max(margin, leftX)
            let ty = max(margin, min(canvasSize.height - margin - tipH, target.rect.midY - tipH * 0.5))
            tipRect = CGRect(x: tx.rounded(), y: ty.rounded(), width: tipW.rounded(), height: tipH.rounded())
        }

        let r = QuickCaptureMetrics.tooltipCornerRadius
        let path = CGPath(roundedRect: tipRect, cornerWidth: r, cornerHeight: r, transform: nil)
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: QuickCaptureMetrics.toolbarShadowOffsetY),
            blur: QuickCaptureMetrics.toolbarShadowBlur,
            color: QuickCaptureMetrics.toolbarShadowColor.cgColor
        )
        ctx.setFillColor(QuickCaptureMetrics.tooltipBackground.cgColor)
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.setStrokeColor(QuickCaptureMetrics.tooltipBorder.cgColor)
        ctx.setLineWidth(QuickCaptureMetrics.toolbarBorderWidth)
        ctx.addPath(path)
        ctx.strokePath()
        ctx.restoreGState()

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        label.draw(
            at: CGPoint(
                x: tipRect.minX + QuickCaptureMetrics.tooltipPadX,
                y: tipRect.minY + QuickCaptureMetrics.tooltipPadY
            )
        )
        NSGraphicsContext.restoreGraphicsState()
    }

    private func drawBarShell(_ rect: CGRect, in ctx: CGContext) {
        let radius = QuickCaptureMetrics.toolbarCornerRadius
        let path = CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: QuickCaptureMetrics.toolbarShadowOffsetY),
            blur: QuickCaptureMetrics.toolbarShadowBlur,
            color: QuickCaptureMetrics.toolbarShadowColor.cgColor
        )
        ctx.setFillColor(QuickCaptureMetrics.toolbarBackground.cgColor)
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.setStrokeColor(QuickCaptureMetrics.toolbarBorder.cgColor)
        ctx.setLineWidth(QuickCaptureMetrics.toolbarBorderWidth)
        ctx.addPath(path)
        ctx.strokePath()
        ctx.restoreGState()
    }

    private func drawDividers(in ctx: CGContext) {
        ctx.saveGState()
        ctx.setFillColor(QuickCaptureMetrics.toolbarDividerColor.cgColor)
        let inset = QuickCaptureMetrics.toolbarDividerInset
        if let lastTool = targets.first(where: { $0.role == .tool(.blur) }),
            let colorBtn = targets.first(where: { $0.role == .toggleColorPicker })
        {
            let midY = ((lastTool.rect.minY + colorBtn.rect.maxY) * 0.5).rounded()
            ctx.fill(
                CGRect(
                    x: toolsBarRect.minX + inset,
                    y: midY,
                    width: toolsBarRect.width - inset - inset,
                    height: QuickCaptureMetrics.toolbarDividerThickness
                )
            )
        }
        if let ocr = targets.first(where: { $0.role == .action(.ocr) }),
            let close = targets.first(where: { $0.role == .action(.close) })
        {
            let midX = ((ocr.rect.maxX + close.rect.minX) * 0.5).rounded()
            ctx.fill(
                CGRect(
                    x: midX,
                    y: actionsBarRect.minY + inset,
                    width: QuickCaptureMetrics.toolbarDividerThickness,
                    height: actionsBarRect.height - inset - inset
                )
            )
        }
        ctx.restoreGState()
    }

    private func drawIconButton(
        in rect: CGRect,
        symbol: String,
        isActive: Bool,
        isHovered: Bool,
        isEnabled: Bool,
        ctx: CGContext
    ) {
        let r = QuickCaptureMetrics.toolbarButtonCornerRadius
        let path = CGPath(roundedRect: rect, cornerWidth: r, cornerHeight: r, transform: nil)
        ctx.saveGState()
        if isActive {
            ctx.setFillColor(QuickCaptureMetrics.toolbarButtonActiveBg.cgColor)
            ctx.addPath(path)
            ctx.fillPath()
            ctx.setStrokeColor(QuickCaptureMetrics.toolbarButtonActiveBorder.cgColor)
            ctx.setLineWidth(QuickCaptureMetrics.toolbarBorderWidth)
            ctx.addPath(path)
            ctx.strokePath()
        } else if isHovered {
            ctx.setFillColor(QuickCaptureMetrics.toolbarButtonHoverBg.cgColor)
            ctx.addPath(path)
            ctx.fillPath()
        }
        ctx.restoreGState()

        let tint = isEnabled ? QuickCaptureMetrics.toolbarIconColor : QuickCaptureMetrics.toolbarDisabledIconColor
        drawSymbol(symbol, centeredIn: rect, tint: tint, ctx: ctx)
    }

    private func drawSwatchButton(
        in rect: CGRect,
        ink: QuickCaptureInk,
        isSelected: Bool,
        isHovered: Bool,
        ctx: CGContext
    ) {
        let r = QuickCaptureMetrics.toolbarButtonCornerRadius
        let path = CGPath(roundedRect: rect, cornerWidth: r, cornerHeight: r, transform: nil)
        ctx.saveGState()
        if isSelected {
            ctx.setFillColor(QuickCaptureMetrics.toolbarButtonActiveBg.cgColor)
            ctx.addPath(path)
            ctx.fillPath()
        } else if isHovered {
            ctx.setFillColor(QuickCaptureMetrics.toolbarButtonHoverBg.cgColor)
            ctx.addPath(path)
            ctx.fillPath()
        }
        let dot = QuickCaptureMetrics.swatchDotSize
        let dotRect = CGRect(x: rect.midX - dot * 0.5, y: rect.midY - dot * 0.5, width: dot, height: dot)
        ctx.setFillColor(ink.nsColor.cgColor)
        ctx.fillEllipse(in: dotRect)
        ctx.setStrokeColor(QuickCaptureMetrics.selectionBorderColor.cgColor)
        ctx.setLineWidth(QuickCaptureMetrics.swatchRingWidth)
        ctx.strokeEllipse(in: dotRect)
        ctx.restoreGState()
    }

    private func drawActionButton(
        in rect: CGRect,
        action: QuickCaptureActionButton,
        isHovered: Bool,
        ctx: CGContext
    ) {
        let r = QuickCaptureMetrics.toolbarButtonCornerRadius
        let path = CGPath(roundedRect: rect, cornerWidth: r, cornerHeight: r, transform: nil)
        ctx.saveGState()
        if action.isPrimary {
            ctx.setFillColor(QuickCaptureMetrics.toolbarPrimaryBg.cgColor)
            ctx.addPath(path)
            ctx.fillPath()
        } else if isHovered {
            ctx.setFillColor(QuickCaptureMetrics.toolbarButtonHoverBg.cgColor)
            ctx.addPath(path)
            ctx.fillPath()
        }
        ctx.restoreGState()

        let tint = action.isPrimary ? QuickCaptureMetrics.toolbarPrimaryInk : QuickCaptureMetrics.toolbarIconColor
        if action.title.isEmpty {
            drawSymbol(action.symbolName, centeredIn: rect, tint: tint, ctx: ctx)
            return
        }

        let iconBox = CGRect(
            x: rect.minX + QuickCaptureMetrics.toolbarActionPadX,
            y: rect.minY,
            width: QuickCaptureMetrics.toolbarIconPointSize,
            height: rect.height
        )
        drawSymbol(action.symbolName, centeredIn: iconBox, tint: tint, ctx: ctx)

        let font = action.isPrimary ? QuickCaptureMetrics.actionPrimaryFont : QuickCaptureMetrics.actionLabelFont
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: tint,
        ]
        let label = NSAttributedString(string: action.title, attributes: attrs)
        let size = label.size()
        let textOrigin = CGPoint(
            x: iconBox.maxX + QuickCaptureMetrics.toolbarPadding,
            y: (rect.midY - size.height * 0.5).rounded()
        )
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        label.draw(at: textOrigin)
        NSGraphicsContext.restoreGraphicsState()
    }

    private func drawSymbol(_ name: String, centeredIn rect: CGRect, tint: NSColor, ctx: CGContext) {
        guard
            let base = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(QuickCaptureMetrics.toolbarSymbolConfig)
        else { return }
        let size = base.size
        let dest = CGRect(
            x: (rect.midX - size.width * 0.5).rounded(),
            y: (rect.midY - size.height * 0.5).rounded(),
            width: size.width,
            height: size.height
        )
        let tinted = NSImage(size: size, flipped: false) { bounds in
            base.draw(in: bounds)
            tint.set()
            bounds.fill(using: .sourceAtop)
            return true
        }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        tinted.draw(in: dest)
        NSGraphicsContext.restoreGraphicsState()
    }
}

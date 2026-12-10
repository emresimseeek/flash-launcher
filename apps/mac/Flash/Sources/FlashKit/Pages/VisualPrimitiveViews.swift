import AppKit
import CoreGraphics

/// CoreGraphics 240-degree precision speedometer / radial gauge (`RowVisual::Gauge`).
@MainActor
public final class PluginGaugeView: NSView {
    public private(set) var model: PluginVisualsState.Gauge?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(_ model: PluginVisualsState.Gauge) {
        self.model = model
        setAccessibilityElement(true)
        setAccessibilityRole(.levelIndicator)
        setAccessibilityLabel(model.label.isEmpty ? model.display : "\(model.label) \(model.display)")
        needsDisplay = true
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: VisualPrimitiveMetrics.gaugeWidth, height: VisualPrimitiveMetrics.gaugeHeight)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let model, bounds.width > VisualPrimitiveMetrics.gaugeStrokeWidth * 2 else { return }

        let center = CGPoint(x: bounds.midX, y: bounds.minY + VisualPrimitiveMetrics.gaugeCenterYOffset)
        let maxR = min(bounds.width / 2, bounds.height - VisualPrimitiveMetrics.gaugeCenterYOffset)
        let radius = max(maxR - VisualPrimitiveMetrics.gaugeRadiusInset, VisualPrimitiveMetrics.gaugeStrokeWidth * 2)
        let startDeg = VisualPrimitiveMetrics.gaugeStartAngleDeg
        let sweepDeg = VisualPrimitiveMetrics.gaugeSweepDeg

        // Background track arc.
        let track = NSBezierPath()
        track.lineWidth = VisualPrimitiveMetrics.gaugeStrokeWidth
        track.lineCapStyle = .round
        track.appendArc(
            withCenter: center, radius: radius, startAngle: startDeg, endAngle: startDeg - sweepDeg, clockwise: true)
        VisualPrimitiveMetrics.trackColor.setStroke()
        track.stroke()

        // Smooth luminous gradient arc + subtle outer glow.
        let activeFraction = CGFloat(model.permille) / VisualPrimitiveMetrics.permilleDenom
        let totalSegments = VisualPrimitiveMetrics.gaugeSegments
        let activeSegments = Int((CGFloat(totalSegments) * activeFraction).rounded())
        if activeSegments > 0 {
            let step = sweepDeg / CGFloat(totalSegments)
            for idx in 0..<activeSegments {
                let segStart = startDeg - CGFloat(idx) * step
                let segEnd = segStart - step
                let t = CGFloat(idx) / CGFloat(max(totalSegments - 1, 1))
                let segColor = VisualPrimitiveMetrics.rampColor(tone: model.tone, t: t)

                let glowPath = NSBezierPath()
                glowPath.lineWidth =
                    VisualPrimitiveMetrics.gaugeStrokeWidth + VisualPrimitiveMetrics.gaugeGlowExtraWidth
                glowPath.lineCapStyle = idx == 0 || idx == activeSegments - 1 ? .round : .butt
                glowPath.appendArc(
                    withCenter: center, radius: radius, startAngle: segStart, endAngle: segEnd, clockwise: true)
                VisualPrimitiveMetrics.rampGlowColor(tone: model.tone, t: t).setStroke()
                glowPath.stroke()

                let segPath = NSBezierPath()
                segPath.lineWidth = VisualPrimitiveMetrics.gaugeStrokeWidth
                segPath.lineCapStyle = idx == 0 || idx == activeSegments - 1 ? .round : .butt
                segPath.appendArc(
                    withCenter: center, radius: radius, startAngle: segStart, endAngle: segEnd, clockwise: true)
                segColor.setStroke()
                segPath.stroke()
            }
        }

        // Crisp inner tick marks + zero-collision scale labels (0, 5, 10, 50, 100, 250, 500, 750, 1000).
        if model.isSpeedMbps {
            drawSpeedScale(center: center, radius: radius, startDeg: startDeg, sweepDeg: sweepDeg)
        }

        // Sleek tapered pointer needle stopping strictly inside the label ring (zero overlap).
        let needleDeg = startDeg - CGFloat(model.angleDecideg) / VisualPrimitiveMetrics.decidegDenom
        let needleRad = needleDeg * VisualPrimitiveMetrics.degToRad
        let perpRad = needleRad + .pi / 2
        let tipRadius = max(
            radius - VisualPrimitiveMetrics.gaugeNeedleTipClearance, VisualPrimitiveMetrics.gaugeHubOuterRadius * 2)
        let tailLen = VisualPrimitiveMetrics.gaugeNeedleTailLength
        let baseHalf = VisualPrimitiveMetrics.gaugeNeedleBaseHalfWidth
        let tipHalf = VisualPrimitiveMetrics.gaugeNeedleTipHalfWidth

        let tipCenter = CGPoint(x: center.x + cos(needleRad) * tipRadius, y: center.y + sin(needleRad) * tipRadius)
        let tailCenter = CGPoint(x: center.x - cos(needleRad) * tailLen, y: center.y - sin(needleRad) * tailLen)

        let needle = NSBezierPath()
        needle.move(to: CGPoint(x: tailCenter.x + cos(perpRad) * baseHalf, y: tailCenter.y + sin(perpRad) * baseHalf))
        needle.line(to: CGPoint(x: tipCenter.x + cos(perpRad) * tipHalf, y: tipCenter.y + sin(perpRad) * tipHalf))
        needle.line(to: CGPoint(x: tipCenter.x - cos(perpRad) * tipHalf, y: tipCenter.y - sin(perpRad) * tipHalf))
        needle.line(to: CGPoint(x: tailCenter.x - cos(perpRad) * baseHalf, y: tailCenter.y - sin(perpRad) * baseHalf))
        needle.close()
        FlashColor.textPrimary.setFill()
        needle.fill()

        // Layered glowing pivot hub.
        let accentColor = VisualPrimitiveMetrics.rampColor(tone: model.tone, t: activeFraction)
        let haloR = VisualPrimitiveMetrics.gaugeHubOuterRadius
        let haloRect = NSRect(x: center.x - haloR, y: center.y - haloR, width: haloR * 2, height: haloR * 2)
        VisualPrimitiveMetrics.hubHaloColor(tone: model.tone, t: activeFraction).setFill()
        NSBezierPath(ovalIn: haloRect).fill()

        let hubR = VisualPrimitiveMetrics.gaugeHubInnerRadius
        let hubRect = NSRect(x: center.x - hubR, y: center.y - hubR, width: hubR * 2, height: hubR * 2)
        accentColor.setFill()
        NSBezierPath(ovalIn: hubRect).fill()

        drawCenterReadout(model: model, centerX: center.x)
    }

    private func drawSpeedScale(center: CGPoint, radius: CGFloat, startDeg: CGFloat, sweepDeg: CGFloat) {
        let ticks = VisualPrimitiveMetrics.gaugeSpeedTicks
        let majorCount = max(ticks.count - 1, 1)
        let subSteps = VisualPrimitiveMetrics.gaugeMinorSubdivisions
        let totalSteps = majorCount * subSteps
        let outerR = radius - VisualPrimitiveMetrics.gaugeTickOuterInset

        for step in 0...totalSteps {
            let isMajor = step % subSteps == 0
            let frac = CGFloat(step) / CGFloat(totalSteps)
            let deg = startDeg - sweepDeg * frac
            let rad = deg * VisualPrimitiveMetrics.degToRad
            let len =
                isMajor ? VisualPrimitiveMetrics.gaugeTickMajorLength : VisualPrimitiveMetrics.gaugeTickMinorLength
            let innerR = outerR - len

            let tickPath = NSBezierPath()
            tickPath.lineWidth =
                isMajor ? VisualPrimitiveMetrics.gaugeTickMajorWidth : VisualPrimitiveMetrics.gaugeTickMinorWidth
            tickPath.lineCapStyle = .round
            tickPath.move(to: CGPoint(x: center.x + cos(rad) * outerR, y: center.y + sin(rad) * outerR))
            tickPath.line(to: CGPoint(x: center.x + cos(rad) * innerR, y: center.y + sin(rad) * innerR))
            VisualPrimitiveMetrics.tickStrokeColor(isMajor: isMajor).setStroke()
            tickPath.stroke()
        }

        let labelAttrs: [NSAttributedString.Key: Any] = [
            .font: VisualPrimitiveMetrics.gaugeTickFont,
            .foregroundColor: FlashColor.textSecondary,
        ]
        let labelR = radius - VisualPrimitiveMetrics.gaugeLabelInset
        for (idx, text) in ticks.enumerated() {
            let frac = CGFloat(idx) / CGFloat(majorCount)
            let deg = startDeg - sweepDeg * frac
            let rad = deg * VisualPrimitiveMetrics.degToRad
            let str = NSAttributedString(string: text, attributes: labelAttrs)
            let size = str.size()
            str.draw(
                at: CGPoint(
                    x: center.x + cos(rad) * labelR - size.width / 2,
                    y: center.y + sin(rad) * labelR - size.height / 2
                ))
        }
    }

    private func drawCenterReadout(model: PluginVisualsState.Gauge, centerX: CGFloat) {
        let parts = model.display.split(separator: " ", maxSplits: 1).map(String.init)
        let numberText = parts.first ?? model.display
        let unitText = parts.count > 1 ? parts[1] : ""

        let numAttrs: [NSAttributedString.Key: Any] = [
            .font: VisualPrimitiveMetrics.gaugeNumberFont,
            .foregroundColor: FlashColor.textPrimary,
            .kern: VisualPrimitiveMetrics.gaugeNumberTracking,
        ]
        let numStr = NSAttributedString(string: numberText, attributes: numAttrs)
        let numSize = numStr.size()
        numStr.draw(
            at: CGPoint(
                x: centerX - numSize.width / 2,
                y: bounds.minY + VisualPrimitiveMetrics.gaugeNumberBottomY
            ))

        if !unitText.isEmpty {
            let unitAttrs: [NSAttributedString.Key: Any] = [
                .font: VisualPrimitiveMetrics.gaugeUnitFont,
                .foregroundColor: FlashColor.textSecondary,
            ]
            let unitStr = NSAttributedString(string: unitText, attributes: unitAttrs)
            let unitSize = unitStr.size()
            unitStr.draw(
                at: CGPoint(
                    x: centerX - unitSize.width / 2,
                    y: bounds.minY + VisualPrimitiveMetrics.gaugeUnitBottomY
                ))
        }

        if !model.label.isEmpty {
            let labelAttrs: [NSAttributedString.Key: Any] = [
                .font: VisualPrimitiveMetrics.gaugeLabelFont,
                .foregroundColor: FlashColor.textSecondary,
            ]
            let labelStr = NSAttributedString(string: model.label, attributes: labelAttrs)
            let labelSize = labelStr.size()
            labelStr.draw(
                at: CGPoint(
                    x: centerX - labelSize.width / 2,
                    y: bounds.minY + VisualPrimitiveMetrics.gaugeCaptionBottomY
                ))
        }
    }
}

/// Positioned capsule range bar (`RowVisual::Range`, Apple Weather 7-day forecast).
@MainActor
public final class PluginRangeBarView: NSView {
    public private(set) var model: PluginVisualsState.RangeBar?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(_ model: PluginVisualsState.RangeBar) {
        self.model = model
        setAccessibilityElement(true)
        setAccessibilityLabel("\(model.lowLabel) to \(model.highLabel)")
        needsDisplay = true
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: VisualPrimitiveMetrics.rangeRowHeight)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let model else { return }
        let labelW = VisualPrimitiveMetrics.rangeLabelWidth
        let gap = VisualPrimitiveMetrics.insetS
        let trackX = labelW + gap
        let trackW = max(bounds.width - (labelW + gap) * 2, VisualPrimitiveMetrics.rangeTrackHeight)
        let trackY = bounds.midY - VisualPrimitiveMetrics.rangeTrackHeight / 2
        let trackRect = NSRect(x: trackX, y: trackY, width: trackW, height: VisualPrimitiveMetrics.rangeTrackHeight)

        VisualPrimitiveMetrics.trackColor.setFill()
        NSBezierPath(
            roundedRect: trackRect,
            xRadius: VisualPrimitiveMetrics.rangeCornerRadius,
            yRadius: VisualPrimitiveMetrics.rangeCornerRadius
        ).fill()

        let startF = CGFloat(model.startPermille) / VisualPrimitiveMetrics.permilleDenom
        let endF = max(CGFloat(model.endPermille) / VisualPrimitiveMetrics.permilleDenom, startF)
        let fillX = trackX + trackW * startF
        let fillW = max(trackW * (endF - startF), VisualPrimitiveMetrics.rangeTrackHeight)
        let fillRect = NSRect(x: fillX, y: trackY, width: fillW, height: VisualPrimitiveMetrics.rangeTrackHeight)
        let fillPath = NSBezierPath(
            roundedRect: fillRect,
            xRadius: VisualPrimitiveMetrics.rangeCornerRadius,
            yRadius: VisualPrimitiveMetrics.rangeCornerRadius
        )
        let startColor = VisualPrimitiveMetrics.rampColor(tone: model.tone, t: startF)
        let endColor = VisualPrimitiveMetrics.rampColor(tone: model.tone, t: endF)
        if let grad = NSGradient(starting: startColor, ending: endColor) {
            grad.draw(in: fillPath, angle: 0)
        } else {
            endColor.setFill()
            fillPath.fill()
        }

        let lowAttrs: [NSAttributedString.Key: Any] = [
            .font: VisualPrimitiveMetrics.rangeLabelFont,
            .foregroundColor: FlashColor.textSecondary,
        ]
        let highAttrs: [NSAttributedString.Key: Any] = [
            .font: VisualPrimitiveMetrics.rangeLabelFont,
            .foregroundColor: FlashColor.textPrimary,
        ]
        let loStr = NSAttributedString(string: model.lowLabel, attributes: lowAttrs)
        let hiStr = NSAttributedString(string: model.highLabel, attributes: highAttrs)
        loStr.draw(at: CGPoint(x: labelW - loStr.size().width, y: bounds.midY - loStr.size().height / 2))
        hiStr.draw(at: CGPoint(x: bounds.maxX - hiStr.size().width, y: bounds.midY - hiStr.size().height / 2))
    }
}

/// 360-degree Apple Weather precision wind rose (`RowVisual::Compass`).
@MainActor
public final class PluginCompassView: NSView {
    public private(set) var model: PluginVisualsState.Compass?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(_ model: PluginVisualsState.Compass) {
        self.model = model
        setAccessibilityElement(true)
        setAccessibilityLabel("\(model.label) \(model.degrees) degrees \(model.sublabel)")
        needsDisplay = true
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: VisualPrimitiveMetrics.compassSize, height: VisualPrimitiveMetrics.compassSize)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let model else { return }

        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        let outerR = min(bounds.width, bounds.height) / 2 - VisualPrimitiveMetrics.insetXS

        // 36 crisp perimeter ticks.
        let tickCount = VisualPrimitiveMetrics.compassTickCount
        for idx in 0..<tickCount {
            let isMajor = idx % VisualPrimitiveMetrics.compassTickMajorStep == 0
            let deg =
                VisualPrimitiveMetrics.compassNorthDeg - (CGFloat(idx) / CGFloat(tickCount))
                * VisualPrimitiveMetrics.fullCircleDeg
            let rad = deg * VisualPrimitiveMetrics.degToRad
            let len = isMajor ? VisualPrimitiveMetrics.compassTickMajorLen : VisualPrimitiveMetrics.compassTickMinorLen
            let path = NSBezierPath()
            path.lineWidth =
                isMajor ? VisualPrimitiveMetrics.gaugeTickMajorWidth : VisualPrimitiveMetrics.gaugeTickMinorWidth
            path.move(to: CGPoint(x: center.x + cos(rad) * outerR, y: center.y + sin(rad) * outerR))
            path.line(to: CGPoint(x: center.x + cos(rad) * (outerR - len), y: center.y + sin(rad) * (outerR - len)))
            VisualPrimitiveMetrics.tickStrokeColor(isMajor: isMajor).setStroke()
            path.stroke()
        }

        // Cardinal letters N / E / S / W cleanly tucked inside ticks.
        let cardinals: [(String, CGFloat)] = [("N", 90), ("E", 0), ("S", -90), ("W", 180)]
        let cardAttrs: [NSAttributedString.Key: Any] = [
            .font: VisualPrimitiveMetrics.compassCardinalFont,
            .foregroundColor: FlashColor.textSecondary,
        ]
        let cardR = outerR - VisualPrimitiveMetrics.compassCardinalInset
        for (letter, deg) in cardinals {
            let rad = deg * VisualPrimitiveMetrics.degToRad
            let str = NSAttributedString(string: letter, attributes: cardAttrs)
            let size = str.size()
            str.draw(
                at: CGPoint(
                    x: center.x + cos(rad) * cardR - size.width / 2,
                    y: center.y + sin(rad) * cardR - size.height / 2
                ))
        }

        // Outer rim directional arrow pointer (zero collision with center text).
        let bearingRad =
            (VisualPrimitiveMetrics.compassNorthDeg - CGFloat(model.degrees)) * VisualPrimitiveMetrics.degToRad
        let perpRad = bearingRad + .pi / 2
        let pointerTipR = outerR - VisualPrimitiveMetrics.compassPointerInset
        let pointerBaseR = pointerTipR - VisualPrimitiveMetrics.compassPointerSize
        let halfW = VisualPrimitiveMetrics.compassPointerSize * VisualPrimitiveMetrics.halfFraction

        let tip = CGPoint(x: center.x + cos(bearingRad) * pointerTipR, y: center.y + sin(bearingRad) * pointerTipR)
        let baseCenter = CGPoint(
            x: center.x + cos(bearingRad) * pointerBaseR, y: center.y + sin(bearingRad) * pointerBaseR)
        let arrow = NSBezierPath()
        arrow.move(to: tip)
        arrow.line(to: CGPoint(x: baseCenter.x + cos(perpRad) * halfW, y: baseCenter.y + sin(perpRad) * halfW))
        arrow.line(to: CGPoint(x: baseCenter.x - cos(perpRad) * halfW, y: baseCenter.y - sin(perpRad) * halfW))
        arrow.close()
        VisualPrimitiveMetrics.rainSkyBlue.setFill()
        arrow.fill()

        // Clean centered speed + compass label inside the dial.
        let speedText = model.sublabel.isEmpty ? model.label : model.sublabel
        let speedParts = speedText.split(separator: " ", maxSplits: 1).map(String.init)
        let primaryLine = speedParts.first ?? model.label
        let secondaryLine =
            speedParts.count > 1 ? "\(speedParts[1]) · \(model.label)" : (model.sublabel.isEmpty ? "" : model.label)

        let primaryStr = NSAttributedString(
            string: primaryLine,
            attributes: [.font: VisualPrimitiveMetrics.compassSpeedFont, .foregroundColor: FlashColor.textPrimary]
        )
        let primarySize = primaryStr.size()
        primaryStr.draw(
            at: CGPoint(
                x: center.x - primarySize.width / 2,
                y: center.y - primarySize.height / 2
                    + (secondaryLine.isEmpty ? 0 : VisualPrimitiveMetrics.compassCenterOffsetY)
            ))

        if !secondaryLine.isEmpty {
            let subStr = NSAttributedString(
                string: secondaryLine,
                attributes: [
                    .font: VisualPrimitiveMetrics.compassSublabelFont,
                    .foregroundColor: FlashColor.textSecondary,
                ]
            )
            let subSize = subStr.size()
            subStr.draw(
                at: CGPoint(
                    x: center.x - subSize.width / 2,
                    y: center.y - subSize.height / 2 - VisualPrimitiveMetrics.compassCenterOffsetY
                ))
        }
    }
}

/// Semicircular UV / progress spectrum arc (`RowVisual::Arc`) with centered numeric readout.
@MainActor
public final class PluginArcGaugeView: NSView {
    public private(set) var model: PluginVisualsState.ArcGauge?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(_ model: PluginVisualsState.ArcGauge) {
        self.model = model
        setAccessibilityElement(true)
        setAccessibilityLabel(model.label)
        needsDisplay = true
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: VisualPrimitiveMetrics.arcWidth, height: VisualPrimitiveMetrics.arcHeight)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let model else { return }

        let radius =
            min(bounds.width / 2, bounds.height - VisualPrimitiveMetrics.arcCenterBottomY)
            - VisualPrimitiveMetrics.arcStrokeWidth
        let center = CGPoint(x: bounds.midX, y: bounds.minY + VisualPrimitiveMetrics.arcCenterBottomY)
        let t = CGFloat(model.permille) / VisualPrimitiveMetrics.permilleDenom
        let segments = VisualPrimitiveMetrics.arcSegments
        let step = VisualPrimitiveMetrics.arcSweepDeg / CGFloat(segments)

        // Full UV rainbow track (subtle opacity) + luminous active segment up to current value.
        for idx in 0..<segments {
            let segT = CGFloat(idx) / CGFloat(max(segments - 1, 1))
            let a0 = VisualPrimitiveMetrics.arcStartDeg - CGFloat(idx) * step
            let a1 = a0 - step
            let isLit = segT <= t
            let color = VisualPrimitiveMetrics.uvColor(t: segT)

            let seg = NSBezierPath()
            seg.lineWidth = VisualPrimitiveMetrics.arcStrokeWidth
            seg.lineCapStyle = idx == 0 || idx == segments - 1 ? .round : .butt
            seg.appendArc(withCenter: center, radius: radius, startAngle: a0, endAngle: a1, clockwise: true)
            (isLit ? color : VisualPrimitiveMetrics.uvTrackColor(t: segT)).setStroke()
            seg.stroke()
        }

        // Glowing position indicator dot with subtle contrast rim.
        let endDeg = VisualPrimitiveMetrics.arcStartDeg - VisualPrimitiveMetrics.arcSweepDeg * t
        let rad = endDeg * VisualPrimitiveMetrics.degToRad
        let dotR = VisualPrimitiveMetrics.arcDotRadius
        let dotCenter = CGPoint(x: center.x + cos(rad) * radius, y: center.y + sin(rad) * radius)
        let dotRect = NSRect(x: dotCenter.x - dotR, y: dotCenter.y - dotR, width: dotR * 2, height: dotR * 2)
        let dotPath = NSBezierPath(ovalIn: dotRect)
        FlashColor.textPrimary.setFill()
        dotPath.fill()
        dotPath.lineWidth = VisualPrimitiveMetrics.arcDotBorderWidth
        VisualPrimitiveMetrics.uvColor(t: t).setStroke()
        dotPath.stroke()

        // Centered value + category readout parsed cleanly from `model.label` (e.g. "UV 3 · Moderate").
        let (bigText, subText) = Self.parseReadout(model.label)
        if !bigText.isEmpty {
            let valStr = NSAttributedString(
                string: bigText,
                attributes: [.font: VisualPrimitiveMetrics.arcValueFont, .foregroundColor: FlashColor.textPrimary]
            )
            let valSize = valStr.size()
            valStr.draw(
                at: CGPoint(
                    x: center.x - valSize.width / 2,
                    y: bounds.minY + VisualPrimitiveMetrics.arcValueBottomY
                ))
        }
        if !subText.isEmpty {
            let catStr = NSAttributedString(
                string: subText,
                attributes: [
                    .font: VisualPrimitiveMetrics.arcCategoryFont,
                    .foregroundColor: FlashColor.textSecondary,
                ]
            )
            let catSize = catStr.size()
            catStr.draw(
                at: CGPoint(
                    x: center.x - catSize.width / 2,
                    y: bounds.minY + VisualPrimitiveMetrics.arcCategoryBottomY
                ))
        }
    }

    private static func parseReadout(_ label: String) -> (String, String) {
        let pieces = label.components(separatedBy: "·").map { $0.trimmingCharacters(in: .whitespaces) }
        if pieces.count >= 2 {
            let first = pieces[0].replacingOccurrences(of: "UV ", with: "")
            return (first, pieces[1])
        }
        return (label, "")
    }
}

/// Live WCAG 2.1 contrast preview card (`RowVisual::Contrast`).
@MainActor
public final class PluginContrastPreviewView: NSView {
    public private(set) var model: PluginVisualsState.Contrast?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = VisualPrimitiveMetrics.contrastCornerRadius
        layer?.masksToBounds = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(_ model: PluginVisualsState.Contrast) {
        self.model = model
        setAccessibilityElement(true)
        setAccessibilityLabel("Contrast \(model.formattedRatio)")
        needsDisplay = true
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: SurfaceCraftMetrics.contrastStudioHeight)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let model else { return }
        let bg = VisualPrimitiveMetrics.parseHexColor(model.backgroundHex) ?? FlashColor.bgCard
        let fg = VisualPrimitiveMetrics.parseHexColor(model.foregroundHex) ?? FlashColor.textPrimary
        bg.setFill()
        bounds.fill()

        let pad = SurfaceCraftMetrics.contrastSpecimenPad
        let aaStr = NSAttributedString(
            string: "Aa",
            attributes: [.font: SurfaceCraftMetrics.contrastSpecimenAaFont, .foregroundColor: fg]
        )
        let aaSize = aaStr.size()
        let aaY = bounds.maxY - pad - aaSize.height
        aaStr.draw(at: CGPoint(x: pad, y: aaY))

        let ratioStr = NSAttributedString(
            string: model.formattedRatio,
            attributes: [.font: SurfaceCraftMetrics.contrastSpecimenRatioFont, .foregroundColor: fg]
        )
        let ratioSize = ratioStr.size()
        ratioStr.draw(at: CGPoint(x: bounds.maxX - pad - ratioSize.width, y: bounds.maxY - pad - ratioSize.height))

        let sampleText = model.sample.isEmpty ? "The quick brown fox jumps over the lazy dog" : model.sample
        let sampleStr = NSAttributedString(
            string: sampleText,
            attributes: [.font: SurfaceCraftMetrics.contrastSpecimenBodyFont, .foregroundColor: fg]
        )
        let sampleSize = sampleStr.size()
        let sampleY = max(
            pad + SurfaceCraftMetrics.contrastPillPadV * 2 + SurfaceCraftMetrics.contrastPillReserveHeight,
            aaY - sampleSize.height - SurfaceCraftMetrics.contrastSampleGap
        )
        sampleStr.draw(at: CGPoint(x: pad, y: sampleY))

        let pills: [(String, Bool)] = [
            ("AA Normal", model.passesAANormal),
            ("AAA Normal", model.passesAAANormal),
            ("AA Large", model.passesAALarge),
            ("AAA Large", model.passesAAALarge),
        ]
        var xCursor = pad
        let pillY = pad
        for (title, pass) in pills {
            let label = NSAttributedString(
                string: (pass ? "✓ " : "✕ ") + title,
                attributes: [
                    .font: SurfaceCraftMetrics.contrastPillFont,
                    .foregroundColor: pass
                        ? SurfaceCraftMetrics.contrastPassText : SurfaceCraftMetrics.contrastFailText,
                ]
            )
            let sz = label.size()
            let rect = NSRect(
                x: xCursor,
                y: pillY,
                width: sz.width + SurfaceCraftMetrics.contrastPillPadH * 2,
                height: sz.height + SurfaceCraftMetrics.contrastPillPadV * 2
            )
            (pass ? SurfaceCraftMetrics.contrastPassBg : SurfaceCraftMetrics.contrastFailBg).setFill()
            NSBezierPath(
                roundedRect: rect,
                xRadius: SurfaceCraftMetrics.contrastPillRadius,
                yRadius: SurfaceCraftMetrics.contrastPillRadius
            ).fill()
            label.draw(
                at: CGPoint(
                    x: rect.minX + SurfaceCraftMetrics.contrastPillPadH,
                    y: rect.minY + SurfaceCraftMetrics.contrastPillPadV))
            xCursor = rect.maxX + SurfaceCraftMetrics.contrastPillGap
        }
    }
}

/// Horizontal full-bleed strip (`RowVisual::Strip`, Apple Weather hourly outlook — zero nested card cages).
@MainActor
public final class PluginStripView: NSView {
    private let stack = NSStackView()

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        stack.orientation = .horizontal
        stack.distribution = .fillEqually
        stack.alignment = .centerY
        stack.spacing = VisualPrimitiveMetrics.stripItemSpacing
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: VisualPrimitiveMetrics.stripHeight)
    }

    public func configure(_ items: [PluginVisualsState.StripItem]) {
        for view in stack.arrangedSubviews {
            stack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        for (idx, item) in items.enumerated() {
            let isNow = idx == 0 || item.label.caseInsensitiveCompare("Now") == .orderedSame
            let cell = NSView()
            cell.wantsLayer = true
            cell.layer?.cornerRadius = VisualPrimitiveMetrics.stripCornerRadius
            if isNow {
                cell.layer?.backgroundColor =
                    (dark
                    ? VisualPrimitiveMetrics.glassFillSelectedDark : VisualPrimitiveMetrics.glassFillSelectedLight)
                    .cgColor
            }
            cell.translatesAutoresizingMaskIntoConstraints = false

            let top = NSTextField(labelWithString: item.label)
            top.font = isNow ? VisualPrimitiveMetrics.stripNowLabelFont : VisualPrimitiveMetrics.stripLabelFont
            top.textColor = isNow ? FlashColor.textPrimary : FlashColor.textSecondary
            top.alignment = .center
            top.translatesAutoresizingMaskIntoConstraints = false

            let bottom = NSTextField(labelWithString: item.value)
            bottom.font = VisualPrimitiveMetrics.stripValueFont
            bottom.textColor = FlashColor.textPrimary
            bottom.alignment = .center
            bottom.translatesAutoresizingMaskIntoConstraints = false

            var tileViews: [NSView] = [top]
            if let img = VisualPrimitiveMetrics.styledSymbol(
                for: item.icon,
                pointSize: VisualPrimitiveMetrics.stripIconSize,
                fallbackTint: RichUIColors.badgeForeground(tone: item.tone, dark: dark)
            ) {
                let iconView = NSImageView(image: img)
                iconView.imageScaling = .scaleProportionallyDown
                iconView.translatesAutoresizingMaskIntoConstraints = false
                NSLayoutConstraint.activate([
                    iconView.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.stripIconSize),
                    iconView.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.stripIconSize),
                ])
                tileViews.append(iconView)
            }
            tileViews.append(bottom)

            let col = NSStackView(views: tileViews)
            col.orientation = .vertical
            col.alignment = .centerX
            col.spacing = VisualPrimitiveMetrics.insetS
            col.translatesAutoresizingMaskIntoConstraints = false
            cell.addSubview(col)

            NSLayoutConstraint.activate([
                cell.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.stripHeight),
                col.centerXAnchor.constraint(equalTo: cell.centerXAnchor),
                col.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
            ])
            stack.addArrangedSubview(cell)
        }
    }
}

/// Horizontal progress timeline (`RowVisual::Timeline`).
@MainActor
public final class PluginTimelineView: NSView {
    public private(set) var model: PluginVisualsState.Timeline?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(_ model: PluginVisualsState.Timeline) {
        self.model = model
        needsDisplay = true
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: VisualPrimitiveMetrics.timelineHeight)
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let model else { return }
        let trackRect = NSRect(
            x: 0, y: bounds.maxY - VisualPrimitiveMetrics.timelineTrackHeight - VisualPrimitiveMetrics.insetXS,
            width: bounds.width, height: VisualPrimitiveMetrics.timelineTrackHeight)
        VisualPrimitiveMetrics.trackColor.setFill()
        NSBezierPath(
            roundedRect: trackRect, xRadius: VisualPrimitiveMetrics.rangeCornerRadius,
            yRadius: VisualPrimitiveMetrics.rangeCornerRadius
        ).fill()

        let t = CGFloat(model.permille) / VisualPrimitiveMetrics.permilleDenom
        let fillRect = NSRect(
            x: 0, y: trackRect.minY, width: max(bounds.width * t, VisualPrimitiveMetrics.timelineTrackHeight),
            height: trackRect.height)
        VisualPrimitiveMetrics.rampColor(tone: model.tone, t: t).setFill()
        NSBezierPath(
            roundedRect: fillRect, xRadius: VisualPrimitiveMetrics.rangeCornerRadius,
            yRadius: VisualPrimitiveMetrics.rangeCornerRadius
        ).fill()

        let attrs: [NSAttributedString.Key: Any] = [
            .font: VisualPrimitiveMetrics.rangeLabelFont,
            .foregroundColor: FlashColor.textSecondary,
        ]
        NSAttributedString(string: model.startLabel, attributes: attrs).draw(at: CGPoint(x: 0, y: 0))
        let endStr = NSAttributedString(string: model.endLabel, attributes: attrs)
        endStr.draw(at: CGPoint(x: bounds.maxX - endStr.size().width, y: 0))
    }
}

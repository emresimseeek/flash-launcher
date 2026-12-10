import AppKit
import CoreGraphics

/// Ookla Speedtest.net 1:1 matte telemetry surface driven purely by API 1.14
/// `RowVisual::Gauge(scale: speedMbps)` + telemetry metric items.
@MainActor
public final class SpeedTestSurfaceView: NSView {
    private let downloadValue = NSTextField(labelWithString: "— —")
    private let uploadValue = NSTextField(labelWithString: "— —")
    private let pingValue = NSTextField(labelWithString: "—")
    private let jitterValue = NSTextField(labelWithString: "—")
    private let dialView = OoklaDialView()
    private let metaLabel = NSTextField(labelWithString: "")
    private let progressFill = NSView()
    private var progressFillWidth: NSLayoutConstraint?
    private var progressRatio: CGFloat = 0
    private var gaugeRowIndex: Int = 0

    public var onActivateRow: (@MainActor (Int) -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true

        let dlCol = makeHeaderColumn(
            symbol: "arrow.down.circle",
            tint: SurfaceCraftMetrics.ooklaCyan,
            title: "DOWNLOAD",
            unit: "Mbps",
            valueField: downloadValue
        )
        let ulCol = makeHeaderColumn(
            symbol: "arrow.up.circle",
            tint: SurfaceCraftMetrics.ooklaViolet,
            title: "UPLOAD",
            unit: "Mbps",
            valueField: uploadValue
        )

        let headerRow = NSStackView(views: [dlCol, ulCol])
        headerRow.orientation = .horizontal
        headerRow.alignment = .top
        headerRow.spacing = SurfaceCraftMetrics.ooklaHeaderGap
        headerRow.translatesAutoresizingMaskIntoConstraints = false

        let pingRow = makePingRow()

        dialView.translatesAutoresizingMaskIntoConstraints = false

        metaLabel.font = SurfaceCraftMetrics.ooklaMetaFont
        metaLabel.textColor = FlashColor.textSecondary
        metaLabel.alignment = .center
        metaLabel.lineBreakMode = .byTruncatingTail
        metaLabel.translatesAutoresizingMaskIntoConstraints = false

        let centerStack = NSStackView(views: [headerRow, pingRow, dialView, metaLabel])
        centerStack.orientation = .vertical
        centerStack.alignment = .centerX
        centerStack.spacing = SurfaceCraftMetrics.ooklaSectionGap
        centerStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(centerStack)

        progressFill.wantsLayer = true
        progressFill.translatesAutoresizingMaskIntoConstraints = false
        addSubview(progressFill)

        let pw = progressFill.widthAnchor.constraint(equalToConstant: 0)
        progressFillWidth = pw

        NSLayoutConstraint.activate([
            dialView.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaGaugeWidth),
            dialView.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaGaugeHeight),
            centerStack.centerXAnchor.constraint(equalTo: centerXAnchor),
            centerStack.topAnchor.constraint(equalTo: topAnchor, constant: SurfaceCraftMetrics.ooklaPadTop),
            centerStack.bottomAnchor.constraint(
                lessThanOrEqualTo: bottomAnchor, constant: -SurfaceCraftMetrics.ooklaPadBottom),
            progressFill.leadingAnchor.constraint(equalTo: leadingAnchor),
            progressFill.bottomAnchor.constraint(equalTo: bottomAnchor),
            progressFill.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaProgressLineH),
            pw,
        ])
    }

    private func makeHeaderColumn(
        symbol: String,
        tint: NSColor,
        title: String,
        unit: String,
        valueField: NSTextField
    ) -> NSStackView {
        let icon = NSImageView()
        if let img = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) {
            icon.image = img
            icon.contentTintColor = tint
        }
        icon.imageScaling = .scaleProportionallyDown
        icon.translatesAutoresizingMaskIntoConstraints = false

        let titleLbl = NSTextField(labelWithString: title)
        titleLbl.font = SurfaceCraftMetrics.ooklaHeaderLabelFont
        titleLbl.textColor = FlashColor.textPrimary

        let unitLbl = NSTextField(labelWithString: unit)
        unitLbl.font = SurfaceCraftMetrics.ooklaHeaderUnitFont
        unitLbl.textColor = FlashColor.textSecondary

        let titleLine = NSStackView(views: [icon, titleLbl, unitLbl])
        titleLine.orientation = .horizontal
        titleLine.alignment = .centerY
        titleLine.spacing = VisualPrimitiveMetrics.telemetryLabelGap

        valueField.font = SurfaceCraftMetrics.ooklaHeaderValueFont
        valueField.textColor = FlashColor.textPrimary
        valueField.alignment = .center

        let col = NSStackView(views: [titleLine, valueField])
        col.orientation = .vertical
        col.alignment = .centerX
        col.spacing = VisualPrimitiveMetrics.insetXS

        NSLayoutConstraint.activate([
            icon.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaRingIconSize),
            icon.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaRingIconSize),
        ])
        return col
    }

    private func makePingRow() -> NSStackView {
        let prefix = NSTextField(labelWithString: "Ping ms")
        prefix.font = SurfaceCraftMetrics.ooklaPingLabelFont
        prefix.textColor = FlashColor.textSecondary

        let pingIcon = makeSmallBadgeIcon("bolt.circle", tint: SurfaceCraftMetrics.ooklaAmber)
        pingValue.font = SurfaceCraftMetrics.ooklaPingValueFont
        pingValue.textColor = FlashColor.textPrimary

        let jitterIcon = makeSmallBadgeIcon("arrow.left.arrow.right.circle", tint: SurfaceCraftMetrics.ooklaCyan)
        jitterValue.font = SurfaceCraftMetrics.ooklaPingValueFont
        jitterValue.textColor = FlashColor.textPrimary

        let pingPair = NSStackView(views: [pingIcon, pingValue])
        pingPair.orientation = .horizontal
        pingPair.alignment = .centerY
        pingPair.spacing = VisualPrimitiveMetrics.insetXS

        let jitterPair = NSStackView(views: [jitterIcon, jitterValue])
        jitterPair.orientation = .horizontal
        jitterPair.alignment = .centerY
        jitterPair.spacing = VisualPrimitiveMetrics.insetXS

        let row = NSStackView(views: [prefix, pingPair, jitterPair])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = SurfaceCraftMetrics.ooklaPingGap
        return row
    }

    private func makeSmallBadgeIcon(_ symbol: String, tint: NSColor) -> NSImageView {
        let iv = NSImageView()
        if let img = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) {
            iv.image = img
            iv.contentTintColor = tint
        }
        iv.imageScaling = .scaleProportionallyDown
        iv.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            iv.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaRingIconSize),
            iv.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.ooklaRingIconSize),
        ])
        return iv
    }

    public func configure(
        items: [PluginDashboardItem],
        visuals: PluginVisualsState,
        gaugeRow: Int,
        gauge: PluginVisualsState.Gauge
    ) {
        gaugeRowIndex = gaugeRow
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = SurfaceCraftMetrics.ooklaBg(dark: dark).cgColor

        let dl = Self.stripUnit(Self.metricValue(in: items, matching: "download"))
        let ul = Self.stripUnit(Self.metricValue(in: items, matching: "upload"))
        let lat = Self.stripUnit(Self.metricValue(in: items, matching: "latency"))
        let jit = Self.stripUnit(Self.metricValue(in: items, matching: "jitter"))

        downloadValue.stringValue = dl ?? "— —"
        uploadValue.stringValue = ul ?? "— —"
        pingValue.stringValue = lat ?? "—"
        jitterValue.stringValue = jit ?? "—"

        dialView.configure(gauge)

        if let progress = visuals.progress {
            metaLabel.stringValue = progress.label
            progressRatio = CGFloat(min(progress.permille, 1000)) / VisualPrimitiveMetrics.permilleDenom
            progressFill.isHidden = false
            progressFill.layer?.backgroundColor =
                SurfaceCraftMetrics.ooklaRamp(upload: progress.tone == 5, t: progressRatio).cgColor
        } else {
            metaLabel.stringValue = gauge.label
            progressRatio = 0
            progressFill.isHidden = true
        }
        needsLayout = true
    }

    public override func layout() {
        super.layout()
        let nextW = (bounds.width * progressRatio).rounded()
        if progressFillWidth?.constant != nextW {
            progressFillWidth?.constant = nextW
        }
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        let pt = convert(event.locationInWindow, from: nil)
        let dialRect = convert(dialView.bounds, from: dialView)
        if dialRect.contains(pt) {
            onActivateRow?(gaugeRowIndex)
        }
    }

    private static func metricValue(in items: [PluginDashboardItem], matching prefix: String) -> String? {
        for item in items {
            if item.title.lowercased().hasPrefix(prefix) || item.icon.lowercased() == prefix {
                if let val = item.metric?.value, !val.isEmpty { return val }
            }
        }
        return nil
    }

    private static func stripUnit(_ raw: String?) -> String? {
        guard let raw else { return nil }
        return raw.split(separator: " ").first.map(String.init) ?? raw
    }
}

/// CoreGraphics 252-degree wide-band Ookla speedometer dial with 60fps smooth needle/arc/color tween,
/// inner radial glow, and metallic fade-out needle bar (zero center dot, zero label collision).
@MainActor
private final class OoklaDialView: NSView {
    private var model: PluginVisualsState.Gauge?
    private var hasAnimatedState = false
    private var displayedFraction: CGFloat = 0
    private var targetFraction: CGFloat = 0
    private var displayedMbps: Double = 0
    private var targetMbps: Double = 0
    private var displayedUploadBlend: CGFloat = 0
    private var targetUploadBlend: CGFloat = 0
    private var unitText: String = "Mbps"
    private var tweenTimer: Timer?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    override func viewWillMove(toSuperview newSuperview: NSView?) {
        super.viewWillMove(toSuperview: newSuperview)
        if newSuperview == nil {
            stopTween()
        }
    }

    func configure(_ model: PluginVisualsState.Gauge) {
        self.model = model
        setAccessibilityElement(true)
        setAccessibilityRole(.levelIndicator)
        setAccessibilityLabel(model.label.isEmpty ? model.display : "\(model.label) \(model.display)")

        let parts = model.display.split(separator: " ", maxSplits: 1).map(String.init)
        let parsedMbps = Double(parts.first ?? "") ?? 0
        unitText = parts.count > 1 ? parts[1] : "Mbps"

        targetFraction = CGFloat(model.permille) / VisualPrimitiveMetrics.permilleDenom
        targetMbps = parsedMbps
        targetUploadBlend = model.tone == 5 ? 1 : 0

        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if !hasAnimatedState || reduceMotion {
            hasAnimatedState = true
            displayedFraction = targetFraction
            displayedMbps = targetMbps
            displayedUploadBlend = targetUploadBlend
            stopTween()
            needsDisplay = true
            return
        }
        startTweenIfNeeded()
    }

    private func startTweenIfNeeded() {
        guard tweenTimer == nil else { return }
        let timer = Timer(timeInterval: SurfaceCraftMetrics.ooklaTweenInterval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.stepTween()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        tweenTimer = timer
    }

    private func stopTween() {
        tweenTimer?.invalidate()
        tweenTimer = nil
    }

    private func stepTween() {
        let step = SurfaceCraftMetrics.ooklaTweenStep
        let colorStep = SurfaceCraftMetrics.ooklaColorTweenStep
        displayedFraction += (targetFraction - displayedFraction) * step
        displayedMbps += (targetMbps - displayedMbps) * Double(step)
        displayedUploadBlend += (targetUploadBlend - displayedUploadBlend) * colorStep

        let eps = SurfaceCraftMetrics.ooklaTweenEpsilon
        if abs(targetFraction - displayedFraction) < eps
            && abs(targetUploadBlend - displayedUploadBlend) < eps
            && abs(targetMbps - displayedMbps) < 0.05
        {
            displayedFraction = targetFraction
            displayedMbps = targetMbps
            displayedUploadBlend = targetUploadBlend
            stopTween()
        }
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard model != nil, let ctx = NSGraphicsContext.current?.cgContext else { return }

        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let uploadBlend = displayedUploadBlend
        let center = CGPoint(x: bounds.midX, y: bounds.minY + SurfaceCraftMetrics.ooklaGaugeCenterY)
        let radius = SurfaceCraftMetrics.ooklaGaugeRadius
        let arcWidth = SurfaceCraftMetrics.ooklaArcWidth
        let startDeg = SurfaceCraftMetrics.ooklaStartDeg
        let sweepDeg = SurfaceCraftMetrics.ooklaSweepDeg
        let activeFraction = min(max(displayedFraction, 0), 1)

        // 1. Flat-capped dark slate track band.
        let track = NSBezierPath()
        track.lineWidth = arcWidth
        track.lineCapStyle = .butt
        track.appendArc(
            withCenter: center, radius: radius, startAngle: startDeg, endAngle: startDeg - sweepDeg, clockwise: true)
        SurfaceCraftMetrics.ooklaTrack(dark: dark).setStroke()
        track.stroke()

        // 2. Inner radial cyan/violet glow clipped cleanly to the active angular sector.
        if activeFraction > 0.005 {
            ctx.saveGState()
            let activeEndDeg = startDeg - sweepDeg * activeFraction
            let wedge = CGMutablePath()
            wedge.move(to: center)
            wedge.addArc(
                center: center,
                radius: radius - arcWidth * VisualPrimitiveMetrics.halfFraction,
                startAngle: startDeg * VisualPrimitiveMetrics.degToRad,
                endAngle: activeEndDeg * VisualPrimitiveMetrics.degToRad,
                clockwise: true
            )
            wedge.closeSubpath()
            ctx.addPath(wedge)
            ctx.clip()

            let innerR = radius * SurfaceCraftMetrics.ooklaGlowInnerRatio
            let outerR = radius - arcWidth * VisualPrimitiveMetrics.halfFraction
            let glowColors =
                [
                    SurfaceCraftMetrics.ooklaGlowZeroColor(uploadBlend: uploadBlend).cgColor,
                    SurfaceCraftMetrics.ooklaGlowInnerColor(uploadBlend: uploadBlend).cgColor,
                ] as CFArray
            if let gradient = CGGradient(
                colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: glowColors, locations: [0, 1])
            {
                ctx.drawRadialGradient(
                    gradient,
                    startCenter: center, startRadius: innerR,
                    endCenter: center, endRadius: outerR,
                    options: []
                )
            }
            ctx.restoreGState()
        }

        // 3. Smooth 140-segment flat-capped luminous gradient active arc (crossfades cyan <-> violet).
        let totalSegments = SurfaceCraftMetrics.ooklaSegments
        let activeSegments = Int((CGFloat(totalSegments) * activeFraction).rounded())
        if activeSegments > 0 {
            let step = sweepDeg / CGFloat(totalSegments)
            for idx in 0..<activeSegments {
                let a0 = startDeg - CGFloat(idx) * step
                let a1 = a0 - step
                let seg = NSBezierPath()
                seg.lineWidth = arcWidth
                seg.lineCapStyle = .butt
                seg.appendArc(withCenter: center, radius: radius, startAngle: a0, endAngle: a1, clockwise: true)
                SurfaceCraftMetrics.ooklaBlendedRamp(
                    uploadBlend: uploadBlend, t: CGFloat(idx) / CGFloat(max(totalSegments - 1, 1))
                ).setStroke()
                seg.stroke()
            }
        }

        // 4. Clean Ookla scale numbers (bright white for reached ticks, muted for unreached).
        let ticks = SurfaceCraftMetrics.ooklaSpeedTicks
        let lastIdx = max(ticks.count - 1, 1)
        let labelR = radius - SurfaceCraftMetrics.ooklaLabelRadiusInset
        for (idx, text) in ticks.enumerated() {
            let frac = CGFloat(idx) / CGFloat(lastIdx)
            let deg = startDeg - sweepDeg * frac
            let rad = deg * VisualPrimitiveMetrics.degToRad
            let reached = frac <= activeFraction + 0.01
            let attrs: [NSAttributedString.Key: Any] = [
                .font: SurfaceCraftMetrics.ooklaTickFont,
                .foregroundColor: reached ? FlashColor.textPrimary : SurfaceCraftMetrics.ooklaMutedTick(dark: dark),
            ]
            let str = NSAttributedString(string: text, attributes: attrs)
            let size = str.size()
            str.draw(
                at: CGPoint(
                    x: center.x + cos(rad) * labelR - size.width / 2,
                    y: center.y + sin(rad) * labelR - size.height / 2
                ))
        }

        // 5. Metallic fade-out needle bar (stops cleanly inside the number ring, ZERO center dot).
        if activeFraction > 0.002 {
            let needleDeg = startDeg - sweepDeg * activeFraction
            let needleRad = needleDeg * VisualPrimitiveMetrics.degToRad
            let perpRad = needleRad + .pi / 2
            let r0 = SurfaceCraftMetrics.ooklaNeedleInnerRadius
            let r1 = radius - SurfaceCraftMetrics.ooklaNeedleOuterInset
            let hw0 = SurfaceCraftMetrics.ooklaNeedleInnerHalfW
            let hw1 = SurfaceCraftMetrics.ooklaNeedleOuterHalfW

            let p0 = CGPoint(x: center.x + cos(needleRad) * r0, y: center.y + sin(needleRad) * r0)
            let p1 = CGPoint(x: center.x + cos(needleRad) * r1, y: center.y + sin(needleRad) * r1)

            ctx.saveGState()
            let bar = CGMutablePath()
            bar.move(to: CGPoint(x: p0.x + cos(perpRad) * hw0, y: p0.y + sin(perpRad) * hw0))
            bar.addLine(to: CGPoint(x: p1.x + cos(perpRad) * hw1, y: p1.y + sin(perpRad) * hw1))
            bar.addLine(to: CGPoint(x: p1.x - cos(perpRad) * hw1, y: p1.y - sin(perpRad) * hw1))
            bar.addLine(to: CGPoint(x: p0.x - cos(perpRad) * hw0, y: p0.y - sin(perpRad) * hw0))
            bar.closeSubpath()
            ctx.addPath(bar)
            ctx.clip()

            let needleColors =
                [
                    SurfaceCraftMetrics.ooklaNeedleBaseClear.cgColor,
                    SurfaceCraftMetrics.ooklaNeedleTip(dark: dark).cgColor,
                ] as CFArray
            if let grad = CGGradient(
                colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: needleColors, locations: [0, 1])
            {
                ctx.drawLinearGradient(grad, start: p0, end: p1, options: [])
            }
            ctx.restoreGState()
        }

        // 6. Clean, collision-free light numeric readout + `(↓/↑) Mbps` caption in lower opening.
        let numberText =
            displayedMbps >= 1 ? String(format: "%.1f", displayedMbps) : String(format: "%.0f", displayedMbps)

        let numStr = NSAttributedString(
            string: numberText,
            attributes: [.font: SurfaceCraftMetrics.ooklaBigValueFont, .foregroundColor: FlashColor.textPrimary]
        )
        let numSize = numStr.size()
        numStr.draw(
            at: CGPoint(
                x: center.x - numSize.width / 2,
                y: bounds.minY + SurfaceCraftMetrics.ooklaValueBottomY
            ))

        let unitPrefix = uploadBlend >= 0.5 ? "↑ " : "↓ "
        let unitAttr = NSMutableAttributedString(
            string: unitPrefix,
            attributes: [
                .font: SurfaceCraftMetrics.ooklaBigUnitFont,
                .foregroundColor: SurfaceCraftMetrics.ooklaBlendedAccent(uploadBlend: uploadBlend),
            ]
        )
        unitAttr.append(
            NSAttributedString(
                string: unitText,
                attributes: [
                    .font: SurfaceCraftMetrics.ooklaBigUnitFont,
                    .foregroundColor: FlashColor.textSecondary,
                ]
            ))
        let unitSize = unitAttr.size()
        unitAttr.draw(
            at: CGPoint(
                x: center.x - unitSize.width / 2,
                y: bounds.minY + SurfaceCraftMetrics.ooklaUnitBottomY
            ))
    }
}

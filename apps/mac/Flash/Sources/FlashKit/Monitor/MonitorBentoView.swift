import AppKit

/// Stitch 4-column Bento card strip with live graphs (green CPU sparkline, sapphire RAM donut,
/// sapphire Network sparkline, green Battery / Disk progress bar) above System Monitor rows.
@MainActor
public final class MonitorBentoView: NSView {
    private let cpuCard = BentoCardView(title: "CPU", identifier: "flash.monitor.card.cpu", style: .sparkline)
    private let ramCard = BentoCardView(title: "RAM", identifier: "flash.monitor.card.ram", style: .inlineGauge)
    private let netCard = BentoCardView(title: "NETWORK", identifier: "flash.monitor.card.network", style: .dualRate)
    private let powerCard = BentoCardView(title: "BATTERY", identifier: "flash.monitor.card.power", style: .progress)

    private let cpuGraph = SparklineGraphView(palette: .granted)
    private let ramGraph = DonutGaugeView()
    private let netGraph = SparklineGraphView(palette: .sapphire)
    private let powerBar = ProgressBarView()

    private var cpuHistory: [Double] = []
    private var netHistory: [Double] = []

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setAccessibilityIdentifier("flash.monitor.bento")
        cpuCard.attachGraph(cpuGraph)
        ramCard.attachGraph(ramGraph)
        netCard.attachGraph(netGraph)
        powerCard.attachGraph(powerBar)
        for card in [cpuCard, ramCard, netCard, powerCard] {
            addSubview(card)
        }
        clear()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public override func layout() {
        super.layout()
        let pad = PanelMetrics.listSidePadding
        let gap = StitchMonitorMetrics.cardGap
        let usableWidth = max(.zero, bounds.width - pad * StitchMonitorMetrics.halfDivisor)
        let cardCount = StitchMonitorMetrics.cardCount
        let cardWidth = max(
            .zero,
            ((usableWidth - gap * CGFloat(cardCount - 1)) / CGFloat(cardCount)).rounded(.down)
        )
        let cardHeight = max(.zero, bounds.height - PanelMetrics.bentoBottomGap)
        let cards = [cpuCard, ramCard, netCard, powerCard]
        for (idx, card) in cards.enumerated() {
            let x = pad + CGFloat(idx) * (cardWidth + gap)
            card.frame = NSRect(x: x, y: PanelMetrics.bentoBottomGap, width: cardWidth, height: cardHeight)
        }
    }

    /// Updates all four live cards from the latest `MonitorBentoSnapshot`.
    public func update(_ snapshot: MonitorBentoSnapshot) {
        if let pct = snapshot.cpuPercent {
            let rounded = Int(pct.rounded())
            cpuCard.setContent(value: "\(rounded)%", headerMeta: "\(snapshot.cpuCores) cores", footer: "")
            cpuHistory.append(pct / StitchMonitorMetrics.percentScale)
            if cpuHistory.count > StitchMonitorMetrics.maxHistory { cpuHistory.removeFirst() }
            cpuGraph.update(samples: cpuHistory)
        } else {
            cpuCard.setContent(value: "\u{2014}", headerMeta: "\(snapshot.cpuCores) cores", footer: "Measuring\u{2026}")
        }

        let memRatio =
            snapshot.memoryTotalBytes > 0
            ? min(1.0, Double(snapshot.memoryUsedBytes) / Double(snapshot.memoryTotalBytes)) : .zero
        let memPct = Self.percent(of: memRatio)
        let memHeader = Self.memoryRatioText(used: snapshot.memoryUsedBytes, total: snapshot.memoryTotalBytes)
        ramCard.setContent(value: "\(memPct)%", headerMeta: memHeader, footer: "Memory used")
        ramGraph.update(fraction: memRatio)

        if let rx = snapshot.netRxBytesPerSec, let tx = snapshot.netTxBytesPerSec {
            let total = rx + tx
            netHistory.append(total)
            if netHistory.count > StitchMonitorMetrics.maxHistory { netHistory.removeFirst() }
            let peak = max(netHistory.max() ?? 1, StitchMonitorMetrics.netFloorBytesPerSec)
            let normalized = netHistory.map { min(1.0, $0 / peak) }
            netCard.setContent(
                value: "\u{2193} \(Self.shortRate(rx))",
                headerMeta: "live",
                footer: "\u{2191} \(Self.shortRate(tx))"
            )
            netGraph.update(samples: normalized)
        } else {
            netCard.setContent(value: "\u{2193} 0 KB/s", headerMeta: "live", footer: "\u{2191} 0 KB/s")
        }

        if snapshot.hasBattery {
            let state = snapshot.batteryCharging ? "Charging" : (snapshot.batteryOnPower ? "On AC" : "On battery")
            powerCard.setTitle("BATTERY")
            powerCard.setContent(
                value: "\(snapshot.batteryPercent)%",
                headerMeta: state,
                footer: snapshot.batteryCharging ? "Connected to power" : "Battery power",
                highlightMeta: snapshot.batteryCharging
            )
            powerBar.update(fraction: Double(snapshot.batteryPercent) / StitchMonitorMetrics.percentScale)
        } else if snapshot.hasDisk, snapshot.diskTotalBytes > 0 {
            let used = snapshot.diskTotalBytes - min(snapshot.diskTotalBytes, snapshot.diskAvailableBytes)
            let diskRatio = Double(used) / Double(snapshot.diskTotalBytes)
            let pct = Self.percent(of: diskRatio)
            powerCard.setTitle("DISK")
            powerCard.setContent(value: "\(pct)%", headerMeta: "Used", footer: snapshot.diskName)
            powerBar.update(fraction: diskRatio)
        }
    }

    /// Resets history buffers when leaving the System Monitor scope.
    public func clear() {
        cpuHistory.removeAll(keepingCapacity: false)
        netHistory.removeAll(keepingCapacity: false)
        cpuCard.setContent(value: "\u{2014}", headerMeta: "", footer: "Measuring\u{2026}")
        ramCard.setContent(value: "\u{2014}", headerMeta: "", footer: "")
        netCard.setContent(value: "\u{2014}", headerMeta: "", footer: "")
        powerCard.setContent(value: "\u{2014}", headerMeta: "", footer: "")
        cpuGraph.update(samples: [])
        ramGraph.update(fraction: .zero)
        netGraph.update(samples: [])
        powerBar.update(fraction: .zero)
    }

    private static func percent(of ratio: Double) -> Int {
        Int((ratio * StitchMonitorMetrics.percentScale).rounded())
    }

    private static func memoryRatioText(used: UInt64, total: UInt64) -> String {
        guard total > 0 else { return "" }
        let usedGB = Double(used) / StitchMonitorMetrics.bytesPerGiB
        let totalGB = Double(total) / StitchMonitorMetrics.bytesPerGiB
        return String(format: "%.1f / %.0f GB", usedGB, totalGB)
    }

    private static func shortRate(_ bytesPerSec: Double) -> String {
        if bytesPerSec >= StitchMonitorMetrics.bytesPerGB {
            return String(format: "%.1f GB/s", bytesPerSec / StitchMonitorMetrics.bytesPerGB)
        } else if bytesPerSec >= StitchMonitorMetrics.bytesPerMB {
            return String(format: "%.1f MB/s", bytesPerSec / StitchMonitorMetrics.bytesPerMB)
        } else {
            return "\(Int((bytesPerSec / StitchMonitorMetrics.bytesPerKB).rounded())) KB/s"
        }
    }
}

@MainActor
private final class BentoCardView: NSView {
    enum Style {
        case sparkline
        case inlineGauge
        case dualRate
        case progress
    }

    private let style: Style
    private let titleLabel = NSTextField(labelWithString: "")
    private let metaLabel = NSTextField(labelWithString: "")
    private let valueLabel = NSTextField(labelWithString: "")
    private let detailLabel = NSTextField(labelWithString: "")
    private var graphView: NSView?
    private var highlightMeta = false

    init(title: String, identifier: String, style: Style) {
        self.style = style
        super.init(frame: .zero)
        wantsLayer = true
        setAccessibilityIdentifier(identifier)

        titleLabel.stringValue = title
        titleLabel.font = FlashFont.stitchMonitorEyebrow
        titleLabel.textColor = FlashColor.textSecondary
        titleLabel.lineBreakMode = .byTruncatingTail

        metaLabel.font = FlashFont.stitchMonitorBadgeMono
        metaLabel.textColor = FlashColor.textSecondary
        metaLabel.alignment = .right
        metaLabel.lineBreakMode = .byTruncatingTail

        valueLabel.font = style == .dualRate ? FlashFont.stitchMonitorRateMono : FlashFont.stitchMonitorValueMono
        valueLabel.textColor = FlashColor.textPrimary
        valueLabel.lineBreakMode = .byTruncatingTail

        detailLabel.font = style == .dualRate ? FlashFont.stitchMonitorBadgeMono : FlashFont.stitchMonitorEyebrow
        detailLabel.textColor = FlashColor.textSecondary
        detailLabel.lineBreakMode = .byTruncatingTail

        for label in [titleLabel, metaLabel, valueLabel, detailLabel] {
            addSubview(label)
        }
        applyTheme()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    func attachGraph(_ view: NSView) {
        graphView = view
        addSubview(view)
    }

    func setTitle(_ title: String) {
        titleLabel.stringValue = title
    }

    func setContent(value: String, headerMeta: String, footer: String, highlightMeta: Bool = false) {
        valueLabel.stringValue = value
        metaLabel.stringValue = headerMeta
        detailLabel.stringValue = footer
        self.highlightMeta = highlightMeta
        metaLabel.textColor = highlightMeta ? FlashColor.stitchGrantedNSColor(for: self) : FlashColor.textSecondary
        needsLayout = true
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyTheme()
    }

    private func applyTheme() {
        layer?.cornerRadius = StitchMonitorMetrics.cardRadius
        layer?.backgroundColor = FlashColor.stitchCardFill(for: self)
        layer?.borderWidth = PanelMetrics.dividerWidth
        layer?.borderColor = FlashColor.stitchCardBorder(for: self)
        metaLabel.textColor = highlightMeta ? FlashColor.stitchGrantedNSColor(for: self) : FlashColor.textSecondary
    }

    override func layout() {
        super.layout()
        let pad = StitchMonitorMetrics.cardPad
        let gap = StitchMonitorMetrics.innerGap
        let w = max(.zero, bounds.width - pad * StitchMonitorMetrics.halfDivisor)
        let titleSize = titleLabel.fittingSize
        let headerH = max(titleSize.height, metaLabel.fittingSize.height)
        let topY = bounds.height - pad - headerH

        let titleW = min(w, titleSize.width + gap)
        titleLabel.frame = NSRect(x: pad, y: topY, width: titleW, height: headerH)
        let metaW = max(.zero, w - titleW)
        metaLabel.frame = NSRect(x: pad + titleW, y: topY, width: metaW, height: headerH)

        let valueH = valueLabel.fittingSize.height
        let detailH = detailLabel.stringValue.isEmpty ? .zero : detailLabel.fittingSize.height

        switch style {
        case .inlineGauge:
            let gaugeSide = min(StitchMonitorMetrics.donutSize, max(.zero, topY - pad - detailH - gap))
            let rowH = max(valueH, gaugeSide)
            let rowY = topY - gap - rowH
            let valueW = max(.zero, w - gaugeSide - gap)
            valueLabel.frame = NSRect(
                x: pad,
                y: rowY + (rowH - valueH) / StitchMonitorMetrics.halfDivisor,
                width: valueW,
                height: valueH
            )
            graphView?.frame = NSRect(
                x: pad + w - gaugeSide,
                y: rowY + (rowH - gaugeSide) / StitchMonitorMetrics.halfDivisor,
                width: gaugeSide,
                height: gaugeSide
            )
            detailLabel.frame = NSRect(x: pad, y: pad, width: w, height: detailH)

        case .dualRate:
            let valueY = topY - gap - valueH
            valueLabel.frame = NSRect(x: pad, y: valueY, width: w, height: valueH)
            let detailY = valueY - detailH
            detailLabel.frame = NSRect(x: pad, y: detailY, width: w, height: detailH)
            if let graphView {
                let graphH = max(.zero, detailY - gap - pad)
                graphView.frame = NSRect(x: pad, y: pad, width: w, height: graphH)
            }

        case .sparkline, .progress:
            let valueY = topY - gap - valueH
            valueLabel.frame = NSRect(x: pad, y: valueY, width: w, height: valueH)
            detailLabel.frame = NSRect(x: pad, y: pad, width: w, height: detailH)
            if let graphView {
                let graphBottom = detailH > .zero ? (pad + detailH + gap) : pad
                let graphTop = valueY - gap
                let graphH = max(.zero, graphTop - graphBottom)
                graphView.frame = NSRect(x: pad, y: graphBottom, width: w, height: graphH)
            }
        }
    }
}

@MainActor
private final class SparklineGraphView: NSView {
    enum Palette {
        case granted
        case sapphire
    }

    private let palette: Palette
    private var samples: [Double] = []

    init(palette: Palette) {
        self.palette = palette
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    func update(samples: [Double]) {
        self.samples = samples
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard samples.count >= StitchMonitorMetrics.minSparklineSamples,
            bounds.width > .zero, bounds.height > .zero
        else { return }
        let strokeWidth =
            palette == .granted ? StitchMonitorMetrics.sparkStrokeWidth : StitchMonitorMetrics.netStrokeWidth
        let path = NSBezierPath()
        let fill = NSBezierPath()
        let step = bounds.width / CGFloat(samples.count - 1)
        for (idx, val) in samples.enumerated() {
            let x = CGFloat(idx) * step
            let y = CGFloat(min(1, max(.zero, val))) * max(.zero, bounds.height - strokeWidth)
            let pt = NSPoint(x: x, y: y)
            if idx == 0 {
                path.move(to: pt)
                fill.move(to: NSPoint(x: x, y: .zero))
                fill.line(to: pt)
            } else {
                path.line(to: pt)
                fill.line(to: pt)
            }
        }
        fill.line(to: NSPoint(x: bounds.width, y: .zero))
        fill.close()

        let fillColor =
            palette == .granted
            ? FlashColor.stitchGrantedAreaNSColor(for: self)
            : FlashColor.stitchSapphireAreaNSColor(for: self)
        let strokeColor =
            palette == .granted
            ? FlashColor.stitchGrantedNSColor(for: self)
            : FlashColor.stitchSapphireGraphNSColor(for: self)

        fillColor.setFill()
        fill.fill()

        strokeColor.setStroke()
        path.lineWidth = strokeWidth
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        path.stroke()
    }
}

@MainActor
private final class DonutGaugeView: NSView {
    private var fraction: Double = .zero

    func update(fraction: Double) {
        self.fraction = min(1, max(.zero, fraction))
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        let side = min(bounds.width, bounds.height)
        let strokeWidth = StitchMonitorMetrics.donutStrokeWidth
        guard side > strokeWidth else { return }
        let center = NSPoint(x: bounds.midX, y: bounds.midY)
        let radius = (side - strokeWidth) / StitchMonitorMetrics.halfDivisor

        let bg = NSBezierPath()
        bg.appendArc(
            withCenter: center, radius: radius, startAngle: .zero, endAngle: FlashColor.gaugeFullCircleDegrees
        )
        bg.lineWidth = strokeWidth
        FlashColor.stitchDonutTrackNSColor(for: self).setStroke()
        bg.stroke()

        let fg = NSBezierPath()
        let startAngle = FlashColor.gaugeStartDegrees
        let endAngle = startAngle - CGFloat(fraction) * FlashColor.gaugeFullCircleDegrees
        fg.appendArc(withCenter: center, radius: radius, startAngle: startAngle, endAngle: endAngle, clockwise: true)
        fg.lineWidth = strokeWidth
        fg.lineCapStyle = .round
        FlashColor.stitchSapphireGraphNSColor(for: self).setStroke()
        fg.stroke()
    }
}

@MainActor
private final class ProgressBarView: NSView {
    private var fraction: Double = .zero

    func update(fraction: Double) {
        self.fraction = min(1, max(.zero, fraction))
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard bounds.width > .zero, bounds.height > .zero else { return }
        let barH = min(bounds.height, StitchMonitorMetrics.progressHeight)
        let y = (bounds.height - barH) / StitchMonitorMetrics.halfDivisor
        let track = NSRect(x: .zero, y: y, width: bounds.width, height: barH)
        let radius = barH / StitchMonitorMetrics.halfDivisor
        FlashColor.stitchTrackNSColor(for: self).setFill()
        NSBezierPath(roundedRect: track, xRadius: radius, yRadius: radius).fill()
        let fillW = bounds.width * CGFloat(fraction)
        if fillW > .zero {
            let bar = NSRect(x: .zero, y: y, width: fillW, height: barH)
            FlashColor.stitchGrantedNSColor(for: self).setFill()
            NSBezierPath(roundedRect: bar, xRadius: radius, yRadius: radius).fill()
        }
    }
}

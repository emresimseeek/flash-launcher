import AppKit
import FlashCore

/// Live host-ticked API 1.14 `countdown` visual primitive (`LayoutRecordKind.countdown`).
/// Ticks once per second while mounted in a window with zero plugin RPCs.
@MainActor
public final class PluginCountdownView: NSView {
    private let titleLabel = NSTextField(labelWithString: "")
    private let statusPill = NSTextField(labelWithString: "")
    private let digitsLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private var progressFillWidth: NSLayoutConstraint?

    private var countdown: PluginVisualsState.Countdown?
    private var progressRatio: CGFloat = 0
    private var tickTimer: Timer?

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
        setAccessibilityIdentifier("flash.visual.countdown")

        titleLabel.font = SurfaceCraftMetrics.countdownTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        statusPill.font = SurfaceCraftMetrics.countdownPillFont
        statusPill.alignment = .center
        statusPill.wantsLayer = true
        statusPill.layer?.cornerRadius = SurfaceCraftMetrics.countdownBadgeRadius
        statusPill.translatesAutoresizingMaskIntoConstraints = false

        digitsLabel.font = SurfaceCraftMetrics.countdownDigitFont
        digitsLabel.textColor = FlashColor.textPrimary
        digitsLabel.alignment = .right
        digitsLabel.translatesAutoresizingMaskIntoConstraints = false
        digitsLabel.setAccessibilityIdentifier("flash.visual.countdown.digits")

        subtitleLabel.font = SurfaceCraftMetrics.countdownSubFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = SurfaceCraftMetrics.countdownBarRadius
        progressTrack.layer?.masksToBounds = true
        progressTrack.translatesAutoresizingMaskIntoConstraints = false

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = SurfaceCraftMetrics.countdownBarRadius
        progressFill.translatesAutoresizingMaskIntoConstraints = false
        progressTrack.addSubview(progressFill)

        let titleRow = NSStackView(views: [titleLabel, statusPill])
        titleRow.orientation = .horizontal
        titleRow.alignment = .centerY
        titleRow.spacing = SurfaceCraftMetrics.countdownHeaderGap
        titleRow.translatesAutoresizingMaskIntoConstraints = false

        let leftStack = NSStackView(views: [titleRow, subtitleLabel])
        leftStack.orientation = .vertical
        leftStack.alignment = .leading
        leftStack.spacing = DashboardMetrics.smallGap
        leftStack.translatesAutoresizingMaskIntoConstraints = false
        leftStack.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let topRow = NSStackView(views: [leftStack, digitsLabel])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.distribution = .fill
        topRow.spacing = DashboardMetrics.cardPad
        topRow.translatesAutoresizingMaskIntoConstraints = false
        digitsLabel.setContentHuggingPriority(.required, for: .horizontal)

        let rootStack = NSStackView(views: [topRow, progressTrack])
        rootStack.orientation = .vertical
        rootStack.alignment = .leading
        rootStack.spacing = SurfaceCraftMetrics.countdownStackGap
        rootStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rootStack)

        let fillW = progressFill.widthAnchor.constraint(equalToConstant: 0)
        progressFillWidth = fillW
        NSLayoutConstraint.activate([
            rootStack.leadingAnchor.constraint(equalTo: leadingAnchor),
            rootStack.trailingAnchor.constraint(equalTo: trailingAnchor),
            rootStack.topAnchor.constraint(equalTo: topAnchor),
            rootStack.bottomAnchor.constraint(equalTo: bottomAnchor),
            topRow.widthAnchor.constraint(equalTo: rootStack.widthAnchor),
            progressTrack.widthAnchor.constraint(equalTo: rootStack.widthAnchor),
            progressTrack.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.countdownBarHeight),
            progressFill.leadingAnchor.constraint(equalTo: progressTrack.leadingAnchor),
            progressFill.topAnchor.constraint(equalTo: progressTrack.topAnchor),
            progressFill.bottomAnchor.constraint(equalTo: progressTrack.bottomAnchor),
            fillW,
        ])
    }

    public func configure(
        _ countdown: PluginVisualsState.Countdown,
        title: String,
        subtitle: String
    ) {
        self.countdown = countdown
        titleLabel.stringValue = countdown.label.isEmpty ? title : countdown.label
        subtitleLabel.stringValue = subtitle
        subtitleLabel.isHidden = subtitle.isEmpty
        updateTick()
        startTimerIfMounted()
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil {
            updateTick()
            startTimerIfMounted()
        } else {
            stopTimer()
        }
    }

    public override func layout() {
        super.layout()
        let nextW = (progressTrack.bounds.width * progressRatio).rounded()
        if progressFillWidth?.constant != nextW {
            progressFillWidth?.constant = nextW
        }
    }

    private func startTimerIfMounted() {
        stopTimer()
        guard window != nil, countdown != nil else { return }
        tickTimer = Timer.scheduledTimer(
            withTimeInterval: SurfaceCraftMetrics.countdownTickInterval,
            repeats: true
        ) { [weak self] _ in
            Task { @MainActor in
                self?.updateTick()
            }
        }
    }

    private func stopTimer() {
        tickTimer?.invalidate()
        tickTimer = nil
    }

    public func updateTick(nowEpochMs: Int64? = nil) {
        guard let countdown else { return }
        let now = nowEpochMs ?? Int64(Date().timeIntervalSince1970 * Double(VisualPrimitiveMetrics.msPerSecond))
        let remainingText = countdown.formattedRemaining(nowEpochMs: now)
        digitsLabel.stringValue = remainingText

        let remainingMs = max(0, countdown.targetEpochMs - now)
        let isFinished = remainingMs == 0
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let toneColor = RichUIColors.badgeForeground(tone: countdown.tone, dark: dark)

        digitsLabel.textColor = isFinished ? FlashColor.textSecondary : FlashColor.textPrimary
        statusPill.stringValue = isFinished ? "  DONE  " : "  LIVE  "
        statusPill.textColor = isFinished ? FlashColor.textSecondary : toneColor
        statusPill.layer?.backgroundColor =
            isFinished
            ? SurfaceCraftMetrics.gridTabActive(dark: dark).cgColor
            : SurfaceCraftMetrics.countdownPillFill(tone: countdown.tone, dark: dark).cgColor

        if countdown.totalSecs > 0 {
            let totalMs = Double(countdown.totalSecs) * Double(VisualPrimitiveMetrics.msPerSecond)
            let elapsed = max(0, min(totalMs, totalMs - Double(remainingMs)))
            progressRatio = CGFloat(elapsed / max(1, totalMs))
            progressTrack.isHidden = false
            progressTrack.layer?.backgroundColor = DashboardMetrics.progressTrackColor(dark: dark).cgColor
            progressFill.layer?.backgroundColor = toneColor.cgColor
            needsLayout = true
        } else {
            progressRatio = 0
            progressTrack.isHidden = true
        }
    }
}

/// Reusable horizontal pill tab strip shared by `PluginDashboardView` for `filter: { style: "tabs" }`.
@MainActor
public final class PluginFilterTabBarView: NSView {
    private let stack = NSStackView()
    private let divider = NSView()
    private var options: [PluginRichUIState.FilterOption] = []

    public var onSelect: (@MainActor (String) -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityIdentifier("flash.dashboard.filterTabs")

        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = SurfaceCraftMetrics.gridTabGap
        stack.translatesAutoresizingMaskIntoConstraints = false

        divider.wantsLayer = true
        divider.translatesAutoresizingMaskIntoConstraints = false

        addSubview(stack)
        addSubview(divider)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.gridTabBarHeight),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: DashboardMetrics.inset),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -DashboardMetrics.inset),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
            divider.leadingAnchor.constraint(equalTo: leadingAnchor),
            divider.trailingAnchor.constraint(equalTo: trailingAnchor),
            divider.bottomAnchor.constraint(equalTo: bottomAnchor),
            divider.heightAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),
        ])
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(options: [PluginRichUIState.FilterOption]) {
        self.options = options
        for sub in stack.arrangedSubviews {
            stack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        divider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        for (idx, opt) in options.enumerated() {
            let btn = NSButton(title: "  \(opt.title)  ", target: self, action: #selector(tabClicked(_:)))
            btn.tag = idx
            btn.isBordered = false
            btn.wantsLayer = true
            btn.layer?.cornerRadius = SurfaceCraftMetrics.gridTabRadius
            btn.font = SurfaceCraftMetrics.gridTabFont
            btn.contentTintColor = opt.selected ? FlashColor.textPrimary : FlashColor.textSecondary
            btn.layer?.backgroundColor =
                opt.selected
                ? SurfaceCraftMetrics.gridTabActive(dark: dark).cgColor
                : VisualPrimitiveMetrics.clearColor.cgColor
            btn.refusesFirstResponder = true
            stack.addArrangedSubview(btn)
        }
    }

    @objc private func tabClicked(_ sender: NSButton) {
        guard options.indices.contains(sender.tag) else { return }
        onSelect?(options[sender.tag].value)
    }

    /// Keyboard-first Tab / Shift+Tab cycling across filter tabs.
    @discardableResult
    public func cycleSelection(delta: Int) -> Bool {
        guard options.count > 1 else { return false }
        let current = options.firstIndex(where: \.selected) ?? 0
        let count = options.count
        let next = (current + delta % count + count) % count
        onSelect?(options[next].value)
        return true
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        configure(options: options)
    }
}

/// Tactile KPI metric card used inside `PluginDashboardView` (with icon, large tabular value,
/// wrapping descriptive subtitle, optional progress bar, and optional sparkline).
@MainActor
final class PluginMetricCardView: NSView {
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let valueLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private var progressFillWidth: NSLayoutConstraint?
    private let sparklineView = PluginSparklineView()
    private var currentRowIndex: Int = 0
    private var progressRatio: CGFloat?

    var onClick: (@MainActor (Int) -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        layer?.cornerRadius = DashboardMetrics.cardRadius
        layer?.borderWidth = DashboardMetrics.normalBorderWidth

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = DashboardMetrics.cardTitleFont
        titleLabel.textColor = FlashColor.textSecondary
        titleLabel.lineBreakMode = .byTruncatingTail

        valueLabel.font = DashboardMetrics.kpiValueFont
        valueLabel.textColor = FlashColor.textPrimary
        valueLabel.lineBreakMode = .byTruncatingTail

        subtitleLabel.font = DashboardMetrics.cardSubtitleFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.lineBreakMode = .byWordWrapping
        subtitleLabel.maximumNumberOfLines = DashboardMetrics.secondarySubtitleLines

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = DashboardMetrics.progressRadius
        progressTrack.layer?.masksToBounds = true
        progressTrack.translatesAutoresizingMaskIntoConstraints = false

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = DashboardMetrics.progressRadius
        progressFill.translatesAutoresizingMaskIntoConstraints = false
        progressTrack.addSubview(progressFill)

        sparklineView.translatesAutoresizingMaskIntoConstraints = false

        let titleRow = NSStackView(views: [iconView, titleLabel])
        titleRow.orientation = .horizontal
        titleRow.alignment = .centerY
        titleRow.spacing = DashboardMetrics.smallGap
        titleRow.translatesAutoresizingMaskIntoConstraints = false

        let stack = NSStackView(views: [titleRow, valueLabel, subtitleLabel, progressTrack, sparklineView])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = DashboardMetrics.smallGap
        stack.translatesAutoresizingMaskIntoConstraints = false

        addSubview(stack)
        let pad = DashboardMetrics.cardPad
        let fillW = progressFill.widthAnchor.constraint(equalToConstant: 0)
        progressFillWidth = fillW
        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),
            iconView.heightAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),

            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            stack.topAnchor.constraint(equalTo: topAnchor, constant: pad),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: bottomAnchor, constant: -pad),

            subtitleLabel.widthAnchor.constraint(equalTo: stack.widthAnchor),
            progressTrack.widthAnchor.constraint(equalTo: stack.widthAnchor),
            progressTrack.heightAnchor.constraint(equalToConstant: DashboardMetrics.progressHeight),
            progressFill.leadingAnchor.constraint(equalTo: progressTrack.leadingAnchor),
            progressFill.topAnchor.constraint(equalTo: progressTrack.topAnchor),
            progressFill.bottomAnchor.constraint(equalTo: progressTrack.bottomAnchor),
            fillW,

            sparklineView.widthAnchor.constraint(equalTo: stack.widthAnchor),
            sparklineView.heightAnchor.constraint(equalToConstant: DashboardMetrics.sparklineHeight),
        ])
    }

    private var usesGlassSurface = false

    func configure(item: PluginDashboardItem, selected: Bool, useGlassSurface: Bool? = nil) {
        currentRowIndex = item.rowIndex
        if let useGlassSurface { usesGlassSurface = useGlassSurface }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        titleLabel.stringValue = PluginHeroBannerView.displayTitle(for: item)
        subtitleLabel.stringValue = item.subtitle
        subtitleLabel.isHidden = item.subtitle.isEmpty

        let accentTone = item.metric?.tone ?? item.badges.first?.tone ?? 0
        let accentColor =
            usesGlassSurface
            ? VisualPrimitiveMetrics.telemetryAccentColor(icon: item.icon, tone: accentTone, dark: dark)
            : RichUIColors.badgeForeground(tone: accentTone, dark: dark)

        if let symbol = RichUISymbols.symbolName(for: item.icon) {
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            iconView.contentTintColor = accentTone == 0 ? FlashColor.textSecondary : accentColor
            iconView.isHidden = false
        } else {
            iconView.image = nil
            iconView.isHidden = true
        }

        if let metric = item.metric {
            valueLabel.stringValue = metric.value
            valueLabel.textColor = accentColor
            if let permille = metric.progressPermille {
                progressRatio = CGFloat(min(permille, 1000)) / 1000.0
                progressTrack.isHidden = false
                progressTrack.layer?.backgroundColor = DashboardMetrics.progressTrackColor(dark: dark).cgColor
                progressFill.layer?.backgroundColor = accentColor.cgColor
            } else {
                progressRatio = nil
                progressTrack.isHidden = true
            }
        } else {
            valueLabel.stringValue = item.accessory
            valueLabel.textColor = FlashColor.textPrimary
            progressRatio = nil
            progressTrack.isHidden = true
        }

        if let spark = item.sparkline, !spark.values.isEmpty {
            sparklineView.configure(values: spark.values, tone: spark.tone)
            sparklineView.isHidden = false
        } else {
            sparklineView.isHidden = true
        }

        if usesGlassSurface {
            layer?.cornerRadius = VisualPrimitiveMetrics.glassRadius
            layer?.backgroundColor = VisualPrimitiveMetrics.glassFill(dark: dark, selected: selected).cgColor
            layer?.borderColor = VisualPrimitiveMetrics.glassBorder(dark: dark, selected: selected).cgColor
            layer?.borderWidth =
                selected ? VisualPrimitiveMetrics.glassSelectedBorderWidth : VisualPrimitiveMetrics.glassBorderWidth
            layer?.shadowColor = nil
            layer?.shadowOpacity = .zero
            layer?.shadowRadius = .zero
        } else {
            layer?.backgroundColor =
                selected ? FlashColor.stitchPillCGColor(for: self) : FlashColor.stitchCardFill(for: self)
            layer?.borderColor =
                selected ? FlashColor.stitchGridSelectedRim(for: self) : FlashColor.stitchCardBorder(for: self)
            layer?.borderWidth =
                selected ? DashboardMetrics.selectedBorderWidth : DashboardMetrics.normalBorderWidth
            layer?.shadowColor = selected ? FlashColor.stitchGridSapphireHalo(for: self) : nil
            layer?.shadowOpacity = selected ? StitchPagesMetrics.gridHaloOpacity : .zero
            layer?.shadowRadius = selected ? StitchPagesMetrics.gridHaloRadius : .zero
        }
        layer?.shadowOffset = .zero
        needsLayout = true
    }

    override func layout() {
        super.layout()
        if let ratio = progressRatio {
            let nextW = (progressTrack.bounds.width * ratio).rounded()
            if progressFillWidth?.constant != nextW {
                progressFillWidth?.constant = nextW
            }
        }
    }

    override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }
}

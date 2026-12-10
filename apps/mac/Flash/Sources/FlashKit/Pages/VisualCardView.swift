import AppKit

/// Translucent glass card hosting one API 1.14 visual primitive (`Gauge`, `Compass`,
/// `ArcGauge`, `Strip`, `Contrast`, or `Timeline`). Full-width `Gauge` uses `borderless: true`
/// so the instrument floats cleanly on the atmospheric canvas without a boxy cage.
@MainActor
public final class PluginVisualCardView: NSView {
    private let headerRow = NSStackView()
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let bodyContainer = NSView()
    private var currentRowIndex: Int = 0
    private var isBorderless = false

    public var onClick: (@MainActor (Int) -> Void)?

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
        layer?.cornerRadius = VisualPrimitiveMetrics.glassRadius
        layer?.borderWidth = VisualPrimitiveMetrics.glassBorderWidth

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = DashboardMetrics.cardTitleFont
        titleLabel.textColor = FlashColor.textSecondary
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        subtitleLabel.font = DashboardMetrics.cardSubtitleFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.alignment = .right
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.spacing = DashboardMetrics.smallGap
        headerRow.translatesAutoresizingMaskIntoConstraints = false
        headerRow.addArrangedSubview(iconView)
        headerRow.addArrangedSubview(titleLabel)
        headerRow.addArrangedSubview(subtitleLabel)

        bodyContainer.translatesAutoresizingMaskIntoConstraints = false

        let stack = NSStackView(views: [headerRow, bodyContainer])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = DashboardMetrics.elementGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)

        let pad = DashboardMetrics.cardPad
        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),
            iconView.heightAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            stack.topAnchor.constraint(equalTo: topAnchor, constant: pad),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -pad),
            headerRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            bodyContainer.widthAnchor.constraint(equalTo: stack.widthAnchor),
        ])
    }

    public func configure(
        item: PluginDashboardItem,
        visual: NSView,
        centered: Bool,
        showHeader: Bool,
        borderless: Bool = false,
        selected: Bool
    ) {
        currentRowIndex = item.rowIndex
        isBorderless = borderless
        titleLabel.stringValue = item.title
        subtitleLabel.stringValue = item.subtitle
        subtitleLabel.isHidden = item.subtitle.isEmpty
        headerRow.isHidden = !showHeader

        if let img = VisualPrimitiveMetrics.styledSymbol(
            for: item.icon,
            pointSize: VisualPrimitiveMetrics.telemetryIconSize,
            fallbackTint: FlashColor.textSecondary
        ) {
            iconView.image = img
            iconView.isHidden = false
        } else {
            iconView.image = nil
            iconView.isHidden = true
        }

        for sub in bodyContainer.subviews {
            sub.removeFromSuperview()
        }
        visual.translatesAutoresizingMaskIntoConstraints = false
        bodyContainer.addSubview(visual)

        if centered {
            NSLayoutConstraint.activate([
                visual.centerXAnchor.constraint(equalTo: bodyContainer.centerXAnchor),
                visual.topAnchor.constraint(equalTo: bodyContainer.topAnchor),
                visual.bottomAnchor.constraint(equalTo: bodyContainer.bottomAnchor),
            ])
        } else {
            NSLayoutConstraint.activate([
                visual.leadingAnchor.constraint(equalTo: bodyContainer.leadingAnchor),
                visual.trailingAnchor.constraint(equalTo: bodyContainer.trailingAnchor),
                visual.topAnchor.constraint(equalTo: bodyContainer.topAnchor),
                visual.bottomAnchor.constraint(equalTo: bodyContainer.bottomAnchor),
            ])
        }

        applySelection(selected: selected)
    }

    public func applySelection(selected: Bool) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        if isBorderless {
            layer?.backgroundColor = VisualPrimitiveMetrics.clearColor.cgColor
            layer?.borderColor = VisualPrimitiveMetrics.clearColor.cgColor
            layer?.borderWidth = 0
            return
        }
        layer?.backgroundColor = VisualPrimitiveMetrics.glassFill(dark: dark, selected: selected).cgColor
        layer?.borderColor = VisualPrimitiveMetrics.glassBorder(dark: dark, selected: selected).cgColor
        layer?.borderWidth =
            selected ? VisualPrimitiveMetrics.glassSelectedBorderWidth : VisualPrimitiveMetrics.glassBorderWidth
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }
}

/// Borderless Apple Weather-style atmospheric Hero header sitting directly on the sky gradient.
@MainActor
public final class PluginAtmosphericHeroView: NSView {
    private let cityLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let iconView = NSImageView()
    private let valueLabel = NSTextField(labelWithString: "")
    private var currentRowIndex: Int = 0

    public var onClick: (@MainActor (Int) -> Void)?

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
        layer?.cornerRadius = VisualPrimitiveMetrics.glassRadius
        setAccessibilityIdentifier("flash.plugin.heroBanner")

        cityLabel.font = VisualPrimitiveMetrics.atmosphericHeroCityFont
        cityLabel.textColor = FlashColor.textPrimary
        cityLabel.lineBreakMode = .byTruncatingTail
        cityLabel.translatesAutoresizingMaskIntoConstraints = false

        subtitleLabel.font = VisualPrimitiveMetrics.atmosphericHeroSubFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false

        valueLabel.font = VisualPrimitiveMetrics.atmosphericHeroTempFont
        valueLabel.textColor = FlashColor.textPrimary
        valueLabel.alignment = .right
        valueLabel.translatesAutoresizingMaskIntoConstraints = false

        let leftStack = NSStackView(views: [cityLabel, subtitleLabel])
        leftStack.orientation = .vertical
        leftStack.alignment = .leading
        leftStack.spacing = DashboardMetrics.smallGap
        leftStack.translatesAutoresizingMaskIntoConstraints = false

        let rightStack = NSStackView(views: [iconView, valueLabel])
        rightStack.orientation = .horizontal
        rightStack.alignment = .centerY
        rightStack.spacing = DashboardMetrics.gridGap
        rightStack.translatesAutoresizingMaskIntoConstraints = false

        let row = NSStackView(views: [leftStack, rightStack])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.distribution = .fill
        row.spacing = DashboardMetrics.cardPad
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)

        leftStack.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        rightStack.setContentHuggingPriority(.required, for: .horizontal)

        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.atmosphericHeroIconSize),
            iconView.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.atmosphericHeroIconSize),
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: VisualPrimitiveMetrics.atmosphericHeroPadH),
            row.trailingAnchor.constraint(
                equalTo: trailingAnchor, constant: -VisualPrimitiveMetrics.atmosphericHeroPadH),
            row.topAnchor.constraint(equalTo: topAnchor, constant: VisualPrimitiveMetrics.atmosphericHeroPadV),
            row.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -VisualPrimitiveMetrics.atmosphericHeroPadV),
        ])
    }

    public func configure(item: PluginDashboardItem, selected: Bool) {
        currentRowIndex = item.rowIndex
        cityLabel.stringValue = item.title
        subtitleLabel.stringValue = item.subtitle
        subtitleLabel.isHidden = item.subtitle.isEmpty
        valueLabel.stringValue = item.metric?.value ?? ""

        if let img = VisualPrimitiveMetrics.styledSymbol(
            for: item.icon,
            pointSize: VisualPrimitiveMetrics.atmosphericHeroIconSize,
            fallbackTint: FlashColor.textPrimary
        ) {
            iconView.image = img
            iconView.isHidden = false
        } else {
            iconView.image = nil
            iconView.isHidden = true
        }
        applySelection(selected: selected)
    }

    public func applySelection(selected: Bool) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor =
            selected
            ? VisualPrimitiveMetrics.glassFill(dark: dark, selected: true).cgColor
            : VisualPrimitiveMetrics.clearColor.cgColor
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }
}

/// One cell inside `PluginTelemetryStripView` (Download / Upload / Ping / Jitter).
@MainActor
public final class PluginTelemetryCellView: NSView {
    private let iconView = NSImageView()
    private let labelField = NSTextField(labelWithString: "")
    private let valueField = NSTextField(labelWithString: "")
    private var currentRowIndex: Int = 0

    public var onClick: (@MainActor (Int) -> Void)?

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
        layer?.cornerRadius = VisualPrimitiveMetrics.stripCornerRadius

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false

        labelField.font = VisualPrimitiveMetrics.telemetryLabelFont
        labelField.textColor = FlashColor.textSecondary
        labelField.lineBreakMode = .byTruncatingTail
        labelField.translatesAutoresizingMaskIntoConstraints = false

        valueField.font = VisualPrimitiveMetrics.telemetryValueFont
        valueField.textColor = FlashColor.textPrimary
        valueField.lineBreakMode = .byTruncatingTail
        valueField.translatesAutoresizingMaskIntoConstraints = false

        let topRow = NSStackView(views: [iconView, labelField])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.spacing = VisualPrimitiveMetrics.telemetryLabelGap
        topRow.translatesAutoresizingMaskIntoConstraints = false

        let stack = NSStackView(views: [topRow, valueField])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = VisualPrimitiveMetrics.telemetryValueGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)

        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.telemetryIconSize),
            iconView.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.telemetryIconSize),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: VisualPrimitiveMetrics.telemetryCellPadH),
            stack.trailingAnchor.constraint(
                equalTo: trailingAnchor, constant: -VisualPrimitiveMetrics.telemetryCellPadH),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    public func configure(item: PluginDashboardItem, selected: Bool) {
        currentRowIndex = item.rowIndex
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let cleanTitle = Self.cleanLabel(from: item.title)
        labelField.stringValue = cleanTitle
        valueField.stringValue = item.metric?.value ?? item.title

        let tone = item.metric?.tone ?? 0
        let accent = VisualPrimitiveMetrics.telemetryAccentColor(icon: item.icon, tone: tone, dark: dark)
        valueField.textColor =
            (item.icon == "download" || item.icon == "upload") ? accent : FlashColor.textPrimary

        if let img = VisualPrimitiveMetrics.styledSymbol(
            for: item.icon,
            pointSize: VisualPrimitiveMetrics.telemetryIconSize,
            fallbackTint: FlashColor.textSecondary
        ) {
            iconView.image = img
            iconView.isHidden = false
        } else {
            iconView.image = nil
            iconView.isHidden = true
        }
        applySelection(selected: selected)
    }

    public func applySelection(selected: Bool) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor =
            selected
            ? VisualPrimitiveMetrics.glassFill(dark: dark, selected: true).cgColor
            : VisualPrimitiveMetrics.clearColor.cgColor
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }

    private static func cleanLabel(from title: String) -> String {
        if let idx = title.firstIndex(of: ":") {
            let prefix = title[..<idx].trimmingCharacters(in: .whitespaces)
            if !prefix.isEmpty { return prefix }
        }
        return title
    }
}

/// Unified single translucent bar displaying compact KPI telemetry cells separated by 1px vertical hairlines.
@MainActor
public final class PluginTelemetryStripView: NSView {
    private let rowStack = NSStackView()

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = VisualPrimitiveMetrics.glassRadius
        layer?.borderWidth = VisualPrimitiveMetrics.glassBorderWidth

        rowStack.orientation = .horizontal
        rowStack.alignment = .centerY
        rowStack.distribution = .fill
        rowStack.spacing = 0
        rowStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rowStack)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.telemetryStripHeight),
            rowStack.leadingAnchor.constraint(equalTo: leadingAnchor),
            rowStack.trailingAnchor.constraint(equalTo: trailingAnchor),
            rowStack.topAnchor.constraint(equalTo: topAnchor),
            rowStack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(
        items: [PluginDashboardItem],
        selectedRow: Int?,
        onClick: @escaping @MainActor (Int) -> Void
    ) -> [Int: NSView] {
        for view in rowStack.arrangedSubviews {
            rowStack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = VisualPrimitiveMetrics.glassFill(dark: dark, selected: false).cgColor
        layer?.borderColor = VisualPrimitiveMetrics.glassBorder(dark: dark, selected: false).cgColor

        var map: [Int: NSView] = [:]
        var firstCell: NSView?
        for (idx, item) in items.enumerated() {
            if idx > 0 {
                let divider = NSView()
                divider.wantsLayer = true
                divider.layer?.backgroundColor = VisualPrimitiveMetrics.glassHairline(dark: dark).cgColor
                divider.translatesAutoresizingMaskIntoConstraints = false
                rowStack.addArrangedSubview(divider)
                NSLayoutConstraint.activate([
                    divider.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.hairlineThickness),
                    divider.heightAnchor.constraint(
                        equalTo: rowStack.heightAnchor, constant: -VisualPrimitiveMetrics.telemetryCellPadV * 2),
                ])
            }
            let cell = PluginTelemetryCellView()
            cell.translatesAutoresizingMaskIntoConstraints = false
            cell.configure(item: item, selected: item.rowIndex == selectedRow)
            cell.onClick = onClick
            rowStack.addArrangedSubview(cell)
            cell.heightAnchor.constraint(equalTo: rowStack.heightAnchor).isActive = true
            if let anchor = firstCell {
                cell.widthAnchor.constraint(equalTo: anchor.widthAnchor).isActive = true
            } else {
                firstCell = cell
            }
            map[item.rowIndex] = cell
        }
        return map
    }
}

/// Apple Weather-style forecast row inside `PluginRangeGroupCardView` (borderless; group card provides glass & dividers).
@MainActor
public final class PluginRangeRowCardView: NSView {
    private let dayLabel = NSTextField(labelWithString: "")
    private let iconView = NSImageView()
    private let precipLabel = NSTextField(labelWithString: "")
    private let rangeBar = PluginRangeBarView()
    private var currentRowIndex: Int = 0

    public var onClick: (@MainActor (Int) -> Void)?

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
        layer?.cornerRadius = DashboardMetrics.secondaryRowRadius

        dayLabel.font = VisualPrimitiveMetrics.rangeDayFont
        dayLabel.textColor = FlashColor.textPrimary
        dayLabel.lineBreakMode = .byTruncatingTail
        dayLabel.translatesAutoresizingMaskIntoConstraints = false

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false

        precipLabel.font = VisualPrimitiveMetrics.rangePrecipFont
        precipLabel.textColor = VisualPrimitiveMetrics.rainSkyBlue
        precipLabel.alignment = .right
        precipLabel.translatesAutoresizingMaskIntoConstraints = false

        rangeBar.translatesAutoresizingMaskIntoConstraints = false

        let row = NSStackView(views: [dayLabel, iconView, precipLabel, rangeBar])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = DashboardMetrics.gridGap
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)

        NSLayoutConstraint.activate([
            dayLabel.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.rangeDayColumnWidth),
            iconView.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.rangeIconSize),
            iconView.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.rangeIconSize),
            precipLabel.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.rangePrecipWidth),
            rangeBar.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.rangeRowHeight),
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: VisualPrimitiveMetrics.rangeCardRowInsetH),
            row.trailingAnchor.constraint(
                equalTo: trailingAnchor, constant: -VisualPrimitiveMetrics.rangeCardRowInsetH),
            row.topAnchor.constraint(equalTo: topAnchor, constant: VisualPrimitiveMetrics.rangeCardRowInsetV),
            row.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -VisualPrimitiveMetrics.rangeCardRowInsetV),
        ])
    }

    public func configure(item: PluginDashboardItem, range: PluginVisualsState.RangeBar, selected: Bool) {
        currentRowIndex = item.rowIndex
        dayLabel.stringValue = item.title
        precipLabel.stringValue = item.accessory
        precipLabel.textColor = VisualPrimitiveMetrics.rainSkyBlue

        iconView.image = VisualPrimitiveMetrics.styledSymbol(
            for: item.icon,
            pointSize: VisualPrimitiveMetrics.rangeIconSize,
            fallbackTint: VisualPrimitiveMetrics.sunGold
        )

        rangeBar.configure(range)
        applySelection(selected: selected)
    }

    public func applySelection(selected: Bool) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor =
            selected
            ? VisualPrimitiveMetrics.glassFill(dark: dark, selected: true).cgColor
            : VisualPrimitiveMetrics.clearColor.cgColor
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }
}

/// Unified single translucent container grouping all 7-day forecast rows separated by 1px horizontal hairlines.
@MainActor
public final class PluginRangeGroupCardView: NSView {
    private let stack = NSStackView()

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = VisualPrimitiveMetrics.glassRadius
        layer?.borderWidth = VisualPrimitiveMetrics.glassBorderWidth

        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 0
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)

        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor, constant: VisualPrimitiveMetrics.insetXS),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -VisualPrimitiveMetrics.insetXS),
        ])
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(
        items: [PluginDashboardItem],
        visuals: PluginVisualsState,
        selectedRow: Int?,
        onClick: @escaping @MainActor (Int) -> Void
    ) -> [Int: NSView] {
        for view in stack.arrangedSubviews {
            stack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = VisualPrimitiveMetrics.glassFill(dark: dark, selected: false).cgColor
        layer?.borderColor = VisualPrimitiveMetrics.glassBorder(dark: dark, selected: false).cgColor

        var map: [Int: NSView] = [:]
        for (idx, item) in items.enumerated() {
            guard let range = visuals.rangesByRow[item.rowIndex] else { continue }
            if idx > 0 {
                let divider = NSView()
                divider.wantsLayer = true
                divider.layer?.backgroundColor = VisualPrimitiveMetrics.glassHairline(dark: dark).cgColor
                divider.translatesAutoresizingMaskIntoConstraints = false
                stack.addArrangedSubview(divider)
                NSLayoutConstraint.activate([
                    divider.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.hairlineThickness),
                    divider.widthAnchor.constraint(
                        equalTo: stack.widthAnchor, constant: -VisualPrimitiveMetrics.rangeCardRowInsetH * 2),
                ])
            }
            let rowView = PluginRangeRowCardView()
            rowView.translatesAutoresizingMaskIntoConstraints = false
            rowView.configure(item: item, range: range, selected: item.rowIndex == selectedRow)
            rowView.onClick = onClick
            stack.addArrangedSubview(rowView)
            rowView.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
            map[item.rowIndex] = rowView
        }
        return map
    }
}

/// Compact block-level live progress header bar (`BlockProgress`, e.g. speed-test phase bar).
@MainActor
public final class PluginBlockProgressView: NSView {
    private let label = NSTextField(labelWithString: "")
    private let track = NSView()
    private let fill = NSView()
    private var fillWidth: NSLayoutConstraint?
    private var ratio: CGFloat = 0

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        label.font = VisualPrimitiveMetrics.gaugeLabelFont
        label.textColor = FlashColor.textSecondary
        label.translatesAutoresizingMaskIntoConstraints = false

        track.wantsLayer = true
        track.layer?.cornerRadius = DashboardMetrics.progressRadius
        track.layer?.masksToBounds = true
        track.translatesAutoresizingMaskIntoConstraints = false

        fill.wantsLayer = true
        fill.layer?.cornerRadius = DashboardMetrics.progressRadius
        fill.translatesAutoresizingMaskIntoConstraints = false
        track.addSubview(fill)

        let stack = NSStackView(views: [label, track])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = DashboardMetrics.smallGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)

        let fw = fill.widthAnchor.constraint(equalToConstant: 0)
        fillWidth = fw
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            track.widthAnchor.constraint(equalTo: stack.widthAnchor),
            track.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.blockProgressBarHeight),
            fill.leadingAnchor.constraint(equalTo: track.leadingAnchor),
            fill.topAnchor.constraint(equalTo: track.topAnchor),
            fill.bottomAnchor.constraint(equalTo: track.bottomAnchor),
            fw,
        ])
    }

    public func configure(_ progress: PluginVisualsState.Progress) {
        label.stringValue = progress.label
        label.isHidden = progress.label.isEmpty
        ratio = CGFloat(min(progress.permille, 1000)) / VisualPrimitiveMetrics.permilleDenom
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        track.layer?.backgroundColor = DashboardMetrics.progressTrackColor(dark: dark).cgColor
        fill.layer?.backgroundColor = VisualPrimitiveMetrics.rampColor(tone: progress.tone, t: ratio).cgColor
        needsLayout = true
    }

    public override func layout() {
        super.layout()
        let nextW = (track.bounds.width * ratio).rounded()
        if fillWidth?.constant != nextW {
            fillWidth?.constant = nextW
        }
    }
}

/// Factory constructing the right API 1.14 visual primitive card for a dashboard row.
@MainActor
public enum PluginVisualCardFactory {
    public static func hasVisual(row: Int, in visuals: PluginVisualsState) -> Bool {
        visuals.gaugesByRow[row] != nil
            || visuals.compassesByRow[row] != nil
            || visuals.arcsByRow[row] != nil
            || visuals.stripsByRow[row] != nil
            || visuals.contrastsByRow[row] != nil
            || visuals.imagesByRow[row] != nil
            || visuals.timelinesByRow[row] != nil
            || visuals.countdownsByRow[row] != nil
    }

    public static func makeCard(
        item: PluginDashboardItem,
        visuals: PluginVisualsState,
        selected: Bool,
        onClick: @escaping @MainActor (Int) -> Void
    ) -> PluginVisualCardView? {
        let row = item.rowIndex
        let card = PluginVisualCardView()
        card.translatesAutoresizingMaskIntoConstraints = false
        card.onClick = onClick

        if let gauge = visuals.gaugesByRow[row] {
            let view = PluginGaugeView()
            view.configure(gauge)
            view.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.gaugeWidth).isActive = true
            view.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.gaugeHeight).isActive = true
            card.configure(
                item: item, visual: view, centered: true, showHeader: false, borderless: true, selected: selected)
            card.heightAnchor.constraint(greaterThanOrEqualToConstant: VisualPrimitiveMetrics.gaugeCardHeight)
                .isActive = true
            return card
        }
        if let strip = visuals.stripsByRow[row] {
            let view = PluginStripView()
            view.configure(strip)
            view.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.stripHeight).isActive = true
            card.configure(item: item, visual: view, centered: false, showHeader: true, selected: selected)
            return card
        }
        if let compass = visuals.compassesByRow[row] {
            let view = PluginCompassView()
            view.configure(compass)
            view.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.compassSize).isActive = true
            view.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.compassSize).isActive = true
            card.configure(item: item, visual: view, centered: true, showHeader: true, selected: selected)
            card.heightAnchor.constraint(greaterThanOrEqualToConstant: VisualPrimitiveMetrics.compassCardHeight)
                .isActive = true
            return card
        }
        if let arc = visuals.arcsByRow[row] {
            let view = PluginArcGaugeView()
            view.configure(arc)
            view.widthAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.arcWidth).isActive = true
            view.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.arcHeight).isActive = true
            card.configure(item: item, visual: view, centered: true, showHeader: true, selected: selected)
            card.heightAnchor.constraint(greaterThanOrEqualToConstant: VisualPrimitiveMetrics.compassCardHeight)
                .isActive = true
            return card
        }
        if let contrast = visuals.contrastsByRow[row] {
            let view = PluginContrastPreviewView()
            view.configure(contrast)
            view.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.contrastHeight).isActive = true
            card.configure(item: item, visual: view, centered: false, showHeader: true, selected: selected)
            return card
        }
        if let imagePreview = visuals.imagesByRow[row] {
            let view = PluginImagePreviewView()
            view.configure(imagePreview)
            view.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.svgPreviewHeight).isActive = true
            card.configure(item: item, visual: view, centered: false, showHeader: true, selected: selected)
            return card
        }
        if let timeline = visuals.timelinesByRow[row] {
            let view = PluginTimelineView()
            view.configure(timeline)
            view.heightAnchor.constraint(equalToConstant: VisualPrimitiveMetrics.timelineHeight).isActive = true
            card.configure(item: item, visual: view, centered: false, showHeader: true, selected: selected)
            return card
        }
        if let countdown = visuals.countdownsByRow[row] {
            let view = PluginCountdownView()
            view.configure(countdown, title: item.title, subtitle: item.subtitle)
            card.configure(item: item, visual: view, centered: false, showHeader: false, selected: selected)
            card.heightAnchor.constraint(greaterThanOrEqualToConstant: SurfaceCraftMetrics.countdownCardHeight)
                .isActive = true
            return card
        }
        return nil
    }
}

/// Spacious 2-line descriptive card row shown below dashboard KPIs (icon badge + stacked title &
/// subtitle + right-aligned status pill).
@MainActor
public final class PluginSecondaryRowView: NSView {
    private let iconBox = NSView()
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let badgePill = NSView()
    private let badgeLabel = NSTextField(labelWithString: "")
    private var currentRowIndex: Int = 0

    public var onClick: (@MainActor (Int) -> Void)?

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
        layer?.cornerRadius = DashboardMetrics.secondaryRowRadius
        layer?.borderWidth = VisualPrimitiveMetrics.glassBorderWidth

        iconBox.wantsLayer = true
        iconBox.layer?.cornerRadius = DashboardMetrics.secondaryIconBoxRadius
        iconBox.translatesAutoresizingMaskIntoConstraints = false

        iconView.imageScaling = .scaleProportionallyDown
        iconView.contentTintColor = FlashColor.textSecondary
        iconView.translatesAutoresizingMaskIntoConstraints = false
        iconBox.addSubview(iconView)

        titleLabel.font = DashboardMetrics.secondaryTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.lineBreakMode = .byTruncatingTail

        subtitleLabel.font = DashboardMetrics.secondarySubtitleFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.lineBreakMode = .byTruncatingTail

        let textCol = NSStackView(views: [titleLabel, subtitleLabel])
        textCol.orientation = .vertical
        textCol.alignment = .leading
        textCol.spacing = DashboardMetrics.smallGap
        textCol.translatesAutoresizingMaskIntoConstraints = false

        badgePill.wantsLayer = true
        badgePill.layer?.cornerRadius = DashboardMetrics.secondaryBadgeRadius
        badgePill.translatesAutoresizingMaskIntoConstraints = false

        badgeLabel.font = DashboardMetrics.secondaryBadgeFont
        badgeLabel.alignment = .center
        badgeLabel.lineBreakMode = .byTruncatingTail
        badgeLabel.translatesAutoresizingMaskIntoConstraints = false
        badgePill.addSubview(badgeLabel)

        let rowStack = NSStackView(views: [iconBox, textCol, badgePill])
        rowStack.orientation = .horizontal
        rowStack.alignment = .centerY
        rowStack.spacing = DashboardMetrics.cardPad
        rowStack.translatesAutoresizingMaskIntoConstraints = false
        textCol.setContentHuggingPriority(.defaultLow, for: .horizontal)
        badgePill.setContentCompressionResistancePriority(.required, for: .horizontal)

        addSubview(rowStack)
        NSLayoutConstraint.activate([
            iconBox.widthAnchor.constraint(equalToConstant: DashboardMetrics.secondaryIconBoxSize),
            iconBox.heightAnchor.constraint(equalToConstant: DashboardMetrics.secondaryIconBoxSize),
            iconView.widthAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),
            iconView.heightAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),
            iconView.centerXAnchor.constraint(equalTo: iconBox.centerXAnchor),
            iconView.centerYAnchor.constraint(equalTo: iconBox.centerYAnchor),

            badgeLabel.leadingAnchor.constraint(
                equalTo: badgePill.leadingAnchor, constant: DashboardMetrics.secondaryBadgePadH),
            badgeLabel.trailingAnchor.constraint(
                equalTo: badgePill.trailingAnchor, constant: -DashboardMetrics.secondaryBadgePadH),
            badgeLabel.topAnchor.constraint(
                equalTo: badgePill.topAnchor, constant: DashboardMetrics.secondaryBadgePadV),
            badgeLabel.bottomAnchor.constraint(
                equalTo: badgePill.bottomAnchor, constant: -DashboardMetrics.secondaryBadgePadV),

            rowStack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: DashboardMetrics.secondaryRowPadH),
            rowStack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -DashboardMetrics.secondaryRowPadH),
            rowStack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    public func configure(item: PluginDashboardItem, selected: Bool) {
        currentRowIndex = item.rowIndex
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        titleLabel.stringValue = item.title
        subtitleLabel.stringValue = item.subtitle
        subtitleLabel.isHidden = item.subtitle.isEmpty

        let primaryBadge = item.badges.first
        let badgeTone = primaryBadge?.tone ?? 0
        if let symbol = RichUISymbols.symbolName(for: item.icon) {
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            let tint =
                badgeTone == 0 ? FlashColor.textSecondary : RichUIColors.badgeForeground(tone: badgeTone, dark: dark)
            iconView.contentTintColor = tint
            iconBox.layer?.backgroundColor =
                badgeTone == 0
                ? SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
                : DashboardMetrics.secondaryIconFill(tone: badgeTone, dark: dark).cgColor
            iconBox.isHidden = false
        } else {
            iconView.image = nil
            iconBox.isHidden = true
        }

        let pillText = primaryBadge?.text ?? item.accessory
        if pillText.isEmpty {
            badgePill.isHidden = true
        } else {
            badgePill.isHidden = false
            badgeLabel.stringValue = pillText
            badgeLabel.textColor =
                badgeTone == 0
                ? FlashColor.textSecondary
                : RichUIColors.badgeForeground(tone: badgeTone, dark: dark)
            badgePill.layer?.backgroundColor =
                badgeTone == 0
                ? SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
                : DashboardMetrics.secondaryIconFill(tone: badgeTone, dark: dark).cgColor
        }

        layer?.backgroundColor = VisualPrimitiveMetrics.glassFill(dark: dark, selected: selected).cgColor
        layer?.borderColor = VisualPrimitiveMetrics.glassBorder(dark: dark, selected: selected).cgColor
        layer?.borderWidth =
            selected ? VisualPrimitiveMetrics.glassSelectedBorderWidth : VisualPrimitiveMetrics.glassBorderWidth
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }
}

/// CoreGraphics sparkline polyline with translucent tone fill for `Metric` cards and Hero banners.
@MainActor
public final class PluginSparklineView: NSView {
    public private(set) var values: [UInt16] = []
    public private(set) var tone: UInt32 = 1

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func configure(values: [UInt16], tone: UInt32) {
        self.values = values
        self.tone = tone
        needsDisplay = true
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard !values.isEmpty, bounds.width > 1, bounds.height > 1 else { return }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let strokeColor = RichUIColors.badgeForeground(tone: tone, dark: dark)
        let fillColor = DashboardMetrics.sparklineFillColor(tone: tone, dark: dark)

        let insetY = DashboardMetrics.sparklineInsetY
        let usableH = max(1, bounds.height - insetY * 2)
        let points: [CGPoint]
        if values.count == 1 {
            let y = insetY + usableH * (CGFloat(min(values[0], 1000)) / 1000.0)
            points = [CGPoint(x: 0, y: y), CGPoint(x: bounds.width, y: y)]
        } else {
            let stepX = bounds.width / CGFloat(values.count - 1)
            points = values.enumerated().map { idx, val in
                let x = CGFloat(idx) * stepX
                let norm = CGFloat(min(val, 1000)) / 1000.0
                return CGPoint(x: x, y: insetY + usableH * norm)
            }
        }

        let fillPath = NSBezierPath()
        fillPath.move(to: CGPoint(x: points[0].x, y: 0))
        for pt in points {
            fillPath.line(to: pt)
        }
        fillPath.line(to: CGPoint(x: points[points.count - 1].x, y: 0))
        fillPath.close()
        fillColor.setFill()
        fillPath.fill()

        let strokePath = NSBezierPath()
        strokePath.lineWidth = DashboardMetrics.sparklineStrokeWidth
        strokePath.lineCapStyle = .round
        strokePath.lineJoinStyle = .round
        strokePath.move(to: points[0])
        for pt in points.dropFirst() {
            strokePath.line(to: pt)
        }
        strokeColor.setStroke()
        strokePath.stroke()

        if let last = points.last {
            let r = DashboardMetrics.sparklineDotRadius
            let dotRect = NSRect(x: last.x - r, y: last.y - r, width: r * 2, height: r * 2)
            strokeColor.setFill()
            NSBezierPath(ovalIn: dotRect).fill()
        }
    }
}

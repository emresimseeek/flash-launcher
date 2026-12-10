import AppKit
import Foundation

/// Draggable, non-activating Space Black Matte floating `NSPanel` for the Bluetooth Audio
/// Quick-Connect & Battery HUD.
@MainActor
public final class BluetoothHudOverlayPanel: NSPanel {
    private let contentViewBox: BluetoothHudContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedDeviceCount: Int {
        contentViewBox.renderedDeviceCount
    }

    public var renderedHeaderTitle: String {
        contentViewBox.renderedHeaderTitle
    }

    public var onSelectFilter: (@MainActor (BluetoothHudFilter) -> Void)? {
        get { contentViewBox.onSelectFilter }
        set { contentViewBox.onSelectFilter = newValue }
    }

    public var onToggleConnection: (@MainActor (String, Bool) -> Void)? {
        get { contentViewBox.onToggleConnection }
        set { contentViewBox.onToggleConnection = newValue }
    }

    public var onRefresh: (@MainActor () -> Void)? {
        get { contentViewBox.onRefresh }
        set { contentViewBox.onRefresh = newValue }
    }

    public var onClose: (@MainActor () -> Void)? {
        get { contentViewBox.onClose }
        set { contentViewBox.onClose = newValue }
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider ?? Self.defaultVisibleFrame
        self.ordersOnScreen = ordersOnScreen
        let initialRect = NSRect(
            x: 0,
            y: 0,
            width: BluetoothHudMetrics.panelWidth,
            height: BluetoothHudMetrics.panelHeight
        )
        self.contentViewBox = BluetoothHudContentView(frame: NSRect(origin: .zero, size: initialRect.size))
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        ignoresMouseEvents = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovable = true
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.bluetoothhud.panel")
        setAccessibilityLabel("Bluetooth Audio Quick-Connect HUD")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: BluetoothHudSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(BluetoothHudModel.topRightFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func hide() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
        }
    }

    public func tearDown() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: BluetoothHudMetrics.fallbackScreenWidth,
                height: BluetoothHudMetrics.fallbackScreenHeight
            )
    }
}

/// Flipped document container so device rows lay out cleanly top-to-bottom inside `NSScrollView`.
@MainActor
private final class BluetoothHudDocumentView: NSView {
    override var isFlipped: Bool { true }
}

/// One Bluetooth device row displaying category icon, name, status, battery pill, and 1-click toggle.
@MainActor
private final class BluetoothDeviceRowView: NSView {
    private let deviceID: String
    private let isConnected: Bool
    private let iconView = NSImageView()
    private let nameLabel = NSTextField(labelWithString: "")
    private let metaLabel = NSTextField(labelWithString: "")
    private let batteryBadge = NSView()
    private let batteryLabel = NSTextField(labelWithString: "")
    private let actionButton = NSButton()
    private let onToggle: @MainActor (String, Bool) -> Void

    init(
        device: BluetoothDeviceInfo,
        onToggle: @escaping @MainActor (String, Bool) -> Void
    ) {
        self.deviceID = device.id
        self.isConnected = device.isConnected
        self.onToggle = onToggle
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = BluetoothHudMetrics.rowCornerRadius
        layer?.borderWidth = BluetoothHudMetrics.borderWidth
        layer?.backgroundColor = BluetoothHudMetrics.rowBackground(for: self)
        layer?.borderColor = BluetoothHudMetrics.panelBorder(for: self)

        iconView.image = NSImage(
            systemSymbolName: device.kind.symbolName,
            accessibilityDescription: device.kind.title
        )?.withSymbolConfiguration(BluetoothHudMetrics.rowSymbolConfig)
        iconView.contentTintColor =
            device.isConnected ? BluetoothHudMetrics.connectedColor : BluetoothHudMetrics.secondaryTextColor

        nameLabel.stringValue = device.displayName
        nameLabel.font = BluetoothHudMetrics.deviceNameFont
        nameLabel.textColor = BluetoothHudMetrics.primaryTextColor
        nameLabel.lineBreakMode = .byTruncatingTail

        let statusWord = device.isConnected ? "Connected" : "Paired"
        metaLabel.stringValue = "\(statusWord) \u{00B7} \(device.kind.title)"
        metaLabel.font = BluetoothHudMetrics.metaFont
        metaLabel.textColor =
            device.isConnected ? BluetoothHudMetrics.connectedColor : BluetoothHudMetrics.tertiaryTextColor

        batteryBadge.wantsLayer = true
        batteryBadge.layer?.cornerRadius = BluetoothHudMetrics.badgeCornerRadius
        if let label = device.batteryLabel {
            batteryBadge.isHidden = false
            batteryBadge.layer?.backgroundColor =
                device.isLowBattery
                ? BluetoothHudMetrics.lowBatteryBadgeBackground
                : BluetoothHudMetrics.connectedBadgeBackground
            batteryLabel.stringValue = label
            batteryLabel.font = BluetoothHudMetrics.badgeFont
            batteryLabel.textColor =
                device.isLowBattery
                ? BluetoothHudMetrics.lowBatteryColor
                : BluetoothHudMetrics.connectedColor
            batteryLabel.alignment = .center
        } else {
            batteryBadge.isHidden = true
        }
        batteryBadge.addSubview(batteryLabel)

        actionButton.isBordered = false
        actionButton.bezelStyle = .regularSquare
        actionButton.wantsLayer = true
        actionButton.layer?.cornerRadius = BluetoothHudMetrics.buttonCornerRadius
        actionButton.layer?.backgroundColor = BluetoothHudMetrics.surfaceBackground(for: self)
        actionButton.target = self
        actionButton.action = #selector(handleAction)
        actionButton.attributedTitle = NSAttributedString(
            string: device.isConnected ? "Disconnect" : "Connect",
            attributes: [
                .font: BluetoothHudMetrics.controlFont,
                .foregroundColor: device.isConnected
                    ? BluetoothHudMetrics.secondaryTextColor
                    : BluetoothHudMetrics.accentTextColor,
            ]
        )

        addSubview(iconView)
        addSubview(nameLabel)
        addSubview(metaLabel)
        addSubview(batteryBadge)
        addSubview(actionButton)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        let padX = BluetoothHudMetrics.rowPadX
        let padY = BluetoothHudMetrics.rowPadY
        let gap = BluetoothHudMetrics.itemGap
        let iconD = BluetoothHudMetrics.iconSize

        let iconY = ((bounds.height - iconD) / BluetoothHudMetrics.halfDivisor).rounded()
        iconView.frame = NSRect(x: padX, y: iconY, width: iconD, height: iconD)

        let btnW = BluetoothHudMetrics.actionButtonWidth
        let btnH = BluetoothHudMetrics.buttonHeight
        let btnX = bounds.width - padX - btnW
        let btnY = ((bounds.height - btnH) / BluetoothHudMetrics.halfDivisor).rounded()
        actionButton.frame = NSRect(x: btnX, y: btnY, width: btnW, height: btnH)

        var textRight = btnX - gap
        if !batteryBadge.isHidden {
            let badgeW = BluetoothHudMetrics.batteryBadgeWidth
            let badgeH = BluetoothHudMetrics.batteryBadgeHeight
            let badgeX = btnX - gap - badgeW
            let badgeY = ((bounds.height - badgeH) / BluetoothHudMetrics.halfDivisor).rounded()
            batteryBadge.frame = NSRect(x: badgeX, y: badgeY, width: badgeW, height: badgeH)
            batteryLabel.sizeToFit()
            let lblY = ((badgeH - batteryLabel.frame.height) / BluetoothHudMetrics.halfDivisor).rounded()
            batteryLabel.frame = NSRect(x: 0, y: lblY, width: badgeW, height: batteryLabel.frame.height)
            textRight = badgeX - gap
        }

        let textX = padX + iconD + gap
        let textW = max(0, textRight - textX)
        nameLabel.frame = NSRect(
            x: textX,
            y: bounds.height - padY - BluetoothHudMetrics.rowTitleHeight,
            width: textW,
            height: BluetoothHudMetrics.rowTitleHeight
        )
        metaLabel.frame = NSRect(
            x: textX,
            y: padY,
            width: textW,
            height: BluetoothHudMetrics.rowMetaHeight
        )
    }

    @objc private func handleAction() {
        onToggle(deviceID, !isConnected)
    }
}

/// Space Black Matte floating HUD hosting header, filter tabs, scrollable devices, and refresh control.
@MainActor
private final class BluetoothHudContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Bluetooth HUD")
    private let refreshButton = NSButton()
    private let closeButton = NSButton()
    private var filterButtons: [(filter: BluetoothHudFilter, button: NSButton)] = []
    private let scrollView = NSScrollView()
    private let documentView = BluetoothHudDocumentView()
    private let emptyLabel = NSTextField(labelWithString: "")
    private var rowViews: [BluetoothDeviceRowView] = []

    var onSelectFilter: (@MainActor (BluetoothHudFilter) -> Void)?
    var onToggleConnection: (@MainActor (String, Bool) -> Void)?
    var onRefresh: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedDeviceCount: Int { rowViews.count }
    var renderedHeaderTitle: String { titleLabel.stringValue }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = BluetoothHudMetrics.panelCornerRadius
        layer?.borderWidth = BluetoothHudMetrics.borderWidth
        layer?.backgroundColor = BluetoothHudMetrics.panelBackground(for: self)
        layer?.borderColor = BluetoothHudMetrics.panelBorder(for: self)

        titleLabel.font = BluetoothHudMetrics.titleFont
        titleLabel.textColor = BluetoothHudMetrics.primaryTextColor

        configureButton(refreshButton, action: #selector(handleRefresh))
        refreshButton.imagePosition = .imageOnly
        refreshButton.image = NSImage(
            systemSymbolName: "arrow.clockwise",
            accessibilityDescription: "Refresh Bluetooth Devices"
        )?.withSymbolConfiguration(BluetoothHudMetrics.buttonSymbolConfig)
        refreshButton.contentTintColor = BluetoothHudMetrics.secondaryTextColor

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Bluetooth HUD"
        )?.withSymbolConfiguration(BluetoothHudMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = BluetoothHudMetrics.secondaryTextColor

        addSubview(titleLabel)
        addSubview(refreshButton)
        addSubview(closeButton)

        for (index, filter) in BluetoothHudFilter.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handleFilter(_:)))
            btn.tag = index
            applyTabStyle(btn, title: filter.title, selected: filter == .all)
            addSubview(btn)
            filterButtons.append((filter: filter, button: btn))
        }

        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.documentView = documentView

        emptyLabel.font = BluetoothHudMetrics.controlFont
        emptyLabel.textColor = BluetoothHudMetrics.tertiaryTextColor
        emptyLabel.alignment = .center

        addSubview(scrollView)
        addSubview(emptyLabel)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: BluetoothHudSnapshot) {
        titleLabel.stringValue = snapshot.headerTitle
        for entry in filterButtons {
            applyTabStyle(entry.button, title: entry.filter.title, selected: snapshot.filter == entry.filter)
        }

        for row in rowViews {
            row.removeFromSuperview()
        }
        rowViews.removeAll(keepingCapacity: true)

        for device in snapshot.visibleDevices {
            let row = BluetoothDeviceRowView(device: device) { [weak self] id, connect in
                self?.onToggleConnection?(id, connect)
            }
            documentView.addSubview(row)
            rowViews.append(row)
        }

        emptyLabel.stringValue = snapshot.emptyMessage
        emptyLabel.isHidden = !snapshot.visibleDevices.isEmpty
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = BluetoothHudMetrics.buttonCornerRadius
        button.layer?.backgroundColor = BluetoothHudMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyTabStyle(_ button: NSButton, title: String, selected: Bool) {
        button.layer?.backgroundColor =
            selected
            ? BluetoothHudMetrics.selectedBackground(for: self)
            : BluetoothHudMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: selected ? BluetoothHudMetrics.selectedControlFont : BluetoothHudMetrics.controlFont,
                .foregroundColor: selected
                    ? BluetoothHudMetrics.accentTextColor
                    : BluetoothHudMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = BluetoothHudMetrics.padding
        let gap = BluetoothHudMetrics.itemGap
        let rowGap = BluetoothHudMetrics.rowGap
        let innerWidth = max(0, bounds.width - pad * BluetoothHudMetrics.halfDivisor)

        // Header: Title + Refresh + Close.
        let headerY = bounds.height - pad - BluetoothHudMetrics.headerHeight
        let closeX = bounds.width - pad - BluetoothHudMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: BluetoothHudMetrics.iconButtonWidth,
            height: BluetoothHudMetrics.headerHeight
        )
        let refreshX = closeX - gap - BluetoothHudMetrics.iconButtonWidth
        refreshButton.frame = NSRect(
            x: refreshX,
            y: headerY,
            width: BluetoothHudMetrics.iconButtonWidth,
            height: BluetoothHudMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((BluetoothHudMetrics.headerHeight - titleLabel.frame.height) / BluetoothHudMetrics.halfDivisor)
            .rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: max(0, refreshX - gap - pad),
            height: titleLabel.frame.height
        )

        // Filter tabs: All / Audio / Connected.
        let filterY = headerY - rowGap - BluetoothHudMetrics.filterHeight
        let tabW =
            ((innerWidth - gap * BluetoothHudMetrics.twoGapCount) / BluetoothHudMetrics.threeColumnCount)
            .rounded(.down)
        for (index, entry) in filterButtons.enumerated() {
            let x = pad + CGFloat(index) * (tabW + gap)
            entry.button.frame = NSRect(x: x, y: filterY, width: tabW, height: BluetoothHudMetrics.filterHeight)
        }

        // Scrollable device list.
        let listHeight = max(0, filterY - rowGap - pad)
        scrollView.frame = NSRect(x: pad, y: pad, width: innerWidth, height: listHeight)

        let rowH = BluetoothHudMetrics.rowHeight
        let contentH =
            rowViews.isEmpty
            ? listHeight
            : max(listHeight, CGFloat(rowViews.count) * (rowH + gap) - gap)
        documentView.frame = NSRect(x: 0, y: 0, width: innerWidth, height: contentH)
        for (index, row) in rowViews.enumerated() {
            row.frame = NSRect(x: 0, y: CGFloat(index) * (rowH + gap), width: innerWidth, height: rowH)
        }

        let emptyY =
            pad + ((listHeight - BluetoothHudMetrics.emptyLabelHeight) / BluetoothHudMetrics.halfDivisor).rounded()
        emptyLabel.frame = NSRect(
            x: pad,
            y: emptyY,
            width: innerWidth,
            height: BluetoothHudMetrics.emptyLabelHeight
        )
    }

    @objc private func handleFilter(_ sender: NSButton) {
        let all = BluetoothHudFilter.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectFilter?(all[sender.tag])
    }

    @objc private func handleRefresh() { onRefresh?() }
    @objc private func handleClose() { onClose?() }
}

import AppKit
import Foundation

/// Draggable Space Black Matte always-on-top `NSPanel` for the Floating Quick Checklist HUD.
@MainActor
public final class QuickChecklistOverlayPanel: NSPanel {
    private let contentViewBox: QuickChecklistContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedItemCount: Int {
        contentViewBox.renderedItemCount
    }

    public var renderedHeaderTitle: String {
        contentViewBox.renderedHeaderTitle
    }

    public var onAddItem: (@MainActor (String) -> Void)? {
        get { contentViewBox.onAddItem }
        set { contentViewBox.onAddItem = newValue }
    }

    public var onToggleItem: (@MainActor (UUID) -> Void)? {
        get { contentViewBox.onToggleItem }
        set { contentViewBox.onToggleItem = newValue }
    }

    public var onRemoveItem: (@MainActor (UUID) -> Void)? {
        get { contentViewBox.onRemoveItem }
        set { contentViewBox.onRemoveItem = newValue }
    }

    public var onMoveItem: (@MainActor (UUID, QuickChecklistMoveDirection) -> Void)? {
        get { contentViewBox.onMoveItem }
        set { contentViewBox.onMoveItem = newValue }
    }

    public var onClearCompleted: (@MainActor () -> Void)? {
        get { contentViewBox.onClearCompleted }
        set { contentViewBox.onClearCompleted = newValue }
    }

    public var onCopyMarkdown: (@MainActor () -> Void)? {
        get { contentViewBox.onCopyMarkdown }
        set { contentViewBox.onCopyMarkdown = newValue }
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
            width: QuickChecklistMetrics.panelWidth,
            height: QuickChecklistMetrics.panelHeight
        )
        self.contentViewBox = QuickChecklistContentView(frame: NSRect(origin: .zero, size: initialRect.size))
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = true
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
        setAccessibilityIdentifier("flash.quickchecklist.panel")
        setAccessibilityLabel("Quick Checklist")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: QuickChecklistSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(QuickChecklistModel.topRightFrame(in: screenFrameProvider()), display: false)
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
                width: QuickChecklistMetrics.fallbackScreenWidth,
                height: QuickChecklistMetrics.fallbackScreenHeight
            )
    }
}

/// Flipped document container so checklist rows lay out cleanly top-to-bottom inside `NSScrollView`.
@MainActor
private final class QuickChecklistListDocumentView: NSView {
    override var isFlipped: Bool { true }
}

/// One checklist row hosting toggle checkbox, strikethrough-capable text label, and delete button.
@MainActor
private final class QuickChecklistRowView: NSView {
    private let itemID: UUID
    private let toggleButton = NSButton()
    private let textLabel = NSTextField(labelWithString: "")
    private let removeButton = NSButton()
    private let onToggle: @MainActor (UUID) -> Void
    private let onRemove: @MainActor (UUID) -> Void

    init(
        item: QuickChecklistItem,
        onToggle: @escaping @MainActor (UUID) -> Void,
        onRemove: @escaping @MainActor (UUID) -> Void
    ) {
        self.itemID = item.id
        self.onToggle = onToggle
        self.onRemove = onRemove
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = QuickChecklistMetrics.rowCornerRadius
        layer?.backgroundColor = QuickChecklistMetrics.rowBackground(for: self)

        toggleButton.isBordered = false
        toggleButton.imagePosition = .imageOnly
        toggleButton.target = self
        toggleButton.action = #selector(handleToggle)
        let symbol = item.isDone ? "checkmark.circle.fill" : "circle"
        toggleButton.image = NSImage(
            systemSymbolName: symbol,
            accessibilityDescription: item.isDone ? "Mark incomplete" : "Mark complete"
        )?.withSymbolConfiguration(QuickChecklistMetrics.buttonSymbolConfig)
        toggleButton.contentTintColor =
            item.isDone ? QuickChecklistMetrics.completedTextColor : QuickChecklistMetrics.accentTextColor

        var attrs: [NSAttributedString.Key: Any] = [
            .font: QuickChecklistMetrics.itemFont,
            .foregroundColor: item.isDone
                ? QuickChecklistMetrics.tertiaryTextColor
                : QuickChecklistMetrics.primaryTextColor,
        ]
        if item.isDone {
            attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
        }
        textLabel.attributedStringValue = NSAttributedString(string: item.text, attributes: attrs)
        textLabel.lineBreakMode = .byTruncatingTail

        removeButton.isBordered = false
        removeButton.imagePosition = .imageOnly
        removeButton.target = self
        removeButton.action = #selector(handleRemove)
        removeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Remove item"
        )?.withSymbolConfiguration(QuickChecklistMetrics.buttonSymbolConfig)
        removeButton.contentTintColor = QuickChecklistMetrics.tertiaryTextColor

        addSubview(toggleButton)
        addSubview(textLabel)
        addSubview(removeButton)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        let padX = QuickChecklistMetrics.rowPadX
        let gap = QuickChecklistMetrics.itemGap
        let checkW = QuickChecklistMetrics.checkboxWidth
        let delW = QuickChecklistMetrics.deleteButtonWidth

        toggleButton.frame = NSRect(x: padX, y: 0, width: checkW, height: bounds.height)
        let delX = bounds.width - padX - delW
        removeButton.frame = NSRect(x: delX, y: 0, width: delW, height: bounds.height)

        textLabel.sizeToFit()
        let labelX = padX + checkW + gap
        let labelW = max(0, delX - gap - labelX)
        let labelY = ((bounds.height - textLabel.frame.height) / QuickChecklistMetrics.halfDivisor).rounded()
        textLabel.frame = NSRect(x: labelX, y: labelY, width: labelW, height: textLabel.frame.height)
    }

    @objc private func handleToggle() { onToggle(itemID) }
    @objc private func handleRemove() { onRemove(itemID) }
}

/// Space Black Matte floating checklist card hosting header, progress bar, input, list, and footer.
@MainActor
private final class QuickChecklistContentView: NSView, NSTextFieldDelegate {
    private let titleLabel = NSTextField(labelWithString: "Checklist")
    private let closeButton = NSButton()
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private let inputField = NSTextField()
    private let addButton = NSButton()
    private let scrollView = NSScrollView()
    private let documentView = QuickChecklistListDocumentView()
    private let emptyLabel = NSTextField(labelWithString: "No tasks yet")
    private let clearDoneButton = NSButton()
    private let copyButton = NSButton()

    private var rowViews: [QuickChecklistRowView] = []
    private var lastProgressFraction: Double = 0.0
    private var lastAllDone = false

    var onAddItem: (@MainActor (String) -> Void)?
    var onToggleItem: (@MainActor (UUID) -> Void)?
    var onRemoveItem: (@MainActor (UUID) -> Void)?
    var onMoveItem: (@MainActor (UUID, QuickChecklistMoveDirection) -> Void)?
    var onClearCompleted: (@MainActor () -> Void)?
    var onCopyMarkdown: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedItemCount: Int { rowViews.count }
    var renderedHeaderTitle: String { titleLabel.stringValue }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = QuickChecklistMetrics.panelCornerRadius
        layer?.borderWidth = QuickChecklistMetrics.borderWidth
        layer?.backgroundColor = QuickChecklistMetrics.panelBackground(for: self)
        layer?.borderColor = QuickChecklistMetrics.panelBorder(for: self)

        titleLabel.font = QuickChecklistMetrics.titleFont
        titleLabel.textColor = QuickChecklistMetrics.primaryTextColor

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Quick Checklist"
        )?.withSymbolConfiguration(QuickChecklistMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = QuickChecklistMetrics.secondaryTextColor

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = QuickChecklistMetrics.progressCornerRadius
        progressTrack.layer?.backgroundColor = QuickChecklistMetrics.progressTrackColor

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = QuickChecklistMetrics.progressCornerRadius
        progressFill.layer?.backgroundColor = QuickChecklistMetrics.progressFillColor
        progressTrack.addSubview(progressFill)

        inputField.placeholderString = "Add a quick task..."
        inputField.font = QuickChecklistMetrics.itemFont
        inputField.textColor = QuickChecklistMetrics.primaryTextColor
        inputField.isBordered = false
        inputField.drawsBackground = false
        inputField.focusRingType = .none
        inputField.wantsLayer = true
        inputField.layer?.cornerRadius = QuickChecklistMetrics.inputCornerRadius
        inputField.layer?.borderWidth = QuickChecklistMetrics.borderWidth
        inputField.layer?.borderColor = QuickChecklistMetrics.panelBorder(for: self)
        inputField.layer?.backgroundColor = QuickChecklistMetrics.surfaceBackground(for: self)
        inputField.delegate = self
        inputField.target = self
        inputField.action = #selector(handleSubmitInput)

        configureButton(addButton, action: #selector(handleSubmitInput))
        applyButtonTitle(addButton, title: "Add")

        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.documentView = documentView

        emptyLabel.font = QuickChecklistMetrics.controlFont
        emptyLabel.textColor = QuickChecklistMetrics.tertiaryTextColor
        emptyLabel.alignment = .center

        configureButton(clearDoneButton, action: #selector(handleClearCompleted))
        applyButtonTitle(clearDoneButton, title: "Clear Done")

        configureButton(copyButton, action: #selector(handleCopyMarkdown))
        applyButtonTitle(copyButton, title: "Copy MD")

        addSubview(titleLabel)
        addSubview(closeButton)
        addSubview(progressTrack)
        addSubview(inputField)
        addSubview(addButton)
        addSubview(scrollView)
        addSubview(emptyLabel)
        addSubview(clearDoneButton)
        addSubview(copyButton)

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: QuickChecklistSnapshot) {
        titleLabel.stringValue = snapshot.headerTitle
        lastProgressFraction = snapshot.progressFraction
        lastAllDone = snapshot.totalCount > 0 && snapshot.completedCount == snapshot.totalCount
        progressFill.layer?.backgroundColor =
            lastAllDone
            ? QuickChecklistMetrics.completedFillColor
            : QuickChecklistMetrics.progressFillColor

        for view in rowViews {
            view.removeFromSuperview()
        }
        rowViews.removeAll(keepingCapacity: true)

        for item in snapshot.items {
            let row = QuickChecklistRowView(
                item: item,
                onToggle: { [weak self] id in self?.onToggleItem?(id) },
                onRemove: { [weak self] id in self?.onRemoveItem?(id) }
            )
            documentView.addSubview(row)
            rowViews.append(row)
        }
        emptyLabel.isHidden = !snapshot.items.isEmpty
        clearDoneButton.isEnabled = snapshot.completedCount > 0
        copyButton.isEnabled = !snapshot.items.isEmpty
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
        button.layer?.cornerRadius = QuickChecklistMetrics.buttonCornerRadius
        button.layer?.backgroundColor = QuickChecklistMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyButtonTitle(_ button: NSButton, title: String) {
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: QuickChecklistMetrics.controlFont,
                .foregroundColor: QuickChecklistMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = QuickChecklistMetrics.padding
        let gap = QuickChecklistMetrics.itemGap
        let rowGap = QuickChecklistMetrics.rowGap
        let innerWidth = max(0, bounds.width - pad * QuickChecklistMetrics.halfDivisor)

        // Header: Title + Close.
        let headerY = bounds.height - pad - QuickChecklistMetrics.headerHeight
        let closeX = bounds.width - pad - QuickChecklistMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: QuickChecklistMetrics.iconButtonWidth,
            height: QuickChecklistMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((QuickChecklistMetrics.headerHeight - titleLabel.frame.height) / QuickChecklistMetrics.halfDivisor)
            .rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: max(0, closeX - gap - pad),
            height: titleLabel.frame.height
        )

        // Thin completion progress bar.
        let progressY = headerY - gap - QuickChecklistMetrics.progressHeight
        progressTrack.frame = NSRect(
            x: pad,
            y: progressY,
            width: innerWidth,
            height: QuickChecklistMetrics.progressHeight
        )
        let fillW = (innerWidth * CGFloat(min(max(lastProgressFraction, 0.0), 1.0))).rounded()
        progressFill.frame = NSRect(
            x: 0,
            y: 0,
            width: fillW,
            height: QuickChecklistMetrics.progressHeight
        )

        // Input row: field + Add button.
        let inputY = progressY - rowGap - QuickChecklistMetrics.inputHeight
        let addX = bounds.width - pad - QuickChecklistMetrics.addButtonWidth
        addButton.frame = NSRect(
            x: addX,
            y: inputY,
            width: QuickChecklistMetrics.addButtonWidth,
            height: QuickChecklistMetrics.inputHeight
        )
        inputField.frame = NSRect(
            x: pad,
            y: inputY,
            width: max(0, addX - gap - pad),
            height: QuickChecklistMetrics.inputHeight
        )

        // Footer bar: Clear Done + Copy MD.
        let footerY = pad
        let copyX = bounds.width - pad - QuickChecklistMetrics.copyButtonWidth
        copyButton.frame = NSRect(
            x: copyX,
            y: footerY,
            width: QuickChecklistMetrics.copyButtonWidth,
            height: QuickChecklistMetrics.buttonHeight
        )
        clearDoneButton.frame = NSRect(
            x: pad,
            y: footerY,
            width: QuickChecklistMetrics.clearButtonWidth,
            height: QuickChecklistMetrics.buttonHeight
        )

        // Middle scrollable list area.
        let listBottom = footerY + QuickChecklistMetrics.footerHeight + rowGap
        let listHeight = max(0, inputY - rowGap - listBottom)
        scrollView.frame = NSRect(x: pad, y: listBottom, width: innerWidth, height: listHeight)

        let rowH = QuickChecklistMetrics.rowHeight
        let contentH =
            rowViews.isEmpty
            ? listHeight
            : max(listHeight, CGFloat(rowViews.count) * (rowH + gap) - gap)
        documentView.frame = NSRect(x: 0, y: 0, width: innerWidth, height: contentH)
        for (index, row) in rowViews.enumerated() {
            row.frame = NSRect(x: 0, y: CGFloat(index) * (rowH + gap), width: innerWidth, height: rowH)
        }

        let emptyY =
            listBottom
            + ((listHeight - QuickChecklistMetrics.emptyLabelHeight) / QuickChecklistMetrics.halfDivisor)
            .rounded()
        emptyLabel.frame = NSRect(
            x: pad,
            y: emptyY,
            width: innerWidth,
            height: QuickChecklistMetrics.emptyLabelHeight
        )
    }

    @objc private func handleSubmitInput() {
        let raw = inputField.stringValue
        guard QuickChecklistModel.normalizeText(raw) != nil else { return }
        inputField.stringValue = ""
        onAddItem?(raw)
    }

    @objc private func handleClearCompleted() { onClearCompleted?() }
    @objc private func handleCopyMarkdown() { onCopyMarkdown?() }
    @objc private func handleClose() { onClose?() }
}

/// Live driver owning lazy `QuickChecklistOverlayPanel`.
/// Holds `panel == nil`, zero timers, and zero CPU while hidden.
@MainActor
public final class LiveQuickChecklistDriver: QuickChecklistDriver {
    public private(set) var panel: QuickChecklistOverlayPanel?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool

    public var onAddItem: (@MainActor (String) -> Void)?
    public var onToggleItem: (@MainActor (UUID) -> Void)?
    public var onRemoveItem: (@MainActor (UUID) -> Void)?
    public var onMoveItem: (@MainActor (UUID, QuickChecklistMoveDirection) -> Void)?
    public var onClearCompleted: (@MainActor () -> Void)?
    public var onCopyMarkdown: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
    }

    public func showOrUpdate(snapshot: QuickChecklistSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        ensurePanel().showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        panel?.tearDown()
        panel = nil
    }

    public func tearDown() {
        hide()
    }

    private func ensurePanel() -> QuickChecklistOverlayPanel {
        if let panel {
            return panel
        }
        let created = QuickChecklistOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onAddItem = { [weak self] text in self?.onAddItem?(text) }
        created.onToggleItem = { [weak self] id in self?.onToggleItem?(id) }
        created.onRemoveItem = { [weak self] id in self?.onRemoveItem?(id) }
        created.onMoveItem = { [weak self] id, dir in self?.onMoveItem?(id, dir) }
        created.onClearCompleted = { [weak self] in self?.onClearCompleted?() }
        created.onCopyMarkdown = { [weak self] in self?.onCopyMarkdown?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites without windows.
@MainActor
public final class RecordingQuickChecklistDriver: QuickChecklistDriver {
    public private(set) var isShown = false
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: QuickChecklistSnapshot?

    public var onAddItem: (@MainActor (String) -> Void)?
    public var onToggleItem: (@MainActor (UUID) -> Void)?
    public var onRemoveItem: (@MainActor (UUID) -> Void)?
    public var onMoveItem: (@MainActor (UUID, QuickChecklistMoveDirection) -> Void)?
    public var onClearCompleted: (@MainActor () -> Void)?
    public var onCopyMarkdown: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: QuickChecklistSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
    }

    public func hide() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        isShown = false
        tearDownCount += 1
    }
}

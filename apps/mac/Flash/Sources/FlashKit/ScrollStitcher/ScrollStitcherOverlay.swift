import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the Scrolling Capture Stitcher HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero panels and zero timers.
@MainActor
public final class ScrollStitcherOverlayPanel: NSPanel {
    private let contentViewBox: ScrollStitcherContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedFrameCount: Int {
        contentViewBox.renderedFrameCount
    }

    public var onAddClipboard: (@MainActor () -> Void)? {
        get { contentViewBox.onAddClipboard }
        set { contentViewBox.onAddClipboard = newValue }
    }

    public var onAddFiles: (@MainActor () -> Void)? {
        get { contentViewBox.onAddFiles }
        set { contentViewBox.onAddFiles = newValue }
    }

    public var onDropFilePaths: (@MainActor ([String]) -> Void)? {
        get { contentViewBox.onDropFilePaths }
        set { contentViewBox.onDropFilePaths = newValue }
    }

    public var onCaptureAreaFrame: (@MainActor () -> Void)? {
        get { contentViewBox.onCaptureAreaFrame }
        set { contentViewBox.onCaptureAreaFrame = newValue }
    }

    public var onAutoScrollWindow: (@MainActor () -> Void)? {
        get { contentViewBox.onAutoScrollWindow }
        set { contentViewBox.onAutoScrollWindow = newValue }
    }

    public var onMoveFrame: (@MainActor (Int, Bool) -> Void)? {
        get { contentViewBox.onMoveFrame }
        set { contentViewBox.onMoveFrame = newValue }
    }

    public var onDeleteFrame: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onDeleteFrame }
        set { contentViewBox.onDeleteFrame = newValue }
    }

    public var onSelectIndex: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onSelectIndex }
        set { contentViewBox.onSelectIndex = newValue }
    }

    public var onAdjustOverlap: (@MainActor (Int, Int) -> Void)? {
        get { contentViewBox.onAdjustOverlap }
        set { contentViewBox.onAdjustOverlap = newValue }
    }

    public var onAdjustStickyHeader: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onAdjustStickyHeader }
        set { contentViewBox.onAdjustStickyHeader = newValue }
    }

    public var onAdjustStickyFooter: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onAdjustStickyFooter }
        set { contentViewBox.onAdjustStickyFooter = newValue }
    }

    public var onCopyStitched: (@MainActor () -> Void)? {
        get { contentViewBox.onCopyStitched }
        set { contentViewBox.onCopyStitched = newValue }
    }

    public var onSaveStitched: (@MainActor () -> Void)? {
        get { contentViewBox.onSaveStitched }
        set { contentViewBox.onSaveStitched = newValue }
    }

    public var onClear: (@MainActor () -> Void)? {
        get { contentViewBox.onClear }
        set { contentViewBox.onClear = newValue }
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
            width: ScrollStitcherMetrics.panelWidth,
            height: ScrollStitcherMetrics.panelHeight
        )
        self.contentViewBox = ScrollStitcherContentView(frame: initialRect)
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = false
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
        setAccessibilityIdentifier("flash.scrollstitcher.panel")
        setAccessibilityLabel("Scrolling Capture Stitcher")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: ScrollStitcherSnapshot) {
        if !hasPositioned {
            setFrame(Self.centeredFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        contentViewBox.frame = NSRect(origin: .zero, size: frame.size)
        contentViewBox.render(snapshot: snapshot)
        if !isShown {
            isShown = true
            if ordersOnScreen {
                makeKeyAndOrderFront(nil)
            }
        }
    }

    public func hidePanel() {
        isShown = false
        hasPositioned = false
        if ordersOnScreen {
            orderOut(nil)
        }
    }

    public override func cancelOperation(_ sender: Any?) {
        onClose?()
    }

    public override func keyDown(with event: NSEvent) {
        if event.keyCode == ScrollStitcherMetrics.escapeKeyCode {
            onClose?()
            return
        }
        super.keyDown(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.keyCode == ScrollStitcherMetrics.escapeKeyCode {
            onClose?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = ScrollStitcherMetrics.panelWidth
        let height = ScrollStitcherMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / ScrollStitcherMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / ScrollStitcherMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: ScrollStitcherMetrics.fallbackScreenWidth,
            height: ScrollStitcherMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class ScrollStitcherContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "Scrolling Capture Stitcher")
    private let outputMetaLabel = NSTextField(labelWithString: "")
    private let closeButton = NSButton()
    private let dropZone = ScrollStitcherDropZoneView()
    private let autoScrollButton = NSButton()
    private let addClipButton = NSButton()
    private let addFilesButton = NSButton()
    private let captureButton = NSButton()
    private let clearButton = NSButton()
    private let headerCropLabel = NSTextField(labelWithString: "Header: 0px")
    private let headerMinusButton = NSButton()
    private let headerPlusButton = NSButton()
    private let footerCropLabel = NSTextField(labelWithString: "Footer: 0px")
    private let footerMinusButton = NSButton()
    private let footerPlusButton = NSButton()
    private let scrollView = NSScrollView()
    private let rowsContainer = FlippedStitcherListView()
    private let emptyLabel = NSTextField(
        labelWithString: "Click Auto-Scroll Window for a full-page capture, or drop screenshots above"
    )
    private let copyButton = NSButton()
    private let saveButton = NSButton()
    private let footerLabel = NSTextField(labelWithString: "")
    private var rowViews: [ScrollStitcherRowView] = []

    var onAddClipboard: (@MainActor () -> Void)?
    var onAddFiles: (@MainActor () -> Void)?
    var onDropFilePaths: (@MainActor ([String]) -> Void)?
    var onCaptureAreaFrame: (@MainActor () -> Void)?
    var onAutoScrollWindow: (@MainActor () -> Void)?
    var onMoveFrame: (@MainActor (Int, Bool) -> Void)?
    var onDeleteFrame: (@MainActor (Int) -> Void)?
    var onSelectIndex: (@MainActor (Int) -> Void)?
    var onAdjustOverlap: (@MainActor (Int, Int) -> Void)?
    var onAdjustStickyHeader: (@MainActor (Int) -> Void)?
    var onAdjustStickyFooter: (@MainActor (Int) -> Void)?
    var onCopyStitched: (@MainActor () -> Void)?
    var onSaveStitched: (@MainActor () -> Void)?
    var onClear: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedFrameCount: Int {
        rowViews.count
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = ScrollStitcherMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = ScrollStitcherMetrics.borderWidth

        configureHeader()
        configureDropAndToolbar()
        configureStickyControls()
        configureList()
        configureExportAndFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: ScrollStitcherSnapshot) {
        if snapshot.frames.isEmpty {
            outputMetaLabel.stringValue = "0 / \(ScrollStitcherMetrics.maxFrames) frames"
        } else {
            let clampedTag = snapshot.wasHeightClamped ? " (clamped)" : ""
            outputMetaLabel.stringValue =
                "\(snapshot.frames.count) frames \u{00B7} \(snapshot.estimatedWidth)\u{00D7}\(snapshot.estimatedHeight)px\(clampedTag)"
        }
        headerCropLabel.stringValue = "Header: \(snapshot.stickyHeaderPx)px"
        footerCropLabel.stringValue = "Footer: \(snapshot.stickyFooterPx)px"

        let hasFrames = !snapshot.frames.isEmpty
        autoScrollButton.title = snapshot.isAutoScrolling ? "Stop Auto-Scroll" : "Auto-Scroll Window"
        addClipButton.isEnabled = !snapshot.isAutoScrolling
        addFilesButton.isEnabled = !snapshot.isAutoScrolling
        captureButton.isEnabled = !snapshot.isAutoScrolling
        clearButton.isEnabled = hasFrames && !snapshot.isAutoScrolling
        copyButton.isEnabled = hasFrames && !snapshot.isAutoScrolling
        saveButton.isEnabled = hasFrames && !snapshot.isAutoScrolling

        rebuildRows(snapshot: snapshot)

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue = "Click Auto-Scroll Window to capture a full page automatically \u{00B7} Esc Close"
        }

        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func layout() {
        super.layout()
        let pad = ScrollStitcherMetrics.panelPadding
        let gap = ScrollStitcherMetrics.itemGap
        let secGap = ScrollStitcherMetrics.sectionGap
        let half = ScrollStitcherMetrics.halfDivisor
        let contentW = max(0, bounds.width - pad * half)

        let headerY = bounds.height - pad - ScrollStitcherMetrics.headerHeight
        let closeSide = ScrollStitcherMetrics.closeButtonSize
        closeButton.frame = NSRect(
            x: bounds.width - pad - closeSide,
            y: headerY + ((ScrollStitcherMetrics.headerHeight - closeSide) / half).rounded(),
            width: closeSide,
            height: closeSide
        )
        let titleW = contentW / half
        headerLabel.frame = NSRect(x: pad, y: headerY, width: titleW, height: ScrollStitcherMetrics.headerHeight)
        let metaX = pad + titleW + gap
        outputMetaLabel.frame = NSRect(
            x: metaX,
            y: headerY + ((ScrollStitcherMetrics.headerHeight - ScrollStitcherMetrics.subtitleHeight) / half).rounded(),
            width: max(0, closeButton.frame.minX - metaX - gap),
            height: ScrollStitcherMetrics.subtitleHeight
        )

        let dropY = headerY - secGap - ScrollStitcherMetrics.dropZoneHeight
        dropZone.frame = NSRect(x: pad, y: dropY, width: contentW, height: ScrollStitcherMetrics.dropZoneHeight)

        let toolbarY = dropY - secGap - ScrollStitcherMetrics.toolbarHeight
        layoutToolbar(x: pad, y: toolbarY)

        let stickyY = toolbarY - secGap - ScrollStitcherMetrics.stickyBarHeight
        layoutStickyBar(x: pad, y: stickyY)

        footerLabel.frame = NSRect(x: pad, y: pad, width: contentW, height: ScrollStitcherMetrics.footerHeight)
        let exportY = pad + ScrollStitcherMetrics.footerHeight + secGap
        layoutExportBar(x: pad, y: exportY)

        let listBottom = exportY + ScrollStitcherMetrics.exportBarHeight + secGap
        let listTop = stickyY - secGap
        let listHeight = max(0, listTop - listBottom)
        scrollView.frame = NSRect(x: pad, y: listBottom, width: contentW, height: listHeight)
        let emptyY = listBottom + ((listHeight - ScrollStitcherMetrics.titleHeight) / half).rounded()
        emptyLabel.frame = NSRect(x: pad, y: emptyY, width: contentW, height: ScrollStitcherMetrics.titleHeight)

        layoutRows(in: contentW)
    }

    private func configureHeader() {
        headerLabel.font = ScrollStitcherMetrics.headerFont
        headerLabel.textColor = ScrollStitcherMetrics.primaryTextColor
        addSubview(headerLabel)

        outputMetaLabel.font = ScrollStitcherMetrics.subtitleFont
        outputMetaLabel.textColor = ScrollStitcherMetrics.secondaryTextColor
        outputMetaLabel.alignment = .right
        addSubview(outputMetaLabel)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = ScrollStitcherMetrics.actionButtonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(ScrollStitcherMetrics.closeSymbolConfig)
        closeButton.contentTintColor = ScrollStitcherMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleCloseClick)
        addSubview(closeButton)
    }

    private func configureDropAndToolbar() {
        dropZone.onDropPaths = { [weak self] paths in self?.onDropFilePaths?(paths) }
        addSubview(dropZone)

        configureButton(autoScrollButton, title: "Auto-Scroll Window", action: #selector(handleAutoScroll))
        configureButton(captureButton, title: "Capture Area", action: #selector(handleCapture))
        configureButton(addClipButton, title: "Clipboard", action: #selector(handleAddClip))
        configureButton(addFilesButton, title: "Files...", action: #selector(handleAddFiles))
        configureButton(clearButton, title: "Clear", action: #selector(handleClear))
    }

    private func configureStickyControls() {
        for label in [headerCropLabel, footerCropLabel] {
            label.font = ScrollStitcherMetrics.subtitleFont
            label.textColor = ScrollStitcherMetrics.secondaryTextColor
            addSubview(label)
        }
        configureButton(headerMinusButton, title: "-", action: #selector(handleHeaderMinus))
        configureButton(headerPlusButton, title: "+", action: #selector(handleHeaderPlus))
        configureButton(footerMinusButton, title: "-", action: #selector(handleFooterMinus))
        configureButton(footerPlusButton, title: "+", action: #selector(handleFooterPlus))
    }

    private func configureList() {
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.documentView = rowsContainer
        addSubview(scrollView)

        emptyLabel.font = ScrollStitcherMetrics.emptyStateFont
        emptyLabel.textColor = ScrollStitcherMetrics.secondaryTextColor
        emptyLabel.alignment = .center
        addSubview(emptyLabel)
    }

    private func configureExportAndFooter() {
        configureButton(copyButton, title: "Copy Stitched PNG", action: #selector(handleCopyStitched))
        configureButton(saveButton, title: "Save PNG...", action: #selector(handleSaveStitched))

        footerLabel.font = ScrollStitcherMetrics.footerFont
        footerLabel.textColor = ScrollStitcherMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func configureButton(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = ScrollStitcherMetrics.actionButtonCornerRadius
        button.font = ScrollStitcherMetrics.buttonFont
        button.title = title
        button.target = self
        button.action = action
        addSubview(button)
    }

    private func applyColors() {
        layer?.backgroundColor = ScrollStitcherMetrics.panelBackground(for: self)
        layer?.borderColor = ScrollStitcherMetrics.panelBorder(for: self)
        let btnBg = ScrollStitcherMetrics.buttonBackground(for: self)
        for button in [
            closeButton, addClipButton, addFilesButton, captureButton, clearButton,
            headerMinusButton, headerPlusButton, footerMinusButton, footerPlusButton,
        ] {
            button.layer?.backgroundColor = btnBg
            button.contentTintColor = ScrollStitcherMetrics.primaryTextColor
        }
        autoScrollButton.layer?.backgroundColor = ScrollStitcherMetrics.accentButtonBackground
        autoScrollButton.contentTintColor = ScrollStitcherMetrics.accentTextColor
        copyButton.layer?.backgroundColor = ScrollStitcherMetrics.accentButtonBackground
        copyButton.contentTintColor = ScrollStitcherMetrics.accentTextColor
        saveButton.layer?.backgroundColor = btnBg
        saveButton.contentTintColor = ScrollStitcherMetrics.primaryTextColor
    }

    private func layoutToolbar(x startX: CGFloat, y: CGFloat) {
        let h = ScrollStitcherMetrics.actionButtonHeight
        let gap = ScrollStitcherMetrics.itemGap
        var x = startX
        autoScrollButton.frame = NSRect(x: x, y: y, width: ScrollStitcherMetrics.autoScrollButtonWidth, height: h)
        x += ScrollStitcherMetrics.autoScrollButtonWidth + gap
        captureButton.frame = NSRect(x: x, y: y, width: ScrollStitcherMetrics.captureButtonWidth, height: h)
        x += ScrollStitcherMetrics.captureButtonWidth + gap
        addClipButton.frame = NSRect(x: x, y: y, width: ScrollStitcherMetrics.addClipButtonWidth, height: h)
        x += ScrollStitcherMetrics.addClipButtonWidth + gap
        addFilesButton.frame = NSRect(x: x, y: y, width: ScrollStitcherMetrics.addFilesButtonWidth, height: h)
        x += ScrollStitcherMetrics.addFilesButtonWidth + gap
        clearButton.frame = NSRect(x: x, y: y, width: ScrollStitcherMetrics.clearButtonWidth, height: h)
    }

    private func layoutStickyBar(x startX: CGFloat, y: CGFloat) {
        let half = ScrollStitcherMetrics.halfDivisor
        let smallW = ScrollStitcherMetrics.smallButtonWidth
        let smallH = ScrollStitcherMetrics.smallButtonHeight
        let btnY = y + ((ScrollStitcherMetrics.stickyBarHeight - smallH) / half).rounded()
        let lblY = y + ((ScrollStitcherMetrics.stickyBarHeight - ScrollStitcherMetrics.subtitleHeight) / half).rounded()
        let gap = ScrollStitcherMetrics.smallGap
        var x = startX

        headerCropLabel.frame = NSRect(
            x: x, y: lblY, width: ScrollStitcherMetrics.stickyLabelWidth, height: ScrollStitcherMetrics.subtitleHeight
        )
        x += ScrollStitcherMetrics.stickyLabelWidth + gap
        headerMinusButton.frame = NSRect(x: x, y: btnY, width: smallW, height: smallH)
        x += smallW + gap
        headerPlusButton.frame = NSRect(x: x, y: btnY, width: smallW, height: smallH)
        x += smallW + ScrollStitcherMetrics.panelPadding

        footerCropLabel.frame = NSRect(
            x: x, y: lblY, width: ScrollStitcherMetrics.stickyLabelWidth, height: ScrollStitcherMetrics.subtitleHeight
        )
        x += ScrollStitcherMetrics.stickyLabelWidth + gap
        footerMinusButton.frame = NSRect(x: x, y: btnY, width: smallW, height: smallH)
        x += smallW + gap
        footerPlusButton.frame = NSRect(x: x, y: btnY, width: smallW, height: smallH)
    }

    private func layoutExportBar(x startX: CGFloat, y: CGFloat) {
        let h = ScrollStitcherMetrics.actionButtonHeight
        copyButton.frame = NSRect(x: startX, y: y, width: ScrollStitcherMetrics.copyButtonWidth, height: h)
        saveButton.frame = NSRect(
            x: startX + ScrollStitcherMetrics.copyButtonWidth + ScrollStitcherMetrics.itemGap,
            y: y,
            width: ScrollStitcherMetrics.saveButtonWidth,
            height: h
        )
    }

    private func rebuildRows(snapshot: ScrollStitcherSnapshot) {
        for view in rowViews {
            view.removeFromSuperview()
        }
        rowViews.removeAll(keepingCapacity: true)

        if snapshot.frames.isEmpty {
            scrollView.isHidden = true
            emptyLabel.isHidden = false
            return
        }

        scrollView.isHidden = false
        emptyLabel.isHidden = true
        for frame in snapshot.frames {
            let row = ScrollStitcherRowView(
                summary: frame,
                totalCount: snapshot.frames.count,
                isSelected: frame.index == snapshot.selectedIndex
            )
            row.onSelect = { [weak self] in self?.onSelectIndex?(frame.index) }
            row.onMoveUp = { [weak self] in self?.onMoveFrame?(frame.index, true) }
            row.onMoveDown = { [weak self] in self?.onMoveFrame?(frame.index, false) }
            row.onNudgeOverlap = { [weak self] delta in self?.onAdjustOverlap?(frame.index, delta) }
            row.onDelete = { [weak self] in self?.onDeleteFrame?(frame.index) }
            rowsContainer.addSubview(row)
            rowViews.append(row)
        }
    }

    private func layoutRows(in width: CGFloat) {
        guard !rowViews.isEmpty else {
            rowsContainer.frame = .zero
            return
        }
        let totalHeight =
            CGFloat(rowViews.count) * ScrollStitcherMetrics.rowHeight
            + CGFloat(max(0, rowViews.count - 1)) * ScrollStitcherMetrics.rowGap
        rowsContainer.frame = NSRect(x: 0, y: 0, width: width, height: totalHeight)
        for (idx, row) in rowViews.enumerated() {
            let y = CGFloat(idx) * (ScrollStitcherMetrics.rowHeight + ScrollStitcherMetrics.rowGap)
            row.frame = NSRect(x: 0, y: y, width: width, height: ScrollStitcherMetrics.rowHeight)
        }
    }

    @objc private func handleAutoScroll() { onAutoScrollWindow?() }
    @objc private func handleAddClip() { onAddClipboard?() }
    @objc private func handleAddFiles() { onAddFiles?() }
    @objc private func handleCapture() { onCaptureAreaFrame?() }
    @objc private func handleClear() { onClear?() }
    @objc private func handleHeaderMinus() { onAdjustStickyHeader?(-ScrollStitcherMetrics.stickyStepPx) }
    @objc private func handleHeaderPlus() { onAdjustStickyHeader?(ScrollStitcherMetrics.stickyStepPx) }
    @objc private func handleFooterMinus() { onAdjustStickyFooter?(-ScrollStitcherMetrics.stickyStepPx) }
    @objc private func handleFooterPlus() { onAdjustStickyFooter?(ScrollStitcherMetrics.stickyStepPx) }
    @objc private func handleCopyStitched() { onCopyStitched?() }
    @objc private func handleSaveStitched() { onSaveStitched?() }
    @objc private func handleCloseClick() { onClose?() }
}

@MainActor
private final class FlippedStitcherListView: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
private final class ScrollStitcherDropZoneView: NSView {
    private let label = NSTextField(labelWithString: "Drop PNG / JPEG / TIFF / HEIC screenshots here to append frames")
    private var isHighlighted = false

    var onDropPaths: (@MainActor ([String]) -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = ScrollStitcherMetrics.dropZoneCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = ScrollStitcherMetrics.dropBorderWidth
        registerForDraggedTypes([.fileURL])

        label.font = ScrollStitcherMetrics.subtitleFont
        label.textColor = ScrollStitcherMetrics.secondaryTextColor
        label.alignment = .center
        label.lineBreakMode = .byTruncatingTail
        addSubview(label)
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func layout() {
        super.layout()
        let padX = ScrollStitcherMetrics.dropZonePadX
        let h = ScrollStitcherMetrics.subtitleHeight
        let y = ((bounds.height - h) / ScrollStitcherMetrics.halfDivisor).rounded()
        let labelW = max(0, bounds.width - padX * ScrollStitcherMetrics.halfDivisor)
        label.frame = NSRect(x: padX, y: y, width: labelW, height: h)
    }

    override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
        guard !extractPaths(from: sender).isEmpty else { return [] }
        isHighlighted = true
        applyColors()
        return .copy
    }

    override func draggingExited(_ sender: (any NSDraggingInfo)?) {
        isHighlighted = false
        applyColors()
    }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        isHighlighted = false
        applyColors()
        let paths = extractPaths(from: sender)
        guard !paths.isEmpty else { return false }
        onDropPaths?(paths)
        return true
    }

    private func extractPaths(from sender: any NSDraggingInfo) -> [String] {
        guard let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL] else {
            return []
        }
        return urls.filter(\.isFileURL).map { $0.path(percentEncoded: false) }
    }

    private func applyColors() {
        layer?.backgroundColor = ScrollStitcherMetrics.dropZoneBackground(highlighted: isHighlighted, for: self)
        layer?.borderColor = ScrollStitcherMetrics.dropZoneBorder(highlighted: isHighlighted, for: self)
    }
}

@MainActor
private final class ScrollStitcherRowView: NSView {
    private let summary: ScrollStitcherFrameSummary
    private let totalCount: Int
    private let isSelected: Bool
    private let titleLabel = NSTextField(labelWithString: "")
    private let detailLabel = NSTextField(labelWithString: "")
    private let overlapPill = NSTextField(labelWithString: "")
    private let confidencePill = NSTextField(labelWithString: "")
    private let nudgeMinusButton = NSButton()
    private let nudgePlusButton = NSButton()
    private let upButton = NSButton()
    private let downButton = NSButton()
    private let deleteButton = NSButton()

    var onSelect: (@MainActor () -> Void)?
    var onMoveUp: (@MainActor () -> Void)?
    var onMoveDown: (@MainActor () -> Void)?
    var onNudgeOverlap: (@MainActor (Int) -> Void)?
    var onDelete: (@MainActor () -> Void)?

    init(summary: ScrollStitcherFrameSummary, totalCount: Int, isSelected: Bool) {
        self.summary = summary
        self.totalCount = totalCount
        self.isSelected = isSelected
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = ScrollStitcherMetrics.rowCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth =
            isSelected ? ScrollStitcherMetrics.selectedBorderWidth : ScrollStitcherMetrics.borderWidth

        configureContent()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    override var isFlipped: Bool { true }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func mouseDown(with event: NSEvent) {
        onSelect?()
    }

    override func layout() {
        super.layout()
        let padX = ScrollStitcherMetrics.rowPadX
        let gap = ScrollStitcherMetrics.smallGap
        let half = ScrollStitcherMetrics.halfDivisor
        let btnW = ScrollStitcherMetrics.smallButtonWidth
        let btnH = ScrollStitcherMetrics.smallButtonHeight
        let btnY = ((bounds.height - btnH) / half).rounded()
        let pillH = ScrollStitcherMetrics.pillHeight
        let pillY = ((bounds.height - pillH) / half).rounded()

        var rightEdge = bounds.width - padX
        rightEdge -= btnW
        deleteButton.frame = NSRect(x: rightEdge, y: btnY, width: btnW, height: btnH)
        rightEdge -= gap

        rightEdge -= btnW
        downButton.frame = NSRect(x: rightEdge, y: btnY, width: btnW, height: btnH)
        rightEdge -= gap

        rightEdge -= btnW
        upButton.frame = NSRect(x: rightEdge, y: btnY, width: btnW, height: btnH)
        rightEdge -= ScrollStitcherMetrics.itemGap

        if summary.index > 0 {
            let nudgeW = ScrollStitcherMetrics.nudgeButtonWidth
            rightEdge -= nudgeW
            nudgePlusButton.frame = NSRect(x: rightEdge, y: btnY, width: nudgeW, height: btnH)
            rightEdge -= gap

            rightEdge -= nudgeW
            nudgeMinusButton.frame = NSRect(x: rightEdge, y: btnY, width: nudgeW, height: btnH)
            rightEdge -= ScrollStitcherMetrics.itemGap

            let confW = ScrollStitcherMetrics.confidencePillWidth
            rightEdge -= confW
            confidencePill.frame = NSRect(x: rightEdge, y: pillY, width: confW, height: pillH)
            rightEdge -= gap

            let ovW = ScrollStitcherMetrics.overlapPillWidth
            rightEdge -= ovW
            overlapPill.frame = NSRect(x: rightEdge, y: pillY, width: ovW, height: pillH)
            rightEdge -= ScrollStitcherMetrics.itemGap
        }

        let textW = max(0, rightEdge - padX)
        let stackH =
            ScrollStitcherMetrics.titleHeight + ScrollStitcherMetrics.smallGap + ScrollStitcherMetrics.subtitleHeight
        let stackY = ((bounds.height - stackH) / half).rounded()
        titleLabel.frame = NSRect(x: padX, y: stackY, width: textW, height: ScrollStitcherMetrics.titleHeight)
        detailLabel.frame = NSRect(
            x: padX,
            y: stackY + ScrollStitcherMetrics.titleHeight + ScrollStitcherMetrics.smallGap,
            width: textW,
            height: ScrollStitcherMetrics.subtitleHeight
        )
    }

    private func configureContent() {
        titleLabel.font = ScrollStitcherMetrics.rowTitleFont
        titleLabel.textColor = ScrollStitcherMetrics.primaryTextColor
        titleLabel.stringValue = "Frame #\(summary.index + 1) \u{00B7} \(summary.sourceKind.label)"
        addSubview(titleLabel)

        detailLabel.font = ScrollStitcherMetrics.subtitleFont
        detailLabel.textColor = ScrollStitcherMetrics.secondaryTextColor
        detailLabel.stringValue = "\(summary.width)\u{00D7}\(summary.height) px"
        addSubview(detailLabel)

        for pill in [overlapPill, confidencePill] {
            pill.wantsLayer = true
            pill.layer?.cornerRadius = ScrollStitcherMetrics.pillCornerRadius
            pill.layer?.masksToBounds = true
            pill.font = ScrollStitcherMetrics.pillFont
            pill.alignment = .center
            pill.isHidden = summary.index == 0
            addSubview(pill)
        }
        overlapPill.stringValue = "-\(summary.effectiveOverlapPx) px"
        confidencePill.stringValue = "\(summary.confidencePercent)%"

        configureRowButton(nudgeMinusButton, title: "-4", action: #selector(handleNudgeMinus))
        configureRowButton(nudgePlusButton, title: "+4", action: #selector(handleNudgePlus))
        nudgeMinusButton.isHidden = summary.index == 0
        nudgePlusButton.isHidden = summary.index == 0

        configureRowButton(upButton, title: "\u{2191}", action: #selector(handleUp))
        configureRowButton(downButton, title: "\u{2193}", action: #selector(handleDown))
        configureRowButton(deleteButton, title: "\u{00D7}", action: #selector(handleDelete))
        upButton.isEnabled = summary.index > 0
        downButton.isEnabled = summary.index < totalCount - 1
    }

    private func configureRowButton(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = ScrollStitcherMetrics.actionButtonCornerRadius
        button.font = ScrollStitcherMetrics.buttonFont
        button.title = title
        button.target = self
        button.action = action
        addSubview(button)
    }

    private func applyColors() {
        layer?.backgroundColor = ScrollStitcherMetrics.rowBackground(selected: isSelected, for: self)
        layer?.borderColor = ScrollStitcherMetrics.rowBorder(selected: isSelected, for: self)
        overlapPill.layer?.backgroundColor = ScrollStitcherMetrics.overlapPillBackground
        overlapPill.textColor = ScrollStitcherMetrics.overlapTextColor
        confidencePill.layer?.backgroundColor =
            ScrollStitcherMetrics.confidencePillBackground(percent: summary.confidencePercent)
        confidencePill.textColor =
            ScrollStitcherMetrics.confidenceTextColor(percent: summary.confidencePercent)

        let btnBg = ScrollStitcherMetrics.buttonBackground(for: self)
        for button in [nudgeMinusButton, nudgePlusButton, upButton, downButton, deleteButton] {
            button.layer?.backgroundColor = btnBg
            button.contentTintColor = ScrollStitcherMetrics.primaryTextColor
        }
        deleteButton.contentTintColor = ScrollStitcherMetrics.dangerTextColor
    }

    @objc private func handleNudgeMinus() { onNudgeOverlap?(-ScrollStitcherMetrics.manualOverlapStepPx) }
    @objc private func handleNudgePlus() { onNudgeOverlap?(ScrollStitcherMetrics.manualOverlapStepPx) }
    @objc private func handleUp() { onMoveUp?() }
    @objc private func handleDown() { onMoveDown?() }
    @objc private func handleDelete() { onDelete?() }
}

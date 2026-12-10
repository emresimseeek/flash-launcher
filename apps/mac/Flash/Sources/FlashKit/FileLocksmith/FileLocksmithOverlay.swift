import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the File Locksmith HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero panels and zero timers.
@MainActor
public final class FileLocksmithOverlayPanel: NSPanel {
    private let contentViewBox: FileLocksmithContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedRowCount: Int {
        contentViewBox.renderedRowCount
    }

    public var onPickTarget: (@MainActor () -> Void)? {
        get { contentViewBox.onPickTarget }
        set { contentViewBox.onPickTarget = newValue }
    }

    public var onDropTargetPath: (@MainActor (String) -> Void)? {
        get { contentViewBox.onDropTargetPath }
        set { contentViewBox.onDropTargetPath = newValue }
    }

    public var onPastePath: (@MainActor () -> Void)? {
        get { contentViewBox.onPastePath }
        set { contentViewBox.onPastePath = newValue }
    }

    public var onRefresh: (@MainActor () -> Void)? {
        get { contentViewBox.onRefresh }
        set { contentViewBox.onRefresh = newValue }
    }

    public var onGracefulQuit: (@MainActor (Int32) -> Void)? {
        get { contentViewBox.onGracefulQuit }
        set { contentViewBox.onGracefulQuit = newValue }
    }

    public var onForceQuit: (@MainActor (Int32) -> Void)? {
        get { contentViewBox.onForceQuit }
        set { contentViewBox.onForceQuit = newValue }
    }

    public var onCancelForceQuit: (@MainActor () -> Void)? {
        get { contentViewBox.onCancelForceQuit }
        set { contentViewBox.onCancelForceQuit = newValue }
    }

    public var onRevealTarget: (@MainActor () -> Void)? {
        get { contentViewBox.onRevealTarget }
        set { contentViewBox.onRevealTarget = newValue }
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
            width: FileLocksmithMetrics.panelWidth,
            height: FileLocksmithMetrics.panelHeight
        )
        self.contentViewBox = FileLocksmithContentView(frame: initialRect)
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
        setAccessibilityIdentifier("flash.filelocksmith.panel")
        setAccessibilityLabel("File Locksmith")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: FileLocksmithSnapshot) {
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
        if handleKeyEvent(event) {
            return
        }
        super.keyDown(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if handleKeyEvent(event) {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    private func handleKeyEvent(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if event.keyCode == FileLocksmithMetrics.escapeKeyCode {
            onClose?()
            return true
        }
        if event.keyCode == FileLocksmithMetrics.refreshKeyCode, flags.isEmpty {
            onRefresh?()
            return true
        }
        if event.keyCode == FileLocksmithMetrics.pasteKeyCode, flags == .command {
            onPastePath?()
            return true
        }
        return false
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = FileLocksmithMetrics.panelWidth
        let height = FileLocksmithMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / FileLocksmithMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / FileLocksmithMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: FileLocksmithMetrics.fallbackScreenWidth,
            height: FileLocksmithMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class FileLocksmithContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "File Locksmith")
    private let closeButton = NSButton()
    private let dropZone = FileLocksmithDropZoneView()
    private let chooseButton = NSButton()
    private let pasteButton = NSButton()
    private let refreshButton = NSButton()
    private let revealButton = NSButton()
    private let scrollView = NSScrollView()
    private let rowsContainer = FlippedLockListView()
    private let emptyLabel = NSTextField(labelWithString: "")
    private let footerLabel = NSTextField(labelWithString: "")
    private var rowViews: [FileLocksmithRowView] = []

    var onPickTarget: (@MainActor () -> Void)?
    var onDropTargetPath: (@MainActor (String) -> Void)?
    var onPastePath: (@MainActor () -> Void)?
    var onRefresh: (@MainActor () -> Void)?
    var onGracefulQuit: (@MainActor (Int32) -> Void)?
    var onForceQuit: (@MainActor (Int32) -> Void)?
    var onCancelForceQuit: (@MainActor () -> Void)?
    var onRevealTarget: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedRowCount: Int {
        rowViews.count
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = FileLocksmithMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = FileLocksmithMetrics.borderWidth

        configureHeader()
        configureDropZone()
        configureToolbar()
        configureList()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: FileLocksmithSnapshot) {
        dropZone.render(
            targetPath: snapshot.targetPath,
            displayName: snapshot.targetDisplayName,
            isDirectory: snapshot.isDirectory,
            scanState: snapshot.scanState
        )

        let hasTarget = snapshot.targetPath != nil
        refreshButton.isEnabled = hasTarget && snapshot.scanState != .scanning
        revealButton.isEnabled = hasTarget

        rebuildRows(snapshot: snapshot)

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue =
                "Drop file or folder \u{00B7} R Refresh \u{00B7} \u{2318}V Paste Path \u{00B7} Esc Close"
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
        let pad = FileLocksmithMetrics.panelPadding
        let contentW = max(0, bounds.width - pad * FileLocksmithMetrics.halfDivisor)

        let headerY = bounds.height - pad - FileLocksmithMetrics.headerHeight
        let closeSide = FileLocksmithMetrics.closeButtonSize
        closeButton.frame = NSRect(
            x: bounds.width - pad - closeSide,
            y: headerY + ((FileLocksmithMetrics.headerHeight - closeSide) / FileLocksmithMetrics.halfDivisor).rounded(),
            width: closeSide,
            height: closeSide
        )
        headerLabel.frame = NSRect(
            x: pad,
            y: headerY,
            width: max(0, closeButton.frame.minX - pad - FileLocksmithMetrics.itemGap),
            height: FileLocksmithMetrics.headerHeight
        )

        let dropY = headerY - FileLocksmithMetrics.sectionGap - FileLocksmithMetrics.dropZoneHeight
        dropZone.frame = NSRect(x: pad, y: dropY, width: contentW, height: FileLocksmithMetrics.dropZoneHeight)

        let toolbarY = dropY - FileLocksmithMetrics.itemGap - FileLocksmithMetrics.toolbarHeight
        layoutToolbar(x: pad, y: toolbarY)

        footerLabel.frame = NSRect(x: pad, y: pad, width: contentW, height: FileLocksmithMetrics.footerHeight)

        let listBottom = pad + FileLocksmithMetrics.footerHeight + FileLocksmithMetrics.sectionGap
        let listTop = toolbarY - FileLocksmithMetrics.sectionGap
        let listHeight = max(0, listTop - listBottom)
        scrollView.frame = NSRect(x: pad, y: listBottom, width: contentW, height: listHeight)
        let emptyY =
            listBottom
            + ((listHeight - FileLocksmithMetrics.titleHeight) / FileLocksmithMetrics.halfDivisor).rounded()
        emptyLabel.frame = NSRect(x: pad, y: emptyY, width: contentW, height: FileLocksmithMetrics.titleHeight)

        layoutRows(in: contentW)
    }

    private func configureHeader() {
        headerLabel.font = FileLocksmithMetrics.headerFont
        headerLabel.textColor = FileLocksmithMetrics.primaryTextColor
        addSubview(headerLabel)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = FileLocksmithMetrics.actionButtonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(FileLocksmithMetrics.closeSymbolConfig)
        closeButton.contentTintColor = FileLocksmithMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleCloseClick)
        addSubview(closeButton)
    }

    private func configureDropZone() {
        dropZone.onDropPath = { [weak self] path in self?.onDropTargetPath?(path) }
        addSubview(dropZone)
    }

    private func configureToolbar() {
        configureToolbarButton(chooseButton, title: "Choose File or Folder...", action: #selector(handleChooseClick))
        configureToolbarButton(pasteButton, title: "Paste Path", action: #selector(handlePasteClick))
        configureToolbarButton(refreshButton, title: "Refresh (R)", action: #selector(handleRefreshClick))
        configureToolbarButton(revealButton, title: "Reveal Target", action: #selector(handleRevealClick))
    }

    private func configureToolbarButton(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = FileLocksmithMetrics.toolbarButtonCornerRadius
        button.font = FileLocksmithMetrics.buttonFont
        button.contentTintColor = FileLocksmithMetrics.primaryTextColor
        button.title = title
        button.target = self
        button.action = action
        addSubview(button)
    }

    private func configureList() {
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.documentView = rowsContainer
        addSubview(scrollView)

        emptyLabel.font = FileLocksmithMetrics.emptyStateFont
        emptyLabel.textColor = FileLocksmithMetrics.secondaryTextColor
        emptyLabel.alignment = .center
        addSubview(emptyLabel)
    }

    private func configureFooter() {
        footerLabel.font = FileLocksmithMetrics.footerFont
        footerLabel.textColor = FileLocksmithMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = FileLocksmithMetrics.panelBackground(for: self)
        layer?.borderColor = FileLocksmithMetrics.panelBorder(for: self)
        let btnBg = FileLocksmithMetrics.buttonBackground(for: self)
        closeButton.layer?.backgroundColor = btnBg
        chooseButton.layer?.backgroundColor = btnBg
        pasteButton.layer?.backgroundColor = btnBg
        refreshButton.layer?.backgroundColor = btnBg
        revealButton.layer?.backgroundColor = btnBg
    }

    private func layoutToolbar(x startX: CGFloat, y: CGFloat) {
        let h = FileLocksmithMetrics.toolbarButtonHeight
        let gap = FileLocksmithMetrics.itemGap
        var x = startX
        chooseButton.frame = NSRect(x: x, y: y, width: FileLocksmithMetrics.chooseButtonWidth, height: h)
        x += FileLocksmithMetrics.chooseButtonWidth + gap
        pasteButton.frame = NSRect(x: x, y: y, width: FileLocksmithMetrics.pasteButtonWidth, height: h)
        x += FileLocksmithMetrics.pasteButtonWidth + gap
        refreshButton.frame = NSRect(x: x, y: y, width: FileLocksmithMetrics.refreshButtonWidth, height: h)
        x += FileLocksmithMetrics.refreshButtonWidth + gap
        revealButton.frame = NSRect(x: x, y: y, width: FileLocksmithMetrics.revealButtonWidth, height: h)
    }

    private func rebuildRows(snapshot: FileLocksmithSnapshot) {
        for view in rowViews {
            view.removeFromSuperview()
        }
        rowViews.removeAll(keepingCapacity: true)

        if snapshot.holders.isEmpty {
            scrollView.isHidden = true
            emptyLabel.isHidden = false
            switch snapshot.scanState {
            case .idle:
                emptyLabel.stringValue = "Drop a file or folder, choose one, or paste a path"
            case .scanning:
                emptyLabel.stringValue = "Scanning active processes..."
            case .targetMissing:
                emptyLabel.stringValue = "Target file or folder does not exist"
            case .ready:
                emptyLabel.stringValue = "No active process holds a lock on this item"
            }
            return
        }

        scrollView.isHidden = false
        emptyLabel.isHidden = true
        for holder in snapshot.holders {
            let isArmed = snapshot.pendingForceConfirmPID == holder.pid
            let row = FileLocksmithRowView(holder: holder, isForceArmed: isArmed)
            row.onGracefulQuit = { [weak self] in self?.onGracefulQuit?(holder.pid) }
            row.onForceQuit = { [weak self] in self?.onForceQuit?(holder.pid) }
            row.onCancelForceQuit = { [weak self] in self?.onCancelForceQuit?() }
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
            CGFloat(rowViews.count) * FileLocksmithMetrics.rowHeight
            + CGFloat(max(0, rowViews.count - 1)) * FileLocksmithMetrics.rowGap
        rowsContainer.frame = NSRect(x: 0, y: 0, width: width, height: totalHeight)
        for (idx, row) in rowViews.enumerated() {
            let y = CGFloat(idx) * (FileLocksmithMetrics.rowHeight + FileLocksmithMetrics.rowGap)
            row.frame = NSRect(x: 0, y: y, width: width, height: FileLocksmithMetrics.rowHeight)
        }
    }

    @objc private func handleChooseClick() { onPickTarget?() }
    @objc private func handlePasteClick() { onPastePath?() }
    @objc private func handleRefreshClick() { onRefresh?() }
    @objc private func handleRevealClick() { onRevealTarget?() }
    @objc private func handleCloseClick() { onClose?() }
}

@MainActor
private final class FlippedLockListView: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
private final class FileLocksmithDropZoneView: NSView {
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private var isDragHighlighted = false

    var onDropPath: (@MainActor (String) -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = FileLocksmithMetrics.dropZoneCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = FileLocksmithMetrics.dropBorderWidth
        registerForDraggedTypes([.fileURL])

        iconView.imageScaling = .scaleProportionallyUpOrDown
        addSubview(iconView)

        titleLabel.font = FileLocksmithMetrics.targetTitleFont
        titleLabel.textColor = FileLocksmithMetrics.primaryTextColor
        titleLabel.lineBreakMode = .byTruncatingMiddle
        addSubview(titleLabel)

        subtitleLabel.font = FileLocksmithMetrics.subtitleFont
        subtitleLabel.textColor = FileLocksmithMetrics.secondaryTextColor
        subtitleLabel.lineBreakMode = .byTruncatingMiddle
        addSubview(subtitleLabel)

        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(
        targetPath: String?,
        displayName: String?,
        isDirectory: Bool,
        scanState: FileLocksmithScanState
    ) {
        if let targetPath, let displayName {
            iconView.image = NSWorkspace.shared.icon(forFile: targetPath)
            titleLabel.stringValue = displayName
            let kindText = isDirectory ? "Folder" : "File"
            subtitleLabel.stringValue = "\(kindText) \u{00B7} \(targetPath)"
        } else {
            let symbolName = scanState == .targetMissing ? "exclamationmark.triangle" : "lock.doc"
            iconView.image = NSImage(systemSymbolName: symbolName, accessibilityDescription: "Drop Target")?
                .withSymbolConfiguration(FileLocksmithMetrics.iconSymbolConfig)
            iconView.contentTintColor = FileLocksmithMetrics.secondaryTextColor
            titleLabel.stringValue = "Drop a file or folder here"
            subtitleLabel.stringValue = "Inspects open file handles and working directories locally"
        }
        needsLayout = true
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func layout() {
        super.layout()
        let padX = FileLocksmithMetrics.dropZonePadX
        let iconSide = FileLocksmithMetrics.dropZoneIconSize
        let iconY = ((bounds.height - iconSide) / FileLocksmithMetrics.halfDivisor).rounded()
        iconView.frame = NSRect(x: padX, y: iconY, width: iconSide, height: iconSide)

        let textX = padX + iconSide + FileLocksmithMetrics.itemGap
        let textW = max(0, bounds.width - textX - padX)
        let stackH =
            FileLocksmithMetrics.titleHeight + FileLocksmithMetrics.smallGap + FileLocksmithMetrics.subtitleHeight
        let stackY = ((bounds.height - stackH) / FileLocksmithMetrics.halfDivisor).rounded()
        subtitleLabel.frame = NSRect(x: textX, y: stackY, width: textW, height: FileLocksmithMetrics.subtitleHeight)
        titleLabel.frame = NSRect(
            x: textX,
            y: stackY + FileLocksmithMetrics.subtitleHeight + FileLocksmithMetrics.smallGap,
            width: textW,
            height: FileLocksmithMetrics.titleHeight
        )
    }

    override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
        guard extractDroppedPath(from: sender) != nil else { return [] }
        isDragHighlighted = true
        applyColors()
        return .copy
    }

    override func draggingExited(_ sender: (any NSDraggingInfo)?) {
        isDragHighlighted = false
        applyColors()
    }

    override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        isDragHighlighted = false
        applyColors()
        guard let path = extractDroppedPath(from: sender) else { return false }
        onDropPath?(path)
        return true
    }

    private func extractDroppedPath(from sender: any NSDraggingInfo) -> String? {
        guard let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL],
            let first = urls.first(where: \.isFileURL)
        else {
            return nil
        }
        return first.path(percentEncoded: false)
    }

    private func applyColors() {
        layer?.backgroundColor = FileLocksmithMetrics.dropZoneBackground(highlighted: isDragHighlighted, for: self)
        layer?.borderColor = FileLocksmithMetrics.dropZoneBorder(highlighted: isDragHighlighted, for: self)
    }
}

@MainActor
private final class FileLocksmithRowView: NSView {
    private let holder: FileLockHolder
    private let isForceArmed: Bool
    private let iconView = NSImageView()
    private let nameLabel = NSTextField(labelWithString: "")
    private let detailLabel = NSTextField(labelWithString: "")
    private let kindPill = NSTextField(labelWithString: "")
    private let protectedPill = NSTextField(labelWithString: "Protected")
    private let quitButton = NSButton()
    private let forceButton = NSButton()

    var onGracefulQuit: (@MainActor () -> Void)?
    var onForceQuit: (@MainActor () -> Void)?
    var onCancelForceQuit: (@MainActor () -> Void)?

    init(holder: FileLockHolder, isForceArmed: Bool) {
        self.holder = holder
        self.isForceArmed = isForceArmed
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = FileLocksmithMetrics.rowCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = FileLocksmithMetrics.borderWidth

        configureIcon()
        configureLabels()
        configurePills()
        configureActions()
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

    override func layout() {
        super.layout()
        let padX = FileLocksmithMetrics.rowPadX
        let iconSide = FileLocksmithMetrics.iconSize
        let iconY = ((bounds.height - iconSide) / FileLocksmithMetrics.halfDivisor).rounded()
        iconView.frame = NSRect(x: padX, y: iconY, width: iconSide, height: iconSide)

        let gap = FileLocksmithMetrics.itemGap
        var rightEdge = bounds.width - padX

        if holder.isProtected {
            let pillH = FileLocksmithMetrics.pillHeight
            let pillY = ((bounds.height - pillH) / FileLocksmithMetrics.halfDivisor).rounded()
            let protW = FileLocksmithMetrics.protectedPillWidth
            rightEdge -= protW
            protectedPill.frame = NSRect(x: rightEdge, y: pillY, width: protW, height: pillH)
            rightEdge -= gap
        } else if isForceArmed {
            // Place Cancel in the right slot where Force Quit was, and Confirm Kill in the left slot,
            // so double-clicking Force Quit cancels instead of accidentally sending SIGKILL.
            let btnH = FileLocksmithMetrics.actionButtonHeight
            let btnY = ((bounds.height - btnH) / FileLocksmithMetrics.halfDivisor).rounded()
            let cancelW = FileLocksmithMetrics.quitButtonWidth
            rightEdge -= cancelW
            quitButton.frame = NSRect(x: rightEdge, y: btnY, width: cancelW, height: btnH)
            rightEdge -= gap

            let confirmW = FileLocksmithMetrics.forceButtonWidth
            rightEdge -= confirmW
            forceButton.frame = NSRect(x: rightEdge, y: btnY, width: confirmW, height: btnH)
            rightEdge -= gap
        } else {
            let btnH = FileLocksmithMetrics.actionButtonHeight
            let btnY = ((bounds.height - btnH) / FileLocksmithMetrics.halfDivisor).rounded()
            let forceW = FileLocksmithMetrics.forceButtonWidth
            rightEdge -= forceW
            forceButton.frame = NSRect(x: rightEdge, y: btnY, width: forceW, height: btnH)
            rightEdge -= gap

            let quitW = FileLocksmithMetrics.quitButtonWidth
            rightEdge -= quitW
            quitButton.frame = NSRect(x: rightEdge, y: btnY, width: quitW, height: btnH)
            rightEdge -= gap
        }

        let kindW = FileLocksmithMetrics.kindPillWidth
        let pillH = FileLocksmithMetrics.pillHeight
        let pillY = ((bounds.height - pillH) / FileLocksmithMetrics.halfDivisor).rounded()
        rightEdge -= kindW
        kindPill.frame = NSRect(x: rightEdge, y: pillY, width: kindW, height: pillH)

        let textX = padX + iconSide + gap
        let textW = max(0, rightEdge - textX - gap)
        let stackH =
            FileLocksmithMetrics.titleHeight + FileLocksmithMetrics.smallGap + FileLocksmithMetrics.subtitleHeight
        let stackY = ((bounds.height - stackH) / FileLocksmithMetrics.halfDivisor).rounded()
        nameLabel.frame = NSRect(x: textX, y: stackY, width: textW, height: FileLocksmithMetrics.titleHeight)
        detailLabel.frame = NSRect(
            x: textX,
            y: stackY + FileLocksmithMetrics.titleHeight + FileLocksmithMetrics.smallGap,
            width: textW,
            height: FileLocksmithMetrics.subtitleHeight
        )
    }

    private func configureIcon() {
        iconView.imageScaling = .scaleProportionallyUpOrDown
        iconView.wantsLayer = true
        iconView.layer?.cornerRadius = FileLocksmithMetrics.iconCornerRadius
        iconView.layer?.masksToBounds = true
        if let path = holder.bundlePath, !path.isEmpty {
            iconView.image = NSWorkspace.shared.icon(forFile: path)
        } else {
            let symbol = holder.isGUIApp ? "app" : "terminal"
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: "Process")?
                .withSymbolConfiguration(FileLocksmithMetrics.iconSymbolConfig)
            iconView.contentTintColor = FileLocksmithMetrics.secondaryTextColor
        }
        addSubview(iconView)
    }

    private func configureLabels() {
        nameLabel.font = FileLocksmithMetrics.rowTitleFont
        nameLabel.textColor = FileLocksmithMetrics.primaryTextColor
        nameLabel.lineBreakMode = .byTruncatingTail
        nameLabel.stringValue = holder.processName
        addSubview(nameLabel)

        detailLabel.font = FileLocksmithMetrics.subtitleFont
        detailLabel.textColor = FileLocksmithMetrics.secondaryTextColor
        detailLabel.lineBreakMode = .byTruncatingTail
        detailLabel.stringValue = holder.detailSubtitle
        addSubview(detailLabel)
    }

    private func configurePills() {
        kindPill.wantsLayer = true
        kindPill.layer?.cornerRadius = FileLocksmithMetrics.pillCornerRadius
        kindPill.layer?.masksToBounds = true
        kindPill.font = FileLocksmithMetrics.pillFont
        kindPill.alignment = .center
        kindPill.stringValue = holder.lockKind.badgeTitle
        addSubview(kindPill)

        protectedPill.wantsLayer = true
        protectedPill.layer?.cornerRadius = FileLocksmithMetrics.pillCornerRadius
        protectedPill.layer?.masksToBounds = true
        protectedPill.font = FileLocksmithMetrics.pillFont
        protectedPill.alignment = .center
        protectedPill.isHidden = !holder.isProtected
        addSubview(protectedPill)
    }

    private func configureActions() {
        quitButton.isBordered = false
        quitButton.wantsLayer = true
        quitButton.layer?.cornerRadius = FileLocksmithMetrics.actionButtonCornerRadius
        quitButton.font = FileLocksmithMetrics.buttonFont
        quitButton.title = isForceArmed ? "Cancel" : "Quit"
        quitButton.target = self
        quitButton.action = isForceArmed ? #selector(handleCancelForceClick) : #selector(handleQuitClick)
        quitButton.isHidden = holder.isProtected
        addSubview(quitButton)

        forceButton.isBordered = false
        forceButton.wantsLayer = true
        forceButton.layer?.cornerRadius = FileLocksmithMetrics.actionButtonCornerRadius
        forceButton.font = FileLocksmithMetrics.buttonFont
        forceButton.title = isForceArmed ? "Confirm Kill" : "Force Quit"
        forceButton.target = self
        forceButton.action = #selector(handleForceClick)
        forceButton.isHidden = holder.isProtected
        addSubview(forceButton)
    }

    private func applyColors() {
        layer?.backgroundColor = FileLocksmithMetrics.rowBackground(for: self)
        layer?.borderColor = FileLocksmithMetrics.panelBorder(for: self)

        if holder.lockKind == .workingDirectory {
            kindPill.layer?.backgroundColor = FileLocksmithMetrics.workingDirPillBackground
            kindPill.textColor = FileLocksmithMetrics.workingDirTextColor
        } else {
            kindPill.layer?.backgroundColor = FileLocksmithMetrics.openFilePillBackground
            kindPill.textColor = FileLocksmithMetrics.accentTextColor
        }

        protectedPill.layer?.backgroundColor = FileLocksmithMetrics.protectedPillBackground
        protectedPill.textColor = FileLocksmithMetrics.warningTextColor

        quitButton.layer?.backgroundColor = FileLocksmithMetrics.buttonBackground(for: self)
        quitButton.contentTintColor = FileLocksmithMetrics.primaryTextColor

        if isForceArmed {
            forceButton.layer?.backgroundColor = FileLocksmithMetrics.dangerBackground
            forceButton.contentTintColor = FileLocksmithMetrics.dangerTextColor
        } else {
            forceButton.layer?.backgroundColor = FileLocksmithMetrics.buttonBackground(for: self)
            forceButton.contentTintColor = FileLocksmithMetrics.secondaryTextColor
        }
    }

    @objc private func handleQuitClick() { onGracefulQuit?() }
    @objc private func handleForceClick() { onForceQuit?() }
    @objc private func handleCancelForceClick() { onCancelForceQuit?() }
}

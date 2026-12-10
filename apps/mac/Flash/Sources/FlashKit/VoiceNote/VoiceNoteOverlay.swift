import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the Local Voice Note & Offline On-Device Dictation HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero panels and zero audio sessions.
@MainActor
public final class VoiceNoteOverlayPanel: NSPanel {
    private let contentViewBox: VoiceNoteContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedBadgeText: String {
        contentViewBox.renderedBadgeText
    }

    public var renderedTranscriptText: String {
        contentViewBox.renderedTranscriptText
    }

    public var renderedNoteCount: Int {
        contentViewBox.renderedNoteCount
    }

    public var onToggleListening: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleListening }
        set { contentViewBox.onToggleListening = newValue }
    }

    public var onCopyText: (@MainActor () -> Void)? {
        get { contentViewBox.onCopyText }
        set { contentViewBox.onCopyText = newValue }
    }

    public var onSaveNote: (@MainActor () -> Void)? {
        get { contentViewBox.onSaveNote }
        set { contentViewBox.onSaveNote = newValue }
    }

    public var onExportMarkdown: (@MainActor () -> Void)? {
        get { contentViewBox.onExportMarkdown }
        set { contentViewBox.onExportMarkdown = newValue }
    }

    public var onClearTranscript: (@MainActor () -> Void)? {
        get { contentViewBox.onClearTranscript }
        set { contentViewBox.onClearTranscript = newValue }
    }

    public var onCopyNote: (@MainActor (UUID) -> Void)? {
        get { contentViewBox.onCopyNote }
        set { contentViewBox.onCopyNote = newValue }
    }

    public var onDeleteNote: (@MainActor (UUID) -> Void)? {
        get { contentViewBox.onDeleteNote }
        set { contentViewBox.onDeleteNote = newValue }
    }

    public var onClearAllNotes: (@MainActor () -> Void)? {
        get { contentViewBox.onClearAllNotes }
        set { contentViewBox.onClearAllNotes = newValue }
    }

    public var onOpenPermissions: (@MainActor () -> Void)? {
        get { contentViewBox.onOpenPermissions }
        set { contentViewBox.onOpenPermissions = newValue }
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
            width: VoiceNoteMetrics.panelWidth,
            height: VoiceNoteMetrics.panelHeight
        )
        self.contentViewBox = VoiceNoteContentView(frame: initialRect)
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
        setAccessibilityIdentifier("flash.voicenote.panel")
        setAccessibilityLabel("Local Voice Note")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: VoiceNoteSnapshot) {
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
        if event.keyCode == VoiceNoteMetrics.escapeKeyCode {
            onClose?()
            return
        }
        if event.keyCode == VoiceNoteMetrics.spaceKeyCode {
            onToggleListening?()
            return
        }
        super.keyDown(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.keyCode == VoiceNoteMetrics.escapeKeyCode {
            onClose?()
            return true
        }
        if event.keyCode == VoiceNoteMetrics.spaceKeyCode {
            onToggleListening?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = VoiceNoteMetrics.panelWidth
        let height = VoiceNoteMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / VoiceNoteMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / VoiceNoteMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: VoiceNoteMetrics.fallbackScreenWidth,
            height: VoiceNoteMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class VoiceNoteContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "Local Voice Note")
    private let statePill = NSTextField(labelWithString: "Ready")
    private let closeButton = NSButton()
    private let listenButton = NSButton()
    private let copyButton = NSButton()
    private let saveButton = NSButton()
    private let exportButton = NSButton()
    private let clearButton = NSButton()
    private let permissionButton = NSButton()
    private let transcriptScroll = NSScrollView()
    private let transcriptView = NSTextView()
    private let notesHeaderLabel = NSTextField(labelWithString: "Saved Voice Notes (0)")
    private let clearAllButton = NSButton()
    private let notesScroll = NSScrollView()
    private let notesContainer = NSView()
    private let emptyNotesLabel = NSTextField(labelWithString: "No saved voice notes yet")
    private let footerLabel = NSTextField(labelWithString: "")

    private var noteRows: [VoiceNoteRowView] = []
    private var latestSnapshot: VoiceNoteSnapshot?

    var onToggleListening: (@MainActor () -> Void)?
    var onCopyText: (@MainActor () -> Void)?
    var onSaveNote: (@MainActor () -> Void)?
    var onExportMarkdown: (@MainActor () -> Void)?
    var onClearTranscript: (@MainActor () -> Void)?
    var onCopyNote: (@MainActor (UUID) -> Void)?
    var onDeleteNote: (@MainActor (UUID) -> Void)?
    var onClearAllNotes: (@MainActor () -> Void)?
    var onOpenPermissions: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedBadgeText: String {
        statePill.stringValue
    }

    var renderedTranscriptText: String {
        transcriptView.string
    }

    var renderedNoteCount: Int {
        noteRows.count
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = VoiceNoteMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = VoiceNoteMetrics.borderWidth

        configureHeader()
        configureControls()
        configureTranscript()
        configureNotesList()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: VoiceNoteSnapshot) {
        latestSnapshot = snapshot
        statePill.stringValue = snapshot.state.badgeTitle

        let isListening = snapshot.state == .listening
        listenButton.title = isListening ? "Stop Dictation (Space)" : "Start Dictation (Space)"
        copyButton.isEnabled = snapshot.canCopyOrSave
        saveButton.isEnabled = snapshot.canCopyOrSave
        clearButton.isEnabled = snapshot.canCopyOrSave
        exportButton.isEnabled = snapshot.canExport

        let needsPermission = snapshot.state == .permissionRequired
        permissionButton.isHidden = !needsPermission

        if snapshot.liveTranscript.isEmpty {
            transcriptView.string =
                isListening
                ? "Listening on-device..."
                : "Press Space or Start Dictation to speak locally..."
            transcriptView.textColor = VoiceNoteMetrics.tertiaryTextColor
        } else {
            transcriptView.string = snapshot.liveTranscript
            transcriptView.textColor = VoiceNoteMetrics.primaryTextColor
        }

        notesHeaderLabel.stringValue = "Saved Voice Notes (\(snapshot.notes.count)/\(VoiceNoteMetrics.maxNotes))"
        clearAllButton.isEnabled = !snapshot.notes.isEmpty
        emptyNotesLabel.isHidden = !snapshot.notes.isEmpty
        rebuildNoteRows(snapshot.notes)

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue = "100% On-Device Speech \u{00B7} Space Start/Stop \u{00B7} Esc Stop & Close"
        }

        applyStateStyles(snapshot: snapshot)
        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
        if let latestSnapshot {
            applyStateStyles(snapshot: latestSnapshot)
        }
    }

    override func layout() {
        super.layout()
        let pad = VoiceNoteMetrics.panelPadding
        let gap = VoiceNoteMetrics.itemGap
        let secGap = VoiceNoteMetrics.sectionGap
        let half = VoiceNoteMetrics.halfDivisor
        let contentW = max(0, bounds.width - pad * half)

        let headerY = bounds.height - pad - VoiceNoteMetrics.headerHeight
        let closeSide = VoiceNoteMetrics.closeButtonSize
        closeButton.frame = NSRect(
            x: bounds.width - pad - closeSide,
            y: headerY + ((VoiceNoteMetrics.headerHeight - closeSide) / half).rounded(),
            width: closeSide,
            height: closeSide
        )
        let pillW = VoiceNoteMetrics.statePillWidth
        let pillH = VoiceNoteMetrics.pillHeight
        statePill.frame = NSRect(
            x: closeButton.frame.minX - gap - pillW,
            y: headerY + ((VoiceNoteMetrics.headerHeight - pillH) / half).rounded(),
            width: pillW,
            height: pillH
        )
        headerLabel.frame = NSRect(
            x: pad,
            y: headerY,
            width: max(0, statePill.frame.minX - pad - gap),
            height: VoiceNoteMetrics.headerHeight
        )

        let listenY = headerY - secGap - VoiceNoteMetrics.primaryRowHeight
        listenButton.frame = NSRect(x: pad, y: listenY, width: contentW, height: VoiceNoteMetrics.primaryRowHeight)

        let toolbarY = listenY - gap - VoiceNoteMetrics.secondaryRowHeight
        let toolbarButtons = [copyButton, saveButton, exportButton, clearButton]
        let btnW = max(
            0,
            ((contentW - CGFloat(toolbarButtons.count - 1) * gap) / CGFloat(toolbarButtons.count)).rounded(.down)
        )
        var cursorX = pad
        for button in toolbarButtons {
            button.frame = NSRect(x: cursorX, y: toolbarY, width: btnW, height: VoiceNoteMetrics.secondaryRowHeight)
            cursorX += btnW + gap
        }

        var nextTopY = toolbarY - secGap
        if !permissionButton.isHidden {
            let permY = nextTopY - VoiceNoteMetrics.secondaryRowHeight
            permissionButton.frame = NSRect(
                x: pad, y: permY, width: contentW, height: VoiceNoteMetrics.secondaryRowHeight
            )
            nextTopY = permY - secGap
        }

        let transcriptY = nextTopY - VoiceNoteMetrics.transcriptHeight
        transcriptScroll.frame = NSRect(
            x: pad, y: transcriptY, width: contentW, height: VoiceNoteMetrics.transcriptHeight
        )
        transcriptView.frame = NSRect(
            x: 0,
            y: 0,
            width: max(0, contentW - VoiceNoteMetrics.transcriptInset * half),
            height: VoiceNoteMetrics.transcriptHeight
        )

        let notesHeaderY = transcriptY - secGap - VoiceNoteMetrics.sectionHeaderHeight
        let clearW = VoiceNoteMetrics.clearAllButtonWidth
        clearAllButton.frame = NSRect(
            x: bounds.width - pad - clearW,
            y: notesHeaderY,
            width: clearW,
            height: VoiceNoteMetrics.sectionHeaderHeight
        )
        notesHeaderLabel.frame = NSRect(
            x: pad,
            y: notesHeaderY,
            width: max(0, clearAllButton.frame.minX - pad - gap),
            height: VoiceNoteMetrics.sectionHeaderHeight
        )

        let footerY = pad
        footerLabel.frame = NSRect(x: pad, y: footerY, width: contentW, height: VoiceNoteMetrics.footerHeight)

        let listBottomY = footerY + VoiceNoteMetrics.footerHeight + gap
        let listHeight = max(0, notesHeaderY - VoiceNoteMetrics.smallGap - listBottomY)
        notesScroll.frame = NSRect(x: pad, y: listBottomY, width: contentW, height: listHeight)
        emptyNotesLabel.frame = NSRect(
            x: pad,
            y: listBottomY + max(0, ((listHeight - VoiceNoteMetrics.sectionHeaderHeight) / half).rounded()),
            width: contentW,
            height: VoiceNoteMetrics.sectionHeaderHeight
        )
        layoutNoteRows(width: contentW, minHeight: listHeight)
    }

    private func layoutNoteRows(width: CGFloat, minHeight: CGFloat) {
        let gap = VoiceNoteMetrics.smallGap
        let rowH = VoiceNoteMetrics.noteRowHeight
        let totalH = max(minHeight, CGFloat(noteRows.count) * (rowH + gap))
        notesContainer.frame = NSRect(x: 0, y: 0, width: width, height: totalH)
        var topY = totalH
        for row in noteRows {
            topY -= rowH
            row.frame = NSRect(x: 0, y: topY, width: width, height: rowH)
            topY -= gap
        }
    }

    private func rebuildNoteRows(_ notes: [VoiceNoteItem]) {
        for row in noteRows {
            row.removeFromSuperview()
        }
        noteRows.removeAll()
        let formatter = DateFormatter()
        formatter.dateStyle = .none
        formatter.timeStyle = .short
        for note in notes {
            let row = VoiceNoteRowView(
                note: note,
                timestamp: formatter.string(from: note.createdAt),
                onCopy: { [weak self] in self?.onCopyNote?(note.id) },
                onDelete: { [weak self] in self?.onDeleteNote?(note.id) }
            )
            notesContainer.addSubview(row)
            noteRows.append(row)
        }
    }

    private func configureHeader() {
        headerLabel.font = VoiceNoteMetrics.headerFont
        headerLabel.textColor = VoiceNoteMetrics.primaryTextColor
        addSubview(headerLabel)

        statePill.wantsLayer = true
        statePill.layer?.cornerRadius = VoiceNoteMetrics.pillCornerRadius
        statePill.layer?.masksToBounds = true
        statePill.font = VoiceNoteMetrics.pillFont
        statePill.alignment = .center
        addSubview(statePill)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = VoiceNoteMetrics.buttonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(VoiceNoteMetrics.closeSymbolConfig)
        closeButton.contentTintColor = VoiceNoteMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleClose)
        addSubview(closeButton)
    }

    private func configureControls() {
        configureButton(listenButton, title: "Start Dictation (Space)", action: #selector(handleToggleListening))
        listenButton.font = VoiceNoteMetrics.primaryButtonFont
        listenButton.layer?.cornerRadius = VoiceNoteMetrics.primaryButtonCornerRadius

        configureButton(copyButton, title: "Copy Text", action: #selector(handleCopyText))
        configureButton(saveButton, title: "Save Note", action: #selector(handleSaveNote))
        configureButton(exportButton, title: "Export .md", action: #selector(handleExportMarkdown))
        configureButton(clearButton, title: "Clear", action: #selector(handleClearTranscript))

        configureButton(
            permissionButton,
            title: "Open Microphone & Speech Settings...",
            action: #selector(handleOpenPermissions)
        )
        permissionButton.isHidden = true
    }

    private func configureTranscript() {
        transcriptScroll.drawsBackground = false
        transcriptScroll.hasVerticalScroller = true
        transcriptScroll.wantsLayer = true
        transcriptScroll.layer?.cornerRadius = VoiceNoteMetrics.transcriptCornerRadius
        transcriptScroll.layer?.masksToBounds = true

        transcriptView.isEditable = false
        transcriptView.isSelectable = true
        transcriptView.drawsBackground = false
        transcriptView.font = VoiceNoteMetrics.transcriptFont
        transcriptView.textColor = VoiceNoteMetrics.primaryTextColor
        transcriptView.textContainerInset = NSSize(
            width: VoiceNoteMetrics.transcriptInset,
            height: VoiceNoteMetrics.transcriptInset
        )
        transcriptScroll.documentView = transcriptView
        addSubview(transcriptScroll)
    }

    private func configureNotesList() {
        notesHeaderLabel.font = VoiceNoteMetrics.sectionFont
        notesHeaderLabel.textColor = VoiceNoteMetrics.secondaryTextColor
        addSubview(notesHeaderLabel)

        configureButton(clearAllButton, title: "Clear All", action: #selector(handleClearAllNotes))

        notesScroll.drawsBackground = false
        notesScroll.hasVerticalScroller = true
        notesScroll.documentView = notesContainer
        addSubview(notesScroll)

        emptyNotesLabel.font = VoiceNoteMetrics.footerFont
        emptyNotesLabel.textColor = VoiceNoteMetrics.tertiaryTextColor
        emptyNotesLabel.alignment = .center
        addSubview(emptyNotesLabel)
    }

    private func configureFooter() {
        footerLabel.font = VoiceNoteMetrics.footerFont
        footerLabel.textColor = VoiceNoteMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func configureButton(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = VoiceNoteMetrics.buttonCornerRadius
        button.font = VoiceNoteMetrics.actionFont
        button.title = title
        button.target = self
        button.action = action
        addSubview(button)
    }

    private func applyColors() {
        layer?.backgroundColor = VoiceNoteMetrics.panelBackground(for: self)
        layer?.borderColor = VoiceNoteMetrics.panelBorder(for: self)
        let btnBg = VoiceNoteMetrics.buttonBackground(for: self)
        closeButton.layer?.backgroundColor = btnBg
        transcriptScroll.layer?.backgroundColor = VoiceNoteMetrics.surfaceBackground(for: self)
        for button in [copyButton, saveButton, exportButton, clearButton, clearAllButton] {
            button.layer?.backgroundColor = btnBg
            button.contentTintColor = VoiceNoteMetrics.primaryTextColor
        }
        permissionButton.layer?.backgroundColor = VoiceNoteMetrics.warningBackground
        permissionButton.contentTintColor = VoiceNoteMetrics.warningTextColor
    }

    private func applyStateStyles(snapshot: VoiceNoteSnapshot) {
        let idleBg = VoiceNoteMetrics.buttonBackground(for: self)
        switch snapshot.state {
        case .listening:
            statePill.layer?.backgroundColor = VoiceNoteMetrics.listeningBackground
            statePill.textColor = VoiceNoteMetrics.listeningTextColor
            listenButton.layer?.backgroundColor = VoiceNoteMetrics.listeningBackground
            listenButton.contentTintColor = VoiceNoteMetrics.listeningTextColor
        case .permissionRequired, .unavailable, .error:
            statePill.layer?.backgroundColor = VoiceNoteMetrics.warningBackground
            statePill.textColor = VoiceNoteMetrics.warningTextColor
            listenButton.layer?.backgroundColor = VoiceNoteMetrics.accentBackground
            listenButton.contentTintColor = VoiceNoteMetrics.accentTextColor
        case .idle:
            statePill.layer?.backgroundColor = idleBg
            statePill.textColor = VoiceNoteMetrics.secondaryTextColor
            listenButton.layer?.backgroundColor = VoiceNoteMetrics.accentBackground
            listenButton.contentTintColor = VoiceNoteMetrics.accentTextColor
        }
    }

    @objc private func handleToggleListening() { onToggleListening?() }
    @objc private func handleCopyText() { onCopyText?() }
    @objc private func handleSaveNote() { onSaveNote?() }
    @objc private func handleExportMarkdown() { onExportMarkdown?() }
    @objc private func handleClearTranscript() { onClearTranscript?() }
    @objc private func handleClearAllNotes() { onClearAllNotes?() }
    @objc private func handleOpenPermissions() { onOpenPermissions?() }
    @objc private func handleClose() { onClose?() }
}

@MainActor
private final class VoiceNoteRowView: NSView {
    private let textLabel = NSTextField(labelWithString: "")
    private let timeLabel = NSTextField(labelWithString: "")
    private let copyButton = NSButton()
    private let deleteButton = NSButton()
    private let onCopy: @MainActor () -> Void
    private let onDelete: @MainActor () -> Void

    init(
        note: VoiceNoteItem,
        timestamp: String,
        onCopy: @escaping @MainActor () -> Void,
        onDelete: @escaping @MainActor () -> Void
    ) {
        self.onCopy = onCopy
        self.onDelete = onDelete
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = VoiceNoteMetrics.noteRowCornerRadius
        layer?.backgroundColor = VoiceNoteMetrics.surfaceBackground(for: self)

        textLabel.stringValue = note.text
        textLabel.font = VoiceNoteMetrics.noteTextFont
        textLabel.textColor = VoiceNoteMetrics.primaryTextColor
        textLabel.lineBreakMode = .byTruncatingTail
        addSubview(textLabel)

        timeLabel.stringValue = timestamp
        timeLabel.font = VoiceNoteMetrics.noteTimeFont
        timeLabel.textColor = VoiceNoteMetrics.tertiaryTextColor
        addSubview(timeLabel)

        configureAction(copyButton, title: "Copy", action: #selector(handleCopy))
        configureAction(deleteButton, title: "Delete", action: #selector(handleDelete))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    override func layout() {
        super.layout()
        let pad = VoiceNoteMetrics.itemGap
        let gap = VoiceNoteMetrics.smallGap
        let actionW = VoiceNoteMetrics.noteActionWidth
        let actionH = VoiceNoteMetrics.secondaryRowHeight
        let half = VoiceNoteMetrics.halfDivisor
        let actionY = ((bounds.height - actionH) / half).rounded()

        deleteButton.frame = NSRect(x: bounds.width - pad - actionW, y: actionY, width: actionW, height: actionH)
        copyButton.frame = NSRect(
            x: deleteButton.frame.minX - gap - actionW,
            y: actionY,
            width: actionW,
            height: actionH
        )

        let textW = max(0, copyButton.frame.minX - pad * half)
        let timeH = VoiceNoteMetrics.noteTimestampHeight
        timeLabel.frame = NSRect(x: pad, y: gap, width: textW, height: timeH)
        textLabel.frame = NSRect(
            x: pad,
            y: timeLabel.frame.maxY,
            width: textW,
            height: max(0, bounds.height - timeLabel.frame.maxY - gap)
        )
    }

    private func configureAction(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = VoiceNoteMetrics.buttonCornerRadius
        button.layer?.backgroundColor = VoiceNoteMetrics.buttonBackground(for: self)
        button.font = VoiceNoteMetrics.actionFont
        button.contentTintColor = VoiceNoteMetrics.primaryTextColor
        button.title = title
        button.target = self
        button.action = action
        addSubview(button)
    }

    @objc private func handleCopy() { onCopy() }
    @objc private func handleDelete() { onDelete() }
}

import AppKit
import Foundation

/// Draggable Space Black Matte always-on-top `NSPanel` for Fast Video Compressor, Trimmer
/// & Audio Extractor HUD.
@MainActor
public final class VideoToolsOverlayPanel: NSPanel {
    private let contentViewBox: VideoToolsContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedSourceMeta: String {
        contentViewBox.renderedSourceMeta
    }

    public var renderedOutputSummary: String {
        contentViewBox.renderedOutputSummary
    }

    public var onPickSource: (@MainActor () -> Void)? {
        get { contentViewBox.onPickSource }
        set { contentViewBox.onPickSource = newValue }
    }

    public var onSelectMode: (@MainActor (VideoToolMode) -> Void)? {
        get { contentViewBox.onSelectMode }
        set { contentViewBox.onSelectMode = newValue }
    }

    public var onSelectPreset: (@MainActor (VideoCompressPreset) -> Void)? {
        get { contentViewBox.onSelectPreset }
        set { contentViewBox.onSelectPreset = newValue }
    }

    public var onChangeTrim: (@MainActor (Double, Double) -> Void)? {
        get { contentViewBox.onChangeTrim }
        set { contentViewBox.onChangeTrim = newValue }
    }

    public var onStartExport: (@MainActor () -> Void)? {
        get { contentViewBox.onStartExport }
        set { contentViewBox.onStartExport = newValue }
    }

    public var onCancelExport: (@MainActor () -> Void)? {
        get { contentViewBox.onCancelExport }
        set { contentViewBox.onCancelExport = newValue }
    }

    public var onRevealOutput: (@MainActor () -> Void)? {
        get { contentViewBox.onRevealOutput }
        set { contentViewBox.onRevealOutput = newValue }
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
            width: VideoToolsMetrics.panelWidth,
            height: VideoToolsMetrics.panelHeight
        )
        self.contentViewBox = VideoToolsContentView(frame: NSRect(origin: .zero, size: initialRect.size))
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
        setAccessibilityIdentifier("flash.videotools.panel")
        setAccessibilityLabel("Video Compressor, Trimmer and Audio Extractor")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: VideoToolsSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(VideoToolsModel.topRightFrame(in: screenFrameProvider()), display: false)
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
                width: VideoToolsMetrics.fallbackScreenWidth,
                height: VideoToolsMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte floating view hosting source picker, mode tabs, presets, trim fields,
/// progress bar, and Export/Cancel/Reveal actions.
@MainActor
private final class VideoToolsContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Video Tools")
    private let closeButton = NSButton()
    private let pickButton = NSButton()
    private let sourceMetaLabel = NSTextField(labelWithString: "No video selected")
    private var modeButtons: [(mode: VideoToolMode, button: NSButton)] = []
    private var presetButtons: [(preset: VideoCompressPreset, button: NSButton)] = []
    private let startLabel = NSTextField(labelWithString: "Start s")
    private let startField = NSTextField()
    private let endLabel = NSTextField(labelWithString: "End s")
    private let endField = NSTextField()
    private let outputSummaryLabel = NSTextField(labelWithString: "")
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private let exportButton = NSButton()
    private let revealButton = NSButton()

    private var lastProgress: Double = 0
    private var isCurrentlyExporting = false

    var onPickSource: (@MainActor () -> Void)?
    var onSelectMode: (@MainActor (VideoToolMode) -> Void)?
    var onSelectPreset: (@MainActor (VideoCompressPreset) -> Void)?
    var onChangeTrim: (@MainActor (Double, Double) -> Void)?
    var onStartExport: (@MainActor () -> Void)?
    var onCancelExport: (@MainActor () -> Void)?
    var onRevealOutput: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedSourceMeta: String { sourceMetaLabel.stringValue }
    var renderedOutputSummary: String { outputSummaryLabel.stringValue }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = VideoToolsMetrics.panelCornerRadius
        layer?.borderWidth = VideoToolsMetrics.borderWidth
        layer?.backgroundColor = VideoToolsMetrics.panelBackground(for: self)
        layer?.borderColor = VideoToolsMetrics.panelBorder(for: self)

        titleLabel.font = VideoToolsMetrics.titleFont
        titleLabel.textColor = VideoToolsMetrics.primaryTextColor

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Video Tools"
        )?.withSymbolConfiguration(VideoToolsMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = VideoToolsMetrics.secondaryTextColor

        configureButton(pickButton, action: #selector(handlePickSource))
        applyButtonStyle(pickButton, title: "Choose Video...", selected: false)

        sourceMetaLabel.font = VideoToolsMetrics.metaFont
        sourceMetaLabel.textColor = VideoToolsMetrics.secondaryTextColor

        addSubview(titleLabel)
        addSubview(closeButton)
        addSubview(pickButton)
        addSubview(sourceMetaLabel)

        for (index, mode) in VideoToolMode.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handleMode(_:)))
            btn.tag = index
            applyButtonStyle(btn, title: mode.title, selected: mode == .compress)
            addSubview(btn)
            modeButtons.append((mode: mode, button: btn))
        }

        for (index, preset) in VideoCompressPreset.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handlePreset(_:)))
            btn.tag = index
            applyButtonStyle(btn, title: preset.title, selected: preset == .hd720Medium)
            addSubview(btn)
            presetButtons.append((preset: preset, button: btn))
        }

        startLabel.font = VideoToolsMetrics.controlFont
        startLabel.textColor = VideoToolsMetrics.secondaryTextColor
        endLabel.font = VideoToolsMetrics.controlFont
        endLabel.textColor = VideoToolsMetrics.secondaryTextColor

        configureNumericField(startField, initial: "0")
        configureNumericField(endField, initial: "30")

        outputSummaryLabel.font = VideoToolsMetrics.metaFont
        outputSummaryLabel.textColor = VideoToolsMetrics.primaryTextColor

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = VideoToolsMetrics.progressCornerRadius
        progressTrack.layer?.backgroundColor = VideoToolsMetrics.progressTrackColor

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = VideoToolsMetrics.progressCornerRadius
        progressFill.layer?.backgroundColor = VideoToolsMetrics.progressFillColor
        progressTrack.addSubview(progressFill)

        configureButton(exportButton, action: #selector(handleExportOrCancel))
        applyButtonStyle(exportButton, title: "Export", selected: true)

        configureButton(revealButton, action: #selector(handleRevealOutput))
        applyButtonStyle(revealButton, title: "Reveal Output", selected: false)

        addSubview(startLabel)
        addSubview(startField)
        addSubview(endLabel)
        addSubview(endField)
        addSubview(outputSummaryLabel)
        addSubview(progressTrack)
        addSubview(exportButton)
        addSubview(revealButton)

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: VideoToolsSnapshot) {
        isCurrentlyExporting = snapshot.exportState.isExporting
        applyButtonStyle(
            pickButton,
            title: snapshot.hasSource ? "Change Video..." : "Choose Video...",
            selected: false
        )
        pickButton.isEnabled = !isCurrentlyExporting
        sourceMetaLabel.stringValue = snapshot.sourceMetaText

        for entry in modeButtons {
            applyButtonStyle(entry.button, title: entry.mode.title, selected: snapshot.mode == entry.mode)
            entry.button.isEnabled = !isCurrentlyExporting
        }
        let presetsRelevant = snapshot.mode != .extractAudio
        for entry in presetButtons {
            applyButtonStyle(
                entry.button,
                title: entry.preset.title,
                selected: presetsRelevant && snapshot.preset == entry.preset
            )
            entry.button.isEnabled = presetsRelevant && !isCurrentlyExporting
        }

        let isTrim = snapshot.mode == .trim
        startField.isEnabled = isTrim && !isCurrentlyExporting
        endField.isEnabled = isTrim && !isCurrentlyExporting
        if !startField.currentEditorIsActive {
            startField.stringValue = "\(Int(snapshot.trimStartSeconds.rounded()))"
        }
        if !endField.currentEditorIsActive {
            endField.stringValue = "\(Int(snapshot.trimEndSeconds.rounded()))"
        }

        outputSummaryLabel.stringValue = snapshot.outputSummaryText
        lastProgress = snapshot.exportState.progressFraction
        if case .completed = snapshot.exportState {
            progressFill.layer?.backgroundColor = VideoToolsMetrics.completedFillColor
        } else {
            progressFill.layer?.backgroundColor = VideoToolsMetrics.progressFillColor
        }

        applyButtonStyle(
            exportButton,
            title: isCurrentlyExporting ? "Cancel Export" : "Export",
            selected: true
        )
        exportButton.isEnabled = isCurrentlyExporting || snapshot.hasSource
        revealButton.isEnabled = snapshot.hasCompletedOutput
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func configureNumericField(_ field: NSTextField, initial: String) {
        field.stringValue = initial
        field.font = VideoToolsMetrics.metaFont
        field.textColor = VideoToolsMetrics.primaryTextColor
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.alignment = .center
        field.wantsLayer = true
        field.layer?.cornerRadius = VideoToolsMetrics.inputCornerRadius
        field.layer?.borderWidth = VideoToolsMetrics.borderWidth
        field.layer?.borderColor = VideoToolsMetrics.panelBorder(for: self)
        field.layer?.backgroundColor = VideoToolsMetrics.surfaceBackground(for: self)
        field.target = self
        field.action = #selector(handleTrimEdited)
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = VideoToolsMetrics.buttonCornerRadius
        button.layer?.backgroundColor = VideoToolsMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyButtonStyle(_ button: NSButton, title: String, selected: Bool) {
        button.layer?.backgroundColor =
            selected
            ? VideoToolsMetrics.selectedBackground(for: self)
            : VideoToolsMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: selected ? VideoToolsMetrics.selectedControlFont : VideoToolsMetrics.controlFont,
                .foregroundColor: selected ? VideoToolsMetrics.accentTextColor : VideoToolsMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = VideoToolsMetrics.padding
        let gap = VideoToolsMetrics.itemGap
        let rowGap = VideoToolsMetrics.rowGap
        let innerWidth = max(0, bounds.width - pad * VideoToolsMetrics.halfDivisor)

        // Header: Title + Close.
        let headerY = bounds.height - pad - VideoToolsMetrics.headerHeight
        let closeX = bounds.width - pad - VideoToolsMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: VideoToolsMetrics.iconButtonWidth,
            height: VideoToolsMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((VideoToolsMetrics.headerHeight - titleLabel.frame.height) / VideoToolsMetrics.halfDivisor).rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: max(0, closeX - gap - pad),
            height: titleLabel.frame.height
        )

        // Source picker + privacy-safe metadata line.
        let pickY = headerY - rowGap - VideoToolsMetrics.buttonHeight
        pickButton.frame = NSRect(x: pad, y: pickY, width: innerWidth, height: VideoToolsMetrics.buttonHeight)
        let metaY = pickY - gap - VideoToolsMetrics.statusHeight
        sourceMetaLabel.frame = NSRect(x: pad, y: metaY, width: innerWidth, height: VideoToolsMetrics.statusHeight)

        // Mode tabs (Compress / Trim / Audio .m4a).
        let modeY = metaY - rowGap - VideoToolsMetrics.buttonHeight
        let col3W =
            ((innerWidth - gap * VideoToolsMetrics.twoGapCount) / VideoToolsMetrics.threeColumnCount).rounded(.down)
        for (index, entry) in modeButtons.enumerated() {
            let x = pad + CGFloat(index) * (col3W + gap)
            entry.button.frame = NSRect(x: x, y: modeY, width: col3W, height: VideoToolsMetrics.buttonHeight)
        }

        // Preset buttons (720p Medium / 1080p High / Compact Share).
        let presetY = modeY - rowGap - VideoToolsMetrics.buttonHeight
        for (index, entry) in presetButtons.enumerated() {
            let x = pad + CGFloat(index) * (col3W + gap)
            entry.button.frame = NSRect(x: x, y: presetY, width: col3W, height: VideoToolsMetrics.buttonHeight)
        }

        // Trim start / end row.
        let trimY = presetY - rowGap - VideoToolsMetrics.inputHeight
        let halfW = ((innerWidth - gap) / VideoToolsMetrics.twoColumnCount).rounded(.down)
        let lblW = VideoToolsMetrics.trimLabelWidth
        let fieldW = max(0, halfW - lblW - gap)
        startLabel.sizeToFit()
        let lblOffsetY =
            ((VideoToolsMetrics.inputHeight - startLabel.frame.height) / VideoToolsMetrics.halfDivisor).rounded()
        startLabel.frame = NSRect(x: pad, y: trimY + lblOffsetY, width: lblW, height: startLabel.frame.height)
        startField.frame = NSRect(x: pad + lblW + gap, y: trimY, width: fieldW, height: VideoToolsMetrics.inputHeight)

        let rightHalfX = pad + halfW + gap
        endLabel.sizeToFit()
        endLabel.frame = NSRect(x: rightHalfX, y: trimY + lblOffsetY, width: lblW, height: endLabel.frame.height)
        endField.frame = NSRect(
            x: rightHalfX + lblW + gap,
            y: trimY,
            width: fieldW,
            height: VideoToolsMetrics.inputHeight
        )

        // Output summary + progress bar.
        let outY = trimY - rowGap - VideoToolsMetrics.statusHeight
        outputSummaryLabel.frame = NSRect(x: pad, y: outY, width: innerWidth, height: VideoToolsMetrics.statusHeight)
        let progY = outY - gap - VideoToolsMetrics.progressHeight
        progressTrack.frame = NSRect(x: pad, y: progY, width: innerWidth, height: VideoToolsMetrics.progressHeight)
        let fillW = (innerWidth * CGFloat(min(max(lastProgress, 0), 1))).rounded()
        progressFill.frame = NSRect(x: 0, y: 0, width: fillW, height: VideoToolsMetrics.progressHeight)

        // Bottom actions: Export/Cancel + Reveal Output.
        let footerY = pad
        exportButton.frame = NSRect(x: pad, y: footerY, width: halfW, height: VideoToolsMetrics.buttonHeight)
        revealButton.frame = NSRect(
            x: bounds.width - pad - halfW,
            y: footerY,
            width: halfW,
            height: VideoToolsMetrics.buttonHeight
        )
    }

    @objc private func handlePickSource() { onPickSource?() }

    @objc private func handleMode(_ sender: NSButton) {
        let all = VideoToolMode.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectMode?(all[sender.tag])
    }

    @objc private func handlePreset(_ sender: NSButton) {
        let all = VideoCompressPreset.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectPreset?(all[sender.tag])
    }

    @objc private func handleTrimEdited() {
        let start = Double(startField.stringValue) ?? 0
        let end = Double(endField.stringValue) ?? VideoToolsMetrics.defaultTrimEndSeconds
        onChangeTrim?(start, end)
    }

    @objc private func handleExportOrCancel() {
        if isCurrentlyExporting {
            onCancelExport?()
        } else {
            handleTrimEdited()
            onStartExport?()
        }
    }

    @objc private func handleRevealOutput() { onRevealOutput?() }
    @objc private func handleClose() { onClose?() }
}

extension NSTextField {
    fileprivate var currentEditorIsActive: Bool {
        currentEditor() != nil
    }
}

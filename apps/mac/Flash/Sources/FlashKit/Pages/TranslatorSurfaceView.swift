import AppKit

/// Raycast-inspired native dual-pane multiline Translator Studio (`layout.multiline == true`).
/// Matte canvas, top language bar (detected source -> target picker), 50/50 split source editor
/// and live translation output with pronunciation and character counter.
@MainActor
public final class TranslatorSurfaceView: NSView, NSTextViewDelegate {
    private let headerBar = NSView()
    private let sourceLangPill = NSTextField(labelWithString: "Auto-Detect")
    private let arrowLabel = NSTextField(labelWithString: "→")
    private let targetPopUp = NSPopUpButton(frame: .zero, pullsDown: false)
    private let headerDivider = NSView()

    private let panesContainer = NSView()
    private let paneDivider = NSView()

    // Left: source multiline editor
    private let sourceContainer = NSView()
    private let sourceHeading = NSTextField(labelWithString: "SOURCE")
    private let sourceScroll = NSScrollView()
    private let sourceTextView = TranslatorEditorTextView()
    private let sourcePlaceholder = NSTextField(labelWithString: "Type or paste text to translate…")
    private let charCountLabel = NSTextField(labelWithString: "0 chars")
    private let clearButton = NSButton(title: "Clear", target: nil, action: nil)

    // Right: translation output
    private let outputContainer = NSView()
    private let outputHeading = NSTextField(labelWithString: "TRANSLATION")
    private let routeBadge = NSTextField(labelWithString: "")
    private let outputScroll = NSScrollView()
    private let outputTextView = NSTextView()
    private let outputPlaceholder = NSTextField(labelWithString: "Translation appears here")
    private let pronunciationLabel = NSTextField(labelWithString: "")

    private var filterValues: [String] = []
    private var isSyncingText = false

    public var onTextChange: (@MainActor (String) -> Void)?
    public var onFilterSelect: (@MainActor (String) -> Void)?
    public var onActivatePrimary: (@MainActor () -> Void)?
    public var onEscape: (@MainActor () -> Void)?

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
        setAccessibilityIdentifier("flash.page.translator")

        setupHeader()
        setupSourcePane()
        setupOutputPane()

        panesContainer.translatesAutoresizingMaskIntoConstraints = false
        paneDivider.wantsLayer = true
        paneDivider.translatesAutoresizingMaskIntoConstraints = false

        panesContainer.addSubview(sourceContainer)
        panesContainer.addSubview(paneDivider)
        panesContainer.addSubview(outputContainer)

        addSubview(headerBar)
        addSubview(headerDivider)
        addSubview(panesContainer)

        NSLayoutConstraint.activate([
            headerBar.leadingAnchor.constraint(equalTo: leadingAnchor),
            headerBar.trailingAnchor.constraint(equalTo: trailingAnchor),
            headerBar.topAnchor.constraint(equalTo: topAnchor),
            headerBar.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.translatorHeaderHeight),

            headerDivider.leadingAnchor.constraint(equalTo: leadingAnchor),
            headerDivider.trailingAnchor.constraint(equalTo: trailingAnchor),
            headerDivider.topAnchor.constraint(equalTo: headerBar.bottomAnchor),
            headerDivider.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.translatorDividerWidth),

            panesContainer.leadingAnchor.constraint(equalTo: leadingAnchor),
            panesContainer.trailingAnchor.constraint(equalTo: trailingAnchor),
            panesContainer.topAnchor.constraint(equalTo: headerDivider.bottomAnchor),
            panesContainer.bottomAnchor.constraint(equalTo: bottomAnchor),

            sourceContainer.leadingAnchor.constraint(equalTo: panesContainer.leadingAnchor),
            sourceContainer.topAnchor.constraint(equalTo: panesContainer.topAnchor),
            sourceContainer.bottomAnchor.constraint(equalTo: panesContainer.bottomAnchor),
            sourceContainer.widthAnchor.constraint(
                equalTo: panesContainer.widthAnchor, multiplier: SurfaceCraftMetrics.translatorSplitRatio),

            paneDivider.leadingAnchor.constraint(equalTo: sourceContainer.trailingAnchor),
            paneDivider.topAnchor.constraint(equalTo: panesContainer.topAnchor),
            paneDivider.bottomAnchor.constraint(equalTo: panesContainer.bottomAnchor),
            paneDivider.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.translatorDividerWidth),

            outputContainer.leadingAnchor.constraint(equalTo: paneDivider.trailingAnchor),
            outputContainer.trailingAnchor.constraint(equalTo: panesContainer.trailingAnchor),
            outputContainer.topAnchor.constraint(equalTo: panesContainer.topAnchor),
            outputContainer.bottomAnchor.constraint(equalTo: panesContainer.bottomAnchor),
        ])
    }

    private func setupHeader() {
        headerBar.wantsLayer = true
        headerBar.translatesAutoresizingMaskIntoConstraints = false
        headerDivider.wantsLayer = true
        headerDivider.translatesAutoresizingMaskIntoConstraints = false

        sourceLangPill.font = SurfaceCraftMetrics.translatorLangPillFont
        sourceLangPill.textColor = FlashColor.textPrimary
        sourceLangPill.translatesAutoresizingMaskIntoConstraints = false

        arrowLabel.font = SurfaceCraftMetrics.translatorLangPillFont
        arrowLabel.textColor = FlashColor.textSecondary
        arrowLabel.translatesAutoresizingMaskIntoConstraints = false

        targetPopUp.font = SurfaceCraftMetrics.translatorLangPillFont
        targetPopUp.target = self
        targetPopUp.action = #selector(targetLanguageChanged(_:))
        targetPopUp.translatesAutoresizingMaskIntoConstraints = false
        targetPopUp.setAccessibilityIdentifier("flash.translator.target")

        headerBar.addSubview(sourceLangPill)
        headerBar.addSubview(arrowLabel)
        headerBar.addSubview(targetPopUp)

        let padH = SurfaceCraftMetrics.translatorHeaderPadH
        NSLayoutConstraint.activate([
            sourceLangPill.leadingAnchor.constraint(equalTo: headerBar.leadingAnchor, constant: padH),
            sourceLangPill.centerYAnchor.constraint(equalTo: headerBar.centerYAnchor),

            arrowLabel.centerXAnchor.constraint(equalTo: headerBar.centerXAnchor),
            arrowLabel.centerYAnchor.constraint(equalTo: headerBar.centerYAnchor),

            targetPopUp.trailingAnchor.constraint(equalTo: headerBar.trailingAnchor, constant: -padH),
            targetPopUp.centerYAnchor.constraint(equalTo: headerBar.centerYAnchor),
        ])
    }

    private func setupSourcePane() {
        sourceContainer.translatesAutoresizingMaskIntoConstraints = false

        sourceHeading.font = SurfaceCraftMetrics.translatorPaneLabelFont
        sourceHeading.textColor = FlashColor.textSecondary
        sourceHeading.translatesAutoresizingMaskIntoConstraints = false

        sourceTextView.isRichText = false
        sourceTextView.isAutomaticQuoteSubstitutionEnabled = false
        sourceTextView.isAutomaticDashSubstitutionEnabled = false
        sourceTextView.drawsBackground = false
        sourceTextView.font = SurfaceCraftMetrics.translatorSourceFont
        sourceTextView.textColor = FlashColor.textPrimary
        sourceTextView.insertionPointColor = FlashColor.textPrimary
        sourceTextView.textContainerInset = .zero
        sourceTextView.textContainer?.lineFragmentPadding = 0
        sourceTextView.isVerticallyResizable = true
        sourceTextView.isHorizontallyResizable = false
        sourceTextView.autoresizingMask = [.width]
        sourceTextView.delegate = self
        sourceTextView.onSubmit = { [weak self] in self?.onActivatePrimary?() }
        sourceTextView.onEscape = { [weak self] in self?.onEscape?() }
        sourceTextView.setAccessibilityIdentifier("flash.translator.source")

        sourceScroll.documentView = sourceTextView
        sourceScroll.drawsBackground = false
        sourceScroll.hasVerticalScroller = true
        sourceScroll.autohidesScrollers = true
        sourceScroll.scrollerStyle = .overlay
        sourceScroll.borderType = .noBorder
        sourceScroll.translatesAutoresizingMaskIntoConstraints = false

        sourcePlaceholder.font = SurfaceCraftMetrics.translatorSourceFont
        sourcePlaceholder.textColor = FlashColor.textTertiary
        sourcePlaceholder.translatesAutoresizingMaskIntoConstraints = false

        charCountLabel.font = SurfaceCraftMetrics.translatorMetaFont
        charCountLabel.textColor = FlashColor.textTertiary
        charCountLabel.translatesAutoresizingMaskIntoConstraints = false

        clearButton.isBordered = false
        clearButton.font = SurfaceCraftMetrics.translatorMetaFont
        clearButton.contentTintColor = FlashColor.textSecondary
        clearButton.target = self
        clearButton.action = #selector(clearClicked)
        clearButton.isHidden = true
        clearButton.translatesAutoresizingMaskIntoConstraints = false

        sourceContainer.addSubview(sourceHeading)
        sourceContainer.addSubview(sourceScroll)
        sourceContainer.addSubview(sourcePlaceholder)
        sourceContainer.addSubview(charCountLabel)
        sourceContainer.addSubview(clearButton)

        let pad = SurfaceCraftMetrics.translatorPanePad
        let gap = SurfaceCraftMetrics.translatorLabelGap
        NSLayoutConstraint.activate([
            sourceHeading.leadingAnchor.constraint(equalTo: sourceContainer.leadingAnchor, constant: pad),
            sourceHeading.topAnchor.constraint(equalTo: sourceContainer.topAnchor, constant: pad),

            sourceScroll.leadingAnchor.constraint(equalTo: sourceContainer.leadingAnchor, constant: pad),
            sourceScroll.trailingAnchor.constraint(equalTo: sourceContainer.trailingAnchor, constant: -pad),
            sourceScroll.topAnchor.constraint(equalTo: sourceHeading.bottomAnchor, constant: gap),
            sourceScroll.bottomAnchor.constraint(equalTo: charCountLabel.topAnchor, constant: -gap),

            sourcePlaceholder.leadingAnchor.constraint(equalTo: sourceScroll.leadingAnchor),
            sourcePlaceholder.topAnchor.constraint(equalTo: sourceScroll.topAnchor),

            charCountLabel.leadingAnchor.constraint(equalTo: sourceContainer.leadingAnchor, constant: pad),
            charCountLabel.bottomAnchor.constraint(equalTo: sourceContainer.bottomAnchor, constant: -gap),

            clearButton.trailingAnchor.constraint(equalTo: sourceContainer.trailingAnchor, constant: -pad),
            clearButton.centerYAnchor.constraint(equalTo: charCountLabel.centerYAnchor),
        ])
    }

    private func setupOutputPane() {
        outputContainer.translatesAutoresizingMaskIntoConstraints = false

        outputHeading.font = SurfaceCraftMetrics.translatorPaneLabelFont
        outputHeading.textColor = FlashColor.textSecondary
        outputHeading.translatesAutoresizingMaskIntoConstraints = false

        routeBadge.font = SurfaceCraftMetrics.translatorMetaFont
        routeBadge.textColor = FlashColor.textSecondary
        routeBadge.alignment = .right
        routeBadge.translatesAutoresizingMaskIntoConstraints = false

        outputTextView.isEditable = false
        outputTextView.isSelectable = true
        outputTextView.drawsBackground = false
        outputTextView.font = SurfaceCraftMetrics.translatorOutputFont
        outputTextView.textColor = FlashColor.textPrimary
        outputTextView.textContainerInset = .zero
        outputTextView.textContainer?.lineFragmentPadding = 0
        outputTextView.isVerticallyResizable = true
        outputTextView.isHorizontallyResizable = false
        outputTextView.autoresizingMask = [.width]
        outputTextView.setAccessibilityIdentifier("flash.translator.output")

        outputScroll.documentView = outputTextView
        outputScroll.drawsBackground = false
        outputScroll.hasVerticalScroller = true
        outputScroll.autohidesScrollers = true
        outputScroll.scrollerStyle = .overlay
        outputScroll.borderType = .noBorder
        outputScroll.translatesAutoresizingMaskIntoConstraints = false

        outputPlaceholder.font = SurfaceCraftMetrics.translatorOutputFont
        outputPlaceholder.textColor = FlashColor.textTertiary
        outputPlaceholder.translatesAutoresizingMaskIntoConstraints = false

        pronunciationLabel.font = SurfaceCraftMetrics.translatorPronunciationFont
        pronunciationLabel.textColor = FlashColor.textSecondary
        pronunciationLabel.lineBreakMode = .byTruncatingTail
        pronunciationLabel.isHidden = true
        pronunciationLabel.translatesAutoresizingMaskIntoConstraints = false

        outputContainer.addSubview(outputHeading)
        outputContainer.addSubview(routeBadge)
        outputContainer.addSubview(outputScroll)
        outputContainer.addSubview(outputPlaceholder)
        outputContainer.addSubview(pronunciationLabel)

        let pad = SurfaceCraftMetrics.translatorPanePad
        let gap = SurfaceCraftMetrics.translatorLabelGap
        NSLayoutConstraint.activate([
            outputHeading.leadingAnchor.constraint(equalTo: outputContainer.leadingAnchor, constant: pad),
            outputHeading.topAnchor.constraint(equalTo: outputContainer.topAnchor, constant: pad),

            routeBadge.trailingAnchor.constraint(equalTo: outputContainer.trailingAnchor, constant: -pad),
            routeBadge.centerYAnchor.constraint(equalTo: outputHeading.centerYAnchor),

            outputScroll.leadingAnchor.constraint(equalTo: outputContainer.leadingAnchor, constant: pad),
            outputScroll.trailingAnchor.constraint(equalTo: outputContainer.trailingAnchor, constant: -pad),
            outputScroll.topAnchor.constraint(equalTo: outputHeading.bottomAnchor, constant: gap),
            outputScroll.bottomAnchor.constraint(equalTo: pronunciationLabel.topAnchor, constant: -gap),

            outputPlaceholder.leadingAnchor.constraint(equalTo: outputScroll.leadingAnchor),
            outputPlaceholder.topAnchor.constraint(equalTo: outputScroll.topAnchor),

            pronunciationLabel.leadingAnchor.constraint(equalTo: outputContainer.leadingAnchor, constant: pad),
            pronunciationLabel.trailingAnchor.constraint(equalTo: outputContainer.trailingAnchor, constant: -pad),
            pronunciationLabel.bottomAnchor.constraint(equalTo: outputContainer.bottomAnchor, constant: -gap),
        ])
    }

    public func configure(
        queryText: String,
        primaryTitle: String?,
        primarySubtitle: String?,
        secondaryTitle: String?,
        filterOptions: [PluginRichUIState.FilterOption]
    ) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = SurfaceCraftMetrics.ooklaBg(dark: dark).cgColor
        headerDivider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        paneDivider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor

        if sourceTextView.string != queryText {
            isSyncingText = true
            sourceTextView.string = queryText
            isSyncingText = false
        }
        updateSourceChrome(for: queryText)

        let newValues = filterOptions.map(\.value)
        if newValues != filterValues || targetPopUp.numberOfItems != filterOptions.count {
            filterValues = newValues
            targetPopUp.removeAllItems()
            for opt in filterOptions {
                targetPopUp.addItem(withTitle: opt.title)
            }
        }
        if let selectedIdx = filterOptions.firstIndex(where: \.selected), selectedIdx < targetPopUp.numberOfItems {
            targetPopUp.selectItem(at: selectedIdx)
        }
        targetPopUp.isHidden = filterOptions.isEmpty

        let isEmptyPrompt =
            queryText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && (primaryTitle == nil || primaryTitle == "Type text to translate")
        if isEmptyPrompt {
            sourceLangPill.stringValue = "Auto-Detect"
            routeBadge.stringValue = primarySubtitle ?? ""
            outputTextView.string = ""
            outputPlaceholder.isHidden = false
            pronunciationLabel.isHidden = true
        } else {
            let translation = primaryTitle ?? ""
            let sub = primarySubtitle ?? ""
            if let arrowRange = sub.range(of: "→") {
                let left = sub[..<arrowRange.lowerBound].trimmingCharacters(in: .whitespaces)
                sourceLangPill.stringValue = left.isEmpty ? "Auto-Detect" : left
            } else {
                sourceLangPill.stringValue = "Auto-Detect"
            }
            routeBadge.stringValue = sub
            outputTextView.string = translation
            outputPlaceholder.isHidden = !translation.isEmpty
            if let sec = secondaryTitle, !sec.isEmpty, sec != translation {
                pronunciationLabel.stringValue = sec
                pronunciationLabel.isHidden = false
            } else {
                pronunciationLabel.isHidden = true
            }
        }
    }

    public func focusEditorIfNeeded() {
        guard let win = window, win.firstResponder !== sourceTextView else { return }
        win.makeFirstResponder(sourceTextView)
    }

    private func updateSourceChrome(for text: String) {
        let count = text.count
        sourcePlaceholder.isHidden = count > 0
        clearButton.isHidden = count == 0
        charCountLabel.stringValue = count == 1 ? "1 char" : "\(count) chars"
    }

    public func textDidChange(_ notification: Notification) {
        guard !isSyncingText else { return }
        let text = sourceTextView.string
        updateSourceChrome(for: text)
        onTextChange?(text)
    }

    @objc private func targetLanguageChanged(_ sender: NSPopUpButton) {
        let idx = sender.indexOfSelectedItem
        guard filterValues.indices.contains(idx) else { return }
        onFilterSelect?(filterValues[idx])
    }

    @objc private func clearClicked() {
        sourceTextView.string = ""
        updateSourceChrome(for: "")
        onTextChange?("")
    }
}

@MainActor
private final class TranslatorEditorTextView: NSTextView {
    var onSubmit: (@MainActor () -> Void)?
    var onEscape: (@MainActor () -> Void)?

    override func keyDown(with event: NSEvent) {
        let mods = event.modifierFlags.intersection(.chordModifiers)
        if event.charactersIgnoringModifiers == "\r" || event.charactersIgnoringModifiers == "\u{3}" {
            if mods.isEmpty || mods == .command {
                onSubmit?()
                return
            }
        }
        super.keyDown(with: event)
    }

    override func cancelOperation(_ sender: Any?) {
        onEscape?()
    }
}

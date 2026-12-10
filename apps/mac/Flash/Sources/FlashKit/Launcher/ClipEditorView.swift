import AppKit
import FlashCore

/// Lazy Stitch 8-col / 4-col split plain-text clip editor (`NSTextView`) + live QR preview card.
/// ⌘↵ pastes the edited text, ⇧⌘↵ copies it, and Esc returns to the clipboard list.
@MainActor
public final class ClipEditorView: NSView {
    public private(set) var hasBuiltEditor = false
    private var editorCard: NSView?
    private var scrollView: NSScrollView?
    public private(set) var textView: NSTextView?
    private var statsLabel: NSTextField?
    private var hintLabel: NSTextField?
    private var encodingLabel: NSTextField?
    private var qrCard: NSView?
    private var qrPlate: NSView?
    private var qrImageView: NSImageView?
    private var qrTypeLabel: NSTextField?
    private var qrCaptionLabel: NSTextField?

    public var onPaste: (@MainActor (String) -> Void)?
    public var onCopy: (@MainActor (String) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    public func open(text: String, in window: NSWindow?) {
        ensureEditor()
        textView?.string = text
        refreshStatsAndQR(for: text)
        refreshTheme()
        isHidden = false
        if let textView, let window {
            window.makeFirstResponder(textView)
        }
    }

    public func close() {
        isHidden = true
    }

    public var editedText: String {
        textView?.string ?? ""
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshTheme()
    }

    private func refreshTheme() {
        guard hasBuiltEditor else { return }
        editorCard?.layer?.backgroundColor = FlashColor.stitchCardFill(for: self)
        editorCard?.layer?.borderColor = FlashColor.stitchCardBorder(for: self)
        qrCard?.layer?.backgroundColor = FlashColor.stitchCardFill(for: self)
        qrCard?.layer?.borderColor = FlashColor.stitchCardBorder(for: self)
        qrPlate?.layer?.backgroundColor = FlashColor.stitchQRPlateCGColor
        qrTypeLabel?.textColor = FlashColor.stitchGrantedNSColor(for: self)
        textView?.textColor = FlashColor.textPrimary
        textView?.insertionPointColor = FlashColor.textPrimary
    }

    private func refreshStatsAndQR(for text: String) {
        let chars = text.count
        let lines = text.isEmpty ? 0 : text.split(separator: "\n", omittingEmptySubsequences: false).count
        let lineWord = lines == 1 ? "line" : "lines"
        statsLabel?.stringValue = "\(chars) chars \u{00b7} \(lines) \(lineWord)"

        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let isURL = trimmed.hasPrefix("https://") || trimmed.hasPrefix("http://")
        qrTypeLabel?.stringValue = isURL ? "URL" : "TEXT"

        if !trimmed.isEmpty, let qr = try? QRCode.encode(trimmed), let rendered = QRRenderer.render(qr) {
            qrImageView?.image = rendered.image
            qrCaptionLabel?.stringValue = isURL ? "Scan with iPhone camera to open link" : "Scan with iPhone camera"
        } else {
            qrImageView?.image = nil
            qrCaptionLabel?.stringValue = trimmed.isEmpty ? "Type text to preview QR" : "Content too long for QR"
        }
    }

    private func ensureEditor() {
        guard !hasBuiltEditor else { return }
        hasBuiltEditor = true

        let eyebrow = NSTextField(labelWithString: "PLAIN TEXT CONTENT")
        eyebrow.font = FlashFont.stitchMonitorEyebrow
        eyebrow.textColor = FlashColor.textSecondary
        eyebrow.translatesAutoresizingMaskIntoConstraints = false

        let stats = NSTextField(labelWithString: "")
        stats.font = FlashFont.stitchMonitorBadgeMono
        stats.textColor = FlashColor.textSecondary
        stats.alignment = .right
        stats.translatesAutoresizingMaskIntoConstraints = false

        let card = NSView()
        card.wantsLayer = true
        card.layer?.cornerRadius = StitchClipArgsMetrics.cardRadius
        card.layer?.borderWidth = PanelMetrics.dividerWidth
        card.translatesAutoresizingMaskIntoConstraints = false

        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.translatesAutoresizingMaskIntoConstraints = false

        let editor = ClipEditorTextView()
        editor.isEditable = true
        editor.isRichText = false
        editor.allowsUndo = true
        editor.drawsBackground = false
        editor.font = FlashFont.output
        editor.textColor = FlashColor.textPrimary
        editor.insertionPointColor = FlashColor.textPrimary
        editor.textContainerInset = NSSize(
            width: StitchClipArgsMetrics.editorPad,
            height: StitchClipArgsMetrics.editorPad
        )
        editor.isVerticallyResizable = true
        editor.isHorizontallyResizable = false
        editor.autoresizingMask = [.width]
        editor.setAccessibilityIdentifier("flash.clip.editor")
        editor.onKeyAction = { [weak self] action in
            guard let self else { return }
            switch action {
            case .paste: self.onPaste?(self.editedText)
            case .copy: self.onCopy?(self.editedText)
            case .close: self.onClose?()
            }
        }
        editor.onTextChanged = { [weak self] text in
            self?.refreshStatsAndQR(for: text)
        }
        scroll.documentView = editor
        card.addSubview(scroll)

        let encoding = NSTextField(labelWithString: "UTF-8 \u{00b7} LF")
        encoding.font = FlashFont.stitchMonitorEyebrow
        encoding.textColor = FlashColor.textSecondary
        encoding.translatesAutoresizingMaskIntoConstraints = false

        let hint = NSTextField(
            labelWithString: "\u{2318}\u{21b5} Paste \u{00b7} \u{21e7}\u{2318}\u{21b5} Copy \u{00b7} Esc Back")
        hint.font = FlashFont.stitchMonitorEyebrow
        hint.textColor = FlashColor.textSecondary
        hint.alignment = .right
        hint.translatesAutoresizingMaskIntoConstraints = false

        // Right Column: Live QR Preview Card
        let qrContainer = NSView()
        qrContainer.wantsLayer = true
        qrContainer.layer?.cornerRadius = StitchClipArgsMetrics.cardRadius
        qrContainer.layer?.borderWidth = PanelMetrics.dividerWidth
        qrContainer.translatesAutoresizingMaskIntoConstraints = false

        let qrHeader = NSTextField(labelWithString: "QR PREVIEW")
        qrHeader.font = FlashFont.stitchMonitorEyebrow
        qrHeader.textColor = FlashColor.textSecondary
        qrHeader.translatesAutoresizingMaskIntoConstraints = false

        let qrType = NSTextField(labelWithString: "TEXT")
        qrType.font = FlashFont.stitchMonitorBadgeMono
        qrType.alignment = .right
        qrType.translatesAutoresizingMaskIntoConstraints = false

        let plate = NSView()
        plate.wantsLayer = true
        plate.layer?.cornerRadius = StitchClipArgsMetrics.qrPlateRadius
        plate.translatesAutoresizingMaskIntoConstraints = false

        let imgView = NSImageView()
        imgView.imageScaling = .scaleProportionallyUpOrDown
        imgView.translatesAutoresizingMaskIntoConstraints = false
        plate.addSubview(imgView)

        let qrCaption = NSTextField(labelWithString: "Scan with iPhone camera")
        qrCaption.font = FlashFont.stitchMonitorEyebrow
        qrCaption.textColor = FlashColor.textSecondary
        qrCaption.alignment = .center
        qrCaption.lineBreakMode = .byWordWrapping
        qrCaption.maximumNumberOfLines = 2
        qrCaption.translatesAutoresizingMaskIntoConstraints = false

        for sub in [qrHeader, qrType, plate, qrCaption] {
            qrContainer.addSubview(sub)
        }
        for sub in [eyebrow, stats, card, encoding, hint, qrContainer] {
            addSubview(sub)
        }

        let pad = StitchClipArgsMetrics.outerPad
        let gap = StitchClipArgsMetrics.splitGap
        let smallGap = PanelMetrics.spaceS
        let qrPad = StitchClipArgsMetrics.qrCardPad
        let platePad = StitchClipArgsMetrics.qrPlatePad
        let plateSide = StitchClipArgsMetrics.qrPlateSize

        NSLayoutConstraint.activate([
            eyebrow.topAnchor.constraint(equalTo: topAnchor, constant: pad),
            eyebrow.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            stats.centerYAnchor.constraint(equalTo: eyebrow.centerYAnchor),
            stats.trailingAnchor.constraint(equalTo: card.trailingAnchor),

            card.topAnchor.constraint(equalTo: eyebrow.bottomAnchor, constant: smallGap),
            card.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            card.trailingAnchor.constraint(equalTo: qrContainer.leadingAnchor, constant: -gap),
            card.bottomAnchor.constraint(equalTo: encoding.topAnchor, constant: -smallGap),

            scroll.topAnchor.constraint(equalTo: card.topAnchor),
            scroll.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: card.bottomAnchor),

            encoding.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            encoding.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -StitchClipArgsMetrics.bottomClearance),
            hint.centerYAnchor.constraint(equalTo: encoding.centerYAnchor),
            hint.trailingAnchor.constraint(equalTo: card.trailingAnchor),

            qrContainer.topAnchor.constraint(equalTo: topAnchor, constant: pad),
            qrContainer.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            qrContainer.bottomAnchor.constraint(
                equalTo: bottomAnchor, constant: -StitchClipArgsMetrics.bottomClearance),
            qrContainer.widthAnchor.constraint(equalToConstant: StitchClipArgsMetrics.qrCardWidth),

            qrHeader.topAnchor.constraint(equalTo: qrContainer.topAnchor, constant: qrPad),
            qrHeader.leadingAnchor.constraint(equalTo: qrContainer.leadingAnchor, constant: qrPad),
            qrType.centerYAnchor.constraint(equalTo: qrHeader.centerYAnchor),
            qrType.trailingAnchor.constraint(equalTo: qrContainer.trailingAnchor, constant: -qrPad),

            plate.centerXAnchor.constraint(equalTo: qrContainer.centerXAnchor),
            plate.centerYAnchor.constraint(equalTo: qrContainer.centerYAnchor),
            plate.widthAnchor.constraint(equalToConstant: plateSide),
            plate.heightAnchor.constraint(equalToConstant: plateSide),

            imgView.topAnchor.constraint(equalTo: plate.topAnchor, constant: platePad),
            imgView.leadingAnchor.constraint(equalTo: plate.leadingAnchor, constant: platePad),
            imgView.trailingAnchor.constraint(equalTo: plate.trailingAnchor, constant: -platePad),
            imgView.bottomAnchor.constraint(equalTo: plate.bottomAnchor, constant: -platePad),

            qrCaption.leadingAnchor.constraint(equalTo: qrContainer.leadingAnchor, constant: qrPad),
            qrCaption.trailingAnchor.constraint(equalTo: qrContainer.trailingAnchor, constant: -qrPad),
            qrCaption.bottomAnchor.constraint(equalTo: qrContainer.bottomAnchor, constant: -qrPad),
        ])

        editorCard = card
        scrollView = scroll
        textView = editor
        statsLabel = stats
        encodingLabel = encoding
        hintLabel = hint
        qrCard = qrContainer
        qrPlate = plate
        qrImageView = imgView
        qrTypeLabel = qrType
        qrCaptionLabel = qrCaption
        refreshTheme()
    }
}

private final class ClipEditorTextView: NSTextView {
    enum KeyAction { case paste, copy, close }
    var onKeyAction: (@MainActor (KeyAction) -> Void)?
    var onTextChanged: (@MainActor (String) -> Void)?

    override func didChangeText() {
        super.didChangeText()
        onTextChanged?(string)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if event.keyCode == StitchClipArgsMetrics.returnKeyCode || event.keyCode == StitchClipArgsMetrics.enterKeyCode {
            if flags == [.command, .shift] {
                onKeyAction?(.copy)
                return true
            }
            if flags == .command {
                onKeyAction?(.paste)
                return true
            }
        }
        if event.keyCode == StitchClipArgsMetrics.escapeKeyCode && flags.isEmpty {
            onKeyAction?(.close)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}

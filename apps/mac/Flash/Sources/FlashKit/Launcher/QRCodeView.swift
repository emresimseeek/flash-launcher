import AppKit
import FlashCore
import UniformTypeIdentifiers

/// Lazy Stitch QR code display overlay built on first use.
/// Enter copies the rendered PNG; Save Image… writes PNG via `NSSavePanel`; Esc closes.
@MainActor
public final class QRCodeView: NSView {
    public private(set) var hasBuiltView = false
    public private(set) var currentText = ""
    public private(set) var currentPNG: Data?

    private var cardView: NSView?
    private var plateView: NSView?
    private var imageView: NSImageView?
    private var versionLabel: NSTextField?
    private var captionLabel: NSTextField?
    private var copyButton: QRStitchPillButton?
    private var saveButton: QRStitchPillButton?
    private var copyTextButton: QRStitchPillButton?

    public var onCopyPNG: (@MainActor (Data) -> Void)?
    public var onCopyText: (@MainActor (String) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    @discardableResult
    public func show(text: String) -> Bool {
        guard let qr = try? QRCode.encode(text), let rendered = QRRenderer.render(qr) else {
            return false
        }
        ensureView()
        currentText = text
        currentPNG = rendered.png
        imageView?.image = rendered.image
        versionLabel?.stringValue = "v\(qr.version) \u{00b7} \(qr.size)\u{00d7}\(qr.size)"
        captionLabel?.stringValue = "Scan with iPhone camera or copy PNG"
        refreshTheme()
        isHidden = false
        return true
    }

    public func close() {
        isHidden = true
        currentPNG = nil
        currentText = ""
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshTheme()
    }

    private func refreshTheme() {
        guard hasBuiltView else { return }
        cardView?.layer?.backgroundColor = FlashColor.stitchCardFill(for: self)
        cardView?.layer?.borderColor = FlashColor.stitchCardBorder(for: self)
        plateView?.layer?.backgroundColor = FlashColor.stitchQRPlateCGColor
        versionLabel?.textColor = FlashColor.stitchGrantedNSColor(for: self)
        copyButton?.refreshAppearance()
        saveButton?.refreshAppearance()
        copyTextButton?.refreshAppearance()
    }

    @objc private func copyPNGAction() {
        if let png = currentPNG {
            onCopyPNG?(png)
        }
    }

    @objc private func copyTextAction() {
        if !currentText.isEmpty {
            onCopyText?(currentText)
        }
    }

    @objc private func savePNGAction() {
        guard let png = currentPNG else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.nameFieldStringValue = "qr-code.png"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        try? png.write(to: url, options: .atomic)
    }

    private func ensureView() {
        guard !hasBuiltView else { return }
        hasBuiltView = true

        let card = NSView()
        card.wantsLayer = true
        card.layer?.cornerRadius = StitchClipArgsMetrics.cardRadius
        card.layer?.borderWidth = PanelMetrics.dividerWidth
        card.translatesAutoresizingMaskIntoConstraints = false

        let header = NSTextField(labelWithString: "QR CODE")
        header.font = FlashFont.stitchMonitorEyebrow
        header.textColor = FlashColor.textSecondary
        header.translatesAutoresizingMaskIntoConstraints = false

        let version = NSTextField(labelWithString: "")
        version.font = FlashFont.stitchMonitorBadgeMono
        version.alignment = .right
        version.translatesAutoresizingMaskIntoConstraints = false

        let plate = NSView()
        plate.wantsLayer = true
        plate.layer?.cornerRadius = StitchClipArgsMetrics.qrPlateRadius
        plate.translatesAutoresizingMaskIntoConstraints = false

        let img = NSImageView()
        img.imageScaling = .scaleProportionallyUpOrDown
        img.translatesAutoresizingMaskIntoConstraints = false
        img.setAccessibilityIdentifier("flash.qr.image")
        plate.addSubview(img)

        let caption = NSTextField(labelWithString: "")
        caption.font = FlashFont.stitchMonitorEyebrow
        caption.textColor = FlashColor.textSecondary
        caption.alignment = .center
        caption.translatesAutoresizingMaskIntoConstraints = false

        let copyBtn = QRStitchPillButton(
            title: "Copy Image", primary: true, target: self, action: #selector(copyPNGAction))
        copyBtn.keyEquivalent = "\r"
        copyBtn.setAccessibilityIdentifier("flash.qr.copyImage")

        let saveBtn = QRStitchPillButton(
            title: "Save Image…", primary: false, target: self, action: #selector(savePNGAction))
        saveBtn.setAccessibilityIdentifier("flash.qr.saveImage")

        let textBtn = QRStitchPillButton(
            title: "Copy Text", primary: false, target: self, action: #selector(copyTextAction))
        textBtn.setAccessibilityIdentifier("flash.qr.copyText")

        let buttons = NSStackView(views: [copyBtn, saveBtn, textBtn])
        buttons.orientation = .horizontal
        buttons.spacing = PanelMetrics.spaceS
        buttons.translatesAutoresizingMaskIntoConstraints = false

        for sub in [header, version, plate, caption, buttons] {
            card.addSubview(sub)
        }
        addSubview(card)

        let pad = StitchClipArgsMetrics.qrCardPad
        let gap = PanelMetrics.spaceM
        let platePad = StitchClipArgsMetrics.qrPlatePad
        let qrSide = StitchClipArgsMetrics.standaloneQRSide

        NSLayoutConstraint.activate([
            card.centerXAnchor.constraint(equalTo: centerXAnchor),
            card.centerYAnchor.constraint(equalTo: centerYAnchor),
            card.widthAnchor.constraint(equalToConstant: StitchClipArgsMetrics.standaloneCardWidth),

            header.topAnchor.constraint(equalTo: card.topAnchor, constant: pad),
            header.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: pad),
            version.centerYAnchor.constraint(equalTo: header.centerYAnchor),
            version.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -pad),

            plate.centerXAnchor.constraint(equalTo: card.centerXAnchor),
            plate.topAnchor.constraint(equalTo: header.bottomAnchor, constant: gap),
            plate.widthAnchor.constraint(equalToConstant: qrSide),
            plate.heightAnchor.constraint(equalToConstant: qrSide),

            img.topAnchor.constraint(equalTo: plate.topAnchor, constant: platePad),
            img.leadingAnchor.constraint(equalTo: plate.leadingAnchor, constant: platePad),
            img.trailingAnchor.constraint(equalTo: plate.trailingAnchor, constant: -platePad),
            img.bottomAnchor.constraint(equalTo: plate.bottomAnchor, constant: -platePad),

            caption.centerXAnchor.constraint(equalTo: card.centerXAnchor),
            caption.topAnchor.constraint(equalTo: plate.bottomAnchor, constant: PanelMetrics.spaceS),

            buttons.centerXAnchor.constraint(equalTo: card.centerXAnchor),
            buttons.topAnchor.constraint(equalTo: caption.bottomAnchor, constant: gap),
            buttons.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -pad),
        ])

        cardView = card
        plateView = plate
        imageView = img
        versionLabel = version
        captionLabel = caption
        copyButton = copyBtn
        saveButton = saveBtn
        copyTextButton = textBtn
        refreshTheme()
    }
}

@MainActor
final class QRStitchPillButton: NSButton {
    private let isPrimary: Bool

    init(title: String, primary: Bool, target: AnyObject?, action: Selector?) {
        self.isPrimary = primary
        super.init(frame: .zero)
        self.title = title
        self.target = target
        self.action = action
        self.isBordered = false
        self.bezelStyle = .inline
        self.font = FlashFont.stitchButtonMedium
        self.wantsLayer = true
        self.layer?.cornerRadius = StitchClipArgsMetrics.buttonRadius
        self.layer?.borderWidth = primary ? .zero : PanelMetrics.dividerWidth
        self.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: StitchClipArgsMetrics.buttonHeight)
        ])
        refreshAppearance()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override var intrinsicContentSize: NSSize {
        let base = super.intrinsicContentSize
        return NSSize(
            width: base.width + StitchClipArgsMetrics.buttonPadH * StitchMonitorMetrics.halfDivisor,
            height: StitchClipArgsMetrics.buttonHeight
        )
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshAppearance()
    }

    func refreshAppearance() {
        if isPrimary {
            layer?.backgroundColor = FlashColor.stitchPrimaryCGColor(for: self)
            contentTintColor = FlashColor.stitchPrimaryInkNSColor(for: self)
            attributedTitle = NSAttributedString(
                string: title,
                attributes: [
                    .font: FlashFont.stitchButtonMedium,
                    .foregroundColor: FlashColor.stitchPrimaryInkNSColor(for: self),
                ]
            )
        } else {
            layer?.backgroundColor = FlashColor.stitchPillCGColor(for: self)
            layer?.borderColor = FlashColor.stitchCardBorder(for: self)
            attributedTitle = NSAttributedString(
                string: title,
                attributes: [
                    .font: FlashFont.stitchButtonMedium,
                    .foregroundColor: FlashColor.textPrimary,
                ]
            )
        }
    }
}

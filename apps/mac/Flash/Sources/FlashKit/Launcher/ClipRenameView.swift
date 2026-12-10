import AppKit
import FlashCore

/// Lazy inline rename overlay for clipboard entries, hosted inside the non-activating launcher panel.
/// Return saves the custom title (empty clears it), and Esc cancels without stealing app activation.
@MainActor
public final class ClipRenameView: NSView, NSTextFieldDelegate {
    public private(set) var hasBuiltView = false
    public private(set) var activeClipID: String?
    public private(set) var textField: NSTextField?

    private var cardView: NSView?
    private var saveButton: QRStitchPillButton?
    private var cancelButton: QRStitchPillButton?

    public var onSave: (@MainActor (_ clipID: String, _ title: String) -> Void)?
    public var onCancel: (@MainActor () -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    public func open(clipID: String, currentTitle: String, in window: NSWindow?) {
        ensureView()
        activeClipID = clipID
        textField?.stringValue = currentTitle
        refreshTheme()
        isHidden = false
        if let field = textField, let window {
            window.makeFirstResponder(field)
            field.currentEditor()?.selectAll(nil)
        }
    }

    public func close() {
        isHidden = true
        activeClipID = nil
    }

    public func commit() {
        guard let clipID = activeClipID else { return }
        let value = textField?.stringValue ?? ""
        close()
        onSave?(clipID, value)
    }

    public func cancel() {
        guard activeClipID != nil || !isHidden else { return }
        close()
        onCancel?()
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshTheme()
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(NSResponder.insertNewline(_:)) {
            commit()
            return true
        }
        if selector == #selector(NSResponder.cancelOperation(_:)) {
            cancel()
            return true
        }
        return false
    }

    @objc private func saveAction() {
        commit()
    }

    @objc private func cancelAction() {
        cancel()
    }

    private func refreshTheme() {
        guard hasBuiltView else { return }
        cardView?.layer?.backgroundColor = FlashColor.stitchCardFill(for: self)
        cardView?.layer?.borderColor = FlashColor.stitchCardBorder(for: self)
        textField?.textColor = FlashColor.textPrimary
        saveButton?.refreshAppearance()
        cancelButton?.refreshAppearance()
    }

    private func ensureView() {
        guard !hasBuiltView else { return }
        hasBuiltView = true

        let card = NSView()
        card.wantsLayer = true
        card.layer?.cornerRadius = StitchClipArgsMetrics.cardRadius
        card.layer?.borderWidth = PanelMetrics.dividerWidth
        card.translatesAutoresizingMaskIntoConstraints = false

        let header = NSTextField(labelWithString: "RENAME CLIP")
        header.font = FlashFont.stitchMonitorEyebrow
        header.textColor = FlashColor.textSecondary
        header.translatesAutoresizingMaskIntoConstraints = false

        let hint = NSTextField(labelWithString: "Leave empty to clear the custom title.")
        hint.font = FlashFont.stitchArgText
        hint.textColor = FlashColor.textSecondary
        hint.translatesAutoresizingMaskIntoConstraints = false

        let field = NSTextField(string: "")
        field.font = FlashFont.output
        field.textColor = FlashColor.textPrimary
        field.placeholderString = "Custom title"
        field.isBezeled = true
        field.bezelStyle = .roundedBezel
        field.delegate = self
        field.translatesAutoresizingMaskIntoConstraints = false
        field.setAccessibilityIdentifier("flash.clip.rename.field")

        let cancelBtn = QRStitchPillButton(
            title: "Cancel", primary: false, target: self, action: #selector(cancelAction))
        cancelBtn.setAccessibilityIdentifier("flash.clip.rename.cancel")

        let saveBtn = QRStitchPillButton(
            title: "Save", primary: true, target: self, action: #selector(saveAction))
        saveBtn.setAccessibilityIdentifier("flash.clip.rename.save")

        let buttons = NSStackView(views: [cancelBtn, saveBtn])
        buttons.orientation = .horizontal
        buttons.spacing = PanelMetrics.spaceS
        buttons.translatesAutoresizingMaskIntoConstraints = false

        for sub in [header, hint, field, buttons] {
            card.addSubview(sub)
        }
        addSubview(card)

        let pad = StitchClipArgsMetrics.qrCardPad
        let gap = PanelMetrics.spaceM

        NSLayoutConstraint.activate([
            card.centerXAnchor.constraint(equalTo: centerXAnchor),
            card.centerYAnchor.constraint(equalTo: centerYAnchor),
            card.widthAnchor.constraint(equalToConstant: StitchClipArgsMetrics.standaloneCardWidth),

            header.topAnchor.constraint(equalTo: card.topAnchor, constant: pad),
            header.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: pad),
            header.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -pad),

            hint.topAnchor.constraint(equalTo: header.bottomAnchor, constant: PanelMetrics.spaceXS),
            hint.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: pad),
            hint.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -pad),

            field.topAnchor.constraint(equalTo: hint.bottomAnchor, constant: gap),
            field.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: pad),
            field.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -pad),
            field.heightAnchor.constraint(equalToConstant: PanelMetrics.footerButtonHeight),

            buttons.topAnchor.constraint(equalTo: field.bottomAnchor, constant: gap),
            buttons.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -pad),
            buttons.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -pad),
        ])

        cardView = card
        textField = field
        saveButton = saveBtn
        cancelButton = cancelBtn
        refreshTheme()
    }
}

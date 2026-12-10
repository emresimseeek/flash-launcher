import AppKit

/// Compact capsule pill rendered in the bottom-left of the launcher footer for either the
/// Nightly channel indicator (Option A) or a quiet clickable "Update ready" notification.
@MainActor
final class PanelFooterPillView: NSView {
    enum Style {
        case nightly
        case updateReady
    }

    let style: Style
    private let dot = NSView()
    private let label = NSTextField(labelWithString: "")
    var onPress: (@MainActor () -> Void)?

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    init(style: Style, title: String, identifier: String) {
        self.style = style
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay

        dot.wantsLayer = true
        dot.setAccessibilityElement(false)
        addSubview(dot)

        label.stringValue = title
        label.font = FlashFont.footerMedium
        label.alignment = .left
        label.lineBreakMode = .byTruncatingTail
        label.setAccessibilityElement(false)
        addSubview(label)

        setAccessibilityElement(true)
        setAccessibilityRole(style == .updateReady ? .button : .staticText)
        setAccessibilityIdentifier(identifier)
        setAccessibilityLabel(title)
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    func setTitle(_ title: String) {
        label.stringValue = title
        setAccessibilityLabel(title)
        needsLayout = true
    }

    var fittingWidth: CGFloat {
        let padH = PanelChromeMetrics.nightlyPillPadH
        let dotSide = PanelChromeMetrics.nightlyDotSize
        let gap = PanelChromeMetrics.nightlyPillGap
        let textWidth = RowLayout.textWidth(label)
        return padH + dotSide + gap + textWidth + padH
    }

    override func layout() {
        super.layout()
        let height = bounds.height
        let padH = PanelChromeMetrics.nightlyPillPadH
        let dotSide = PanelChromeMetrics.nightlyDotSize
        let gap = PanelChromeMetrics.nightlyPillGap
        dot.frame = NSRect(x: padH, y: RowLayout.centred(dotSide, in: height), width: dotSide, height: dotSide)
        dot.layer?.cornerRadius = dotSide / 2
        let textHeight = FlashFont.lineHeight(FlashFont.footerMedium)
        let textX = padH + dotSide + gap
        label.frame = NSRect(
            x: textX,
            y: RowLayout.centred(textHeight, in: height),
            width: max(bounds.width - textX - padH, 0),
            height: textHeight)
    }

    override func updateLayer() {
        applyColors()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    func applyColors() {
        guard let layer else { return }
        layer.cornerRadius = PanelChromeMetrics.nightlyPillHeight / 2
        layer.borderWidth = PanelChromeMetrics.dividerWidth
        switch style {
        case .nightly:
            let accent = FlashColor.nightlyAccent(for: self)
            layer.backgroundColor = FlashColor.nightlyPillBackground(for: self)
            layer.borderColor = FlashColor.nightlyPillBorder(for: self)
            dot.layer?.backgroundColor = accent.cgColor
            label.textColor = accent
        case .updateReady:
            let accent = FlashColor.updateAccent(for: self)
            layer.backgroundColor = FlashColor.updatePillBackground(for: self)
            layer.borderColor = FlashColor.updatePillBorder(for: self)
            dot.layer?.backgroundColor = accent.cgColor
            label.textColor = accent
        }
    }

    override func mouseDown(with event: NSEvent) {
        if let onPress {
            onPress()
        } else {
            super.mouseDown(with: event)
        }
    }

    override func accessibilityPerformPress() -> Bool {
        guard let onPress else { return false }
        onPress()
        return true
    }
}

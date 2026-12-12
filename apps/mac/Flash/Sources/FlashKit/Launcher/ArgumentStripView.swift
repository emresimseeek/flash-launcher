import AppKit
import FlashCore

/// Lazy Stitch inline `{argument}` pill strip for launcher rows and keyword-expansion prompts.
/// Controls are built on first `configure(arguments:)` call so cold show pays zero cost.
@MainActor
public final class ArgumentStripView: NSView {
    public private(set) var hasBuiltControls = false
    public private(set) var arguments: [ArgumentSpec] = []
    private var stack: NSStackView?
    private var controls: [NSControl] = []
    private var pills: [ArgumentPillView] = []

    public var onSubmit: (@MainActor ([String]) -> Void)?
    public var onCancel: (@MainActor () -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        translatesAutoresizingMaskIntoConstraints = false
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Configures the strip for `defs`. Empty `defs` hides the strip without building controls.
    public func configure(arguments defs: [ArgumentSpec]) {
        arguments = defs
        guard !defs.isEmpty else {
            isHidden = true
            return
        }
        ensureStack()
        rebuildControls(for: defs)
        isHidden = false
    }

    /// Current values in `arguments` order.
    public func values() -> [String] {
        zip(arguments, controls).map { def, control in
            if let popup = control as? NSPopUpButton {
                return popup.titleOfSelectedItem ?? def.defaultValue
            }
            if let field = control as? NSTextField {
                let text = field.stringValue
                return text.isEmpty ? def.defaultValue : text
            }
            return def.defaultValue
        }
    }

    /// Longest prefill taken from a selection; longer selections are cut.
    public static let prefillMaxCharacters = 256

    /// Puts `text` (trimmed, capped) into the first argument when it is an empty text field with no
    /// default; true when it did.
    @discardableResult
    public func prefillFirstEmpty(_ text: String) -> Bool {
        let trimmed = String(
            text.trimmingCharacters(in: .whitespacesAndNewlines).prefix(Self.prefillMaxCharacters))
        guard !trimmed.isEmpty, let def = arguments.first, def.options.isEmpty, def.defaultValue.isEmpty,
            let field = controls.first as? NSTextField, field.stringValue.isEmpty
        else { return false }
        field.stringValue = trimmed
        return true
    }

    /// True when every required argument has a non-empty value (typed or default).
    public var isValid: Bool {
        let current = values()
        for (def, value) in zip(arguments, current) where def.isRequired {
            if value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return false
            }
        }
        return true
    }

    /// Moves keyboard focus to the first argument control.
    @discardableResult
    public func focusFirst(in window: NSWindow?) -> Bool {
        guard let first = controls.first, let window else { return false }
        let ok = window.makeFirstResponder(first)
        if ok {
            setFocusedPill(at: 0)
        }
        return ok
    }

    private func setFocusedPill(at activeIndex: Int?) {
        for (idx, pill) in pills.enumerated() {
            pill.isFocusedPill = (idx == activeIndex)
        }
    }

    private func ensureStack() {
        guard stack == nil else { return }
        hasBuiltControls = true
        let row = NSStackView()
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = StitchClipArgsMetrics.argStripGap
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor),
            row.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            row.topAnchor.constraint(equalTo: topAnchor),
            row.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        stack = row
    }

    private func rebuildControls(for defs: [ArgumentSpec]) {
        guard let stack else { return }
        for view in stack.arrangedSubviews {
            stack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        controls = []
        pills = []
        for (index, def) in defs.enumerated() {
            let control: NSControl
            let fieldWidth: CGFloat
            if !def.options.isEmpty {
                let popup = NSPopUpButton(frame: .zero, pullsDown: false)
                popup.isBordered = false
                popup.font = FlashFont.stitchArgText
                popup.addItems(withTitles: def.options)
                if !def.defaultValue.isEmpty, def.options.contains(def.defaultValue) {
                    popup.selectItem(withTitle: def.defaultValue)
                }
                popup.setAccessibilityIdentifier("flash.launcher.arg.\(index)")
                control = popup
                fieldWidth = StitchClipArgsMetrics.argPopupWidth
            } else {
                let field = NSTextField(string: def.defaultValue)
                field.placeholderString = def.name
                field.isBordered = false
                field.isBezeled = false
                field.drawsBackground = false
                field.focusRingType = .none
                field.font = FlashFont.stitchArgText
                field.textColor = FlashColor.textPrimary
                field.delegate = self
                field.setAccessibilityIdentifier("flash.launcher.arg.\(index)")
                control = field
                fieldWidth = StitchClipArgsMetrics.argFieldWidth
            }
            let pill = ArgumentPillView(label: def.name, control: control, controlWidth: fieldWidth)
            stack.addArrangedSubview(pill)
            controls.append(control)
            pills.append(pill)
        }
        for i in 0..<controls.count where i + 1 < controls.count {
            controls[i].nextKeyView = controls[i + 1]
        }
    }
}

@MainActor
private final class ArgumentPillView: NSView {
    private let prefixLabel = NSTextField(labelWithString: "")
    var isFocusedPill = false {
        didSet { applyTheme() }
    }

    init(label: String, control: NSControl, controlWidth: CGFloat) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = StitchClipArgsMetrics.argPillRadius
        layer?.borderWidth = PanelMetrics.dividerWidth
        translatesAutoresizingMaskIntoConstraints = false

        prefixLabel.stringValue = "\(label):"
        prefixLabel.font = FlashFont.stitchArgText
        prefixLabel.textColor = FlashColor.textSecondary
        prefixLabel.translatesAutoresizingMaskIntoConstraints = false
        prefixLabel.setContentHuggingPriority(.required, for: .horizontal)

        control.translatesAutoresizingMaskIntoConstraints = false
        addSubview(prefixLabel)
        addSubview(control)

        let padH = StitchClipArgsMetrics.argPillPadH
        let gap = StitchClipArgsMetrics.argInnerGap
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: StitchClipArgsMetrics.argPillHeight),
            prefixLabel.leadingAnchor.constraint(equalTo: leadingAnchor, constant: padH),
            prefixLabel.centerYAnchor.constraint(equalTo: centerYAnchor),
            control.leadingAnchor.constraint(equalTo: prefixLabel.trailingAnchor, constant: gap),
            control.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -padH),
            control.centerYAnchor.constraint(equalTo: centerYAnchor),
            control.widthAnchor.constraint(equalToConstant: controlWidth),
        ])
        applyTheme()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyTheme()
    }

    private func applyTheme() {
        layer?.backgroundColor =
            isFocusedPill
            ? FlashColor.stitchPillCGColor(for: self)
            : FlashColor.stitchCardFill(for: self)
        layer?.borderColor =
            isFocusedPill
            ? FlashColor.stitchFocusRimCGColor(for: self)
            : FlashColor.stitchCardBorder(for: self)
    }
}

extension ArgumentStripView: NSTextFieldDelegate {
    public func controlTextDidBeginEditing(_ obj: Notification) {
        guard let field = obj.object as? NSControl,
            let index = controls.firstIndex(where: { $0 === field })
        else { return }
        setFocusedPill(at: index)
    }

    public func controlTextDidEndEditing(_ obj: Notification) {
        setFocusedPill(at: nil)
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if commandSelector == #selector(NSResponder.insertNewline(_:)) {
            if isValid {
                onSubmit?(values())
            }
            return true
        }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
            onCancel?()
            return true
        }
        return false
    }
}

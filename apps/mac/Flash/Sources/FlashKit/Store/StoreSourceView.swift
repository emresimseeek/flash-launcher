import AppKit
import FlashCore

/// Read-only, selectable monospaced source viewer rendered beside the 220 pt file list in the
/// Store Source scope, framed in a Stitch Obsidian / Warm Cream code container.
@MainActor
public final class StoreSourcePaneView: NSView {
    private let card = NSView()
    private let scrollView: NSScrollView
    private let textView: NSTextView?

    public override init(frame frameRect: NSRect) {
        self.scrollView = NSTextView.scrollableTextView()
        self.textView = scrollView.documentView as? NSTextView
        super.init(frame: frameRect)
        setAccessibilityIdentifier("flash.store.source.pane")

        card.wantsLayer = true
        card.layer?.cornerRadius = StitchStoreMetrics.drawerCodeRadius
        card.layer?.borderWidth = PageMetrics.dividerWidth
        card.translatesAutoresizingMaskIntoConstraints = false
        addSubview(card)

        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(scrollView)

        if let tv = textView {
            tv.isEditable = false
            tv.isSelectable = true
            tv.drawsBackground = false
            tv.font = FlashFont.output
            tv.textColor = FlashColor.textSecondary
            tv.textContainerInset = NSSize(
                width: StitchStoreMetrics.drawerCodePad,
                height: StitchStoreMetrics.drawerCodePad
            )
        }

        NSLayoutConstraint.activate([
            card.leadingAnchor.constraint(equalTo: leadingAnchor, constant: StitchStoreMetrics.drawerListPad),
            card.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -StitchStoreMetrics.drawerListPad),
            card.topAnchor.constraint(equalTo: topAnchor, constant: StitchStoreMetrics.drawerListPad),
            card.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -StitchStoreMetrics.bottomClearance),
            scrollView.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            scrollView.topAnchor.constraint(equalTo: card.topAnchor),
            scrollView.bottomAnchor.constraint(equalTo: card.bottomAnchor),
        ])
        refreshColors()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshColors()
    }

    private func refreshColors() {
        card.layer?.backgroundColor = FlashColor.cgColor(FlashColor.bgCard, for: self)
        card.layer?.borderColor = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
    }

    /// Displays `lines` returned by `Core.storeDetail(itemKey:)` for the selected source file.
    public func update(lines: [StoreDetailLine]) {
        guard let tv = textView else { return }
        let combined =
            lines
            .filter { $0.kind == .code || $0.kind == .note }
            .map(\.text)
            .joined(separator: "\n\n")
        tv.string = combined
        tv.scrollToBeginningOfDocument(nil)
    }

    /// Current rendered source text, exposed for unit tests.
    public var displayedText: String {
        textView?.string ?? ""
    }

    /// Clears the displayed source text.
    public func clear() {
        textView?.string = ""
    }
}

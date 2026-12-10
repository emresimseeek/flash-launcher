import AppKit
import FlashCore

/// Read-only, scrollable TextKit 2 document pane for compiled plugin detail pages, reading pages,
/// and `help.md` in plugin settings.
@MainActor
public final class DocumentPane: NSView, NSTextViewDelegate {
    private let scrollView = NSScrollView()
    private let textView = NSTextView()
    private let metaDivider = NSView()
    private let metaScroll = NSScrollView()
    private let metaStack = NSStackView()
    private var showsMetadataSidebar = false
    private var linkRanges: [(range: NSRange, url: URL)] = []
    private var focusedLinkIndex: Int?
    private var lastFocusedTextRange: NSTextRange?

    /// Called when the user clicks or activates a link; the app routes it through `OPEN_URL`.
    public var onOpenLink: ((URL) -> Void)?

    /// Plain text currently shown in the pane.
    public var bodyText: String { textView.string }

    /// True while TextKit 2 (`NSTextLayoutManager`) remains active (never fell back to `NSLayoutManager`).
    public var usesTextKit2: Bool { textView.textLayoutManager != nil }

    /// Currently focused link URL (moved with Tab / Shift-Tab), if any.
    public var focusedLinkURL: URL? {
        guard let idx = focusedLinkIndex, linkRanges.indices.contains(idx) else { return nil }
        return linkRanges[idx].url
    }

    /// Host name of the focused link for footer display ("Open <host>").
    public var focusedLinkHost: String? {
        focusedLinkURL?.host ?? focusedLinkURL?.scheme
    }

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        textView.isEditable = false
        textView.isSelectable = false
        textView.isRichText = true
        textView.drawsBackground = false
        textView.delegate = self
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.textContainerInset = NSSize(
            width: StitchPagesMetrics.detailPad,
            height: StitchPagesMetrics.detailPad
        )
        textView.textContainer?.widthTracksTextView = true
        textView.setAccessibilityRole(.staticText)
        textView.setAccessibilityIdentifier("flash.page.document")

        scrollView.documentView = textView
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder

        metaDivider.wantsLayer = true
        metaDivider.isHidden = true

        metaStack.orientation = .vertical
        metaStack.alignment = .leading
        metaStack.spacing = StitchPagesMetrics.detailMetaGap
        metaStack.edgeInsets = NSEdgeInsets(
            top: StitchPagesMetrics.detailPad,
            left: StitchPagesMetrics.detailPad,
            bottom: StitchPagesMetrics.formBottomClearance,
            right: StitchPagesMetrics.detailPad
        )
        metaStack.translatesAutoresizingMaskIntoConstraints = false

        let metaClipDoc = FlippedMetaDocumentView()
        metaClipDoc.addSubview(metaStack)
        NSLayoutConstraint.activate([
            metaStack.leadingAnchor.constraint(equalTo: metaClipDoc.leadingAnchor),
            metaStack.trailingAnchor.constraint(equalTo: metaClipDoc.trailingAnchor),
            metaStack.topAnchor.constraint(equalTo: metaClipDoc.topAnchor),
            metaStack.bottomAnchor.constraint(lessThanOrEqualTo: metaClipDoc.bottomAnchor),
        ])

        metaScroll.wantsLayer = true
        metaScroll.documentView = metaClipDoc
        metaScroll.hasVerticalScroller = true
        metaScroll.hasHorizontalScroller = false
        metaScroll.autohidesScrollers = true
        metaScroll.scrollerStyle = .overlay
        metaScroll.drawsBackground = false
        metaScroll.borderType = .noBorder
        metaScroll.isHidden = true

        addSubview(scrollView)
        addSubview(metaDivider)
        addSubview(metaScroll)
        refreshTheme()
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshTheme()
    }

    private func refreshTheme() {
        metaDivider.layer?.backgroundColor = FlashColor.stitchCardBorder(for: self)
        metaScroll.layer?.backgroundColor = FlashColor.stitchMetaSidebarCGColor(for: self)
    }

    public override func layout() {
        super.layout()
        if showsMetadataSidebar {
            let divW = PageMetrics.dividerWidth
            if bounds.width < StitchPagesMetrics.detailNarrowStackWidth {
                let metaH = (bounds.height * StitchPagesMetrics.detailStackedMetaFraction).rounded(.down)
                let bodyH = max(.zero, bounds.height - metaH - divW)
                metaScroll.frame = NSRect(x: .zero, y: .zero, width: bounds.width, height: metaH)
                metaDivider.frame = NSRect(x: .zero, y: metaH, width: bounds.width, height: divW)
                scrollView.frame = NSRect(x: .zero, y: metaH + divW, width: bounds.width, height: bodyH)
                if let doc = metaScroll.documentView {
                    let fittedH = max(metaScroll.bounds.height, metaStack.fittingSize.height)
                    doc.frame = NSRect(x: .zero, y: .zero, width: bounds.width, height: fittedH)
                }
            } else {
                let bodyW = (bounds.width * StitchPagesMetrics.detailBodyFraction).rounded(.down)
                let metaW = max(.zero, bounds.width - bodyW - divW)
                scrollView.frame = NSRect(x: .zero, y: .zero, width: bodyW, height: bounds.height)
                metaDivider.frame = NSRect(x: bodyW, y: .zero, width: divW, height: bounds.height)
                metaScroll.frame = NSRect(x: bodyW + divW, y: .zero, width: metaW, height: bounds.height)
                if let doc = metaScroll.documentView {
                    let fittedH = max(metaScroll.bounds.height, metaStack.fittingSize.height)
                    doc.frame = NSRect(x: .zero, y: .zero, width: metaW, height: fittedH)
                }
            }
        } else {
            scrollView.frame = bounds
            metaDivider.frame = .zero
            metaScroll.frame = .zero
        }
    }

    /// Renders compiled `[DocRun]`s into the text view and splits `.meta` blocks into the 38% Stitch
    /// metadata sidebar when present.
    public func show(runs: [DocRun], images: [String: NSImage] = [:]) {
        let metaRuns = runs.filter { $0.block == .meta }
        let bodyRuns = metaRuns.isEmpty ? runs : runs.filter { $0.block != .meta }
        let built = Self.buildAttributedString(runs: bodyRuns, images: images)
        linkRanges = built.links
        focusedLinkIndex = nil
        clearLinkFocusRendering()
        textView.textStorage?.setAttributedString(built.attributed)
        textView.scrollToBeginningOfDocument(nil)
        rebuildMetadataSidebar(from: metaRuns)
    }

    /// Clears the pane.
    public func clear() {
        linkRanges = []
        focusedLinkIndex = nil
        clearLinkFocusRendering()
        textView.textStorage?.setAttributedString(NSAttributedString())
        rebuildMetadataSidebar(from: [])
    }

    private func rebuildMetadataSidebar(from metaRuns: [DocRun]) {
        for view in metaStack.arrangedSubviews {
            metaStack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        guard !metaRuns.isEmpty else {
            showsMetadataSidebar = false
            metaDivider.isHidden = true
            metaScroll.isHidden = true
            needsLayout = true
            return
        }
        var pairs: [(label: String, value: String)] = []
        var currentBlock: UInt32?
        var curLabel = ""
        var curValue = ""
        for run in metaRuns {
            if currentBlock != run.blockNo {
                if currentBlock != nil, !curLabel.isEmpty || !curValue.isEmpty {
                    pairs.append((curLabel, curValue))
                }
                currentBlock = run.blockNo
                curLabel = ""
                curValue = ""
            }
            if run.style.contains(.metaLabel) {
                curLabel += run.text
            } else {
                curValue += run.text
            }
        }
        if currentBlock != nil, !curLabel.isEmpty || !curValue.isEmpty {
            pairs.append((curLabel, curValue))
        }
        for (idx, pair) in pairs.enumerated() {
            if idx > 0 {
                let rule = NSView()
                rule.wantsLayer = true
                rule.layer?.backgroundColor = FlashColor.stitchCardBorder(for: self)
                rule.translatesAutoresizingMaskIntoConstraints = false
                rule.heightAnchor.constraint(equalToConstant: PageMetrics.dividerWidth).isActive = true
                metaStack.addArrangedSubview(rule)
                rule.widthAnchor.constraint(
                    equalTo: metaStack.widthAnchor,
                    constant: -StitchPagesMetrics.detailPad * StitchMonitorMetrics.halfDivisor
                ).isActive = true
            }
            let block = NSStackView()
            block.orientation = .vertical
            block.alignment = .leading
            block.spacing = StitchPagesMetrics.detailMetaInnerGap
            let labelField = NSTextField(labelWithString: pair.label.uppercased())
            labelField.font = FlashFont.stitchMonitorEyebrow
            labelField.textColor = FlashColor.textSecondary
            let valueField = NSTextField(wrappingLabelWithString: pair.value)
            valueField.font = FlashFont.stitchButtonMedium
            let lower = pair.value.lowercased()
            let positive = lower.contains("passed") || lower.contains("ready") || lower == "open"
            valueField.textColor = positive ? FlashColor.stitchGrantedNSColor(for: self) : FlashColor.textPrimary
            block.addArrangedSubview(labelField)
            block.addArrangedSubview(valueField)
            metaStack.addArrangedSubview(block)
        }
        showsMetadataSidebar = !pairs.isEmpty
        metaDivider.isHidden = !showsMetadataSidebar
        metaScroll.isHidden = !showsMetadataSidebar
        needsLayout = true
    }

    /// Moves keyboard link focus forward or backward; returns true when a link is focused.
    @discardableResult
    public func moveLinkFocus(reverse: Bool) -> Bool {
        guard !linkRanges.isEmpty else { return false }
        let next: Int
        if let cur = focusedLinkIndex {
            next =
                reverse
                ? (cur - 1 + linkRanges.count) % linkRanges.count
                : (cur + 1) % linkRanges.count
        } else {
            next = reverse ? linkRanges.count - 1 : 0
        }
        focusedLinkIndex = next
        applyLinkFocusRendering(nsRange: linkRanges[next].range)
        textView.scrollRangeToVisible(linkRanges[next].range)
        return true
    }

    /// Scrolls vertically by one line or one page.
    public func scrollBy(lines: Int) {
        if lines > 0 {
            for _ in 0..<lines { textView.scrollLineDown(nil) }
        } else if lines < 0 {
            for _ in 0..<(-lines) { textView.scrollLineUp(nil) }
        }
    }

    /// Scrolls by a full viewport page.
    public func scrollPage(down: Bool) {
        if down {
            textView.scrollPageDown(nil)
        } else {
            textView.scrollPageUp(nil)
        }
    }

    public func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        if let url = link as? URL {
            onOpenLink?(url)
            return true
        }
        if let str = link as? String, let url = URL(string: str) {
            onOpenLink?(url)
            return true
        }
        return false
    }

    private func clearLinkFocusRendering() {
        guard let tlm = textView.textLayoutManager, let prev = lastFocusedTextRange else { return }
        tlm.removeRenderingAttribute(.backgroundColor, for: prev)
        lastFocusedTextRange = nil
    }

    private func applyLinkFocusRendering(nsRange: NSRange) {
        clearLinkFocusRendering()
        guard let tlm = textView.textLayoutManager,
            let content = tlm.textContentManager as? NSTextContentStorage
        else { return }
        let docStart = content.documentRange.location
        guard
            let start = content.location(docStart, offsetBy: nsRange.location),
            let end = content.location(start, offsetBy: nsRange.length),
            let textRange = NSTextRange(location: start, end: end)
        else { return }
        tlm.setRenderingAttributes(
            [.backgroundColor: FlashColor.fillSelected],
            for: textRange
        )
        lastFocusedTextRange = textRange
    }

    /// Pure builder mapping `[DocRun]` to an `NSAttributedString` and extracted link ranges.
    public static func buildAttributedString(
        runs: [DocRun], images: [String: NSImage] = [:]
    ) -> (attributed: NSAttributedString, links: [(range: NSRange, url: URL)]) {
        let out = NSMutableAttributedString()
        var links: [(range: NSRange, url: URL)] = []
        var lastBlockNo: UInt32?

        for run in runs {
            let isNewBlock = lastBlockNo != run.blockNo
            if isNewBlock, lastBlockNo != nil {
                out.append(NSAttributedString(string: "\n"))
            }
            lastBlockNo = run.blockNo

            let pStyle = paragraphStyle(for: run)
            let prefix = isNewBlock ? blockPrefix(for: run) : inlinePrefix(for: run)
            if !prefix.isEmpty {
                out.append(
                    NSAttributedString(
                        string: prefix,
                        attributes: [
                            .font: font(for: run),
                            .foregroundColor: FlashColor.textSecondary,
                            .paragraphStyle: pStyle,
                        ]))
            }

            if run.style.contains(.image), let img = images[run.target] {
                let attachment = NSTextAttachment()
                attachment.image = img
                let imgStr = NSMutableAttributedString(attachment: attachment)
                imgStr.addAttribute(
                    .paragraphStyle, value: pStyle, range: NSRange(location: 0, length: imgStr.length))
                out.append(imgStr)
                continue
            }

            var attrs: [NSAttributedString.Key: Any] = [
                .font: font(for: run),
                .foregroundColor: foregroundColor(for: run),
                .paragraphStyle: pStyle,
            ]
            if run.block == .code || run.style.contains(.code) {
                attrs[.backgroundColor] = FlashColor.fillCode
            }
            if run.style.contains(.underline) {
                attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue
            }
            if run.style.contains(.strike) {
                attrs[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
            }
            let startOffset = out.length
            let text = run.block == .rule ? "────────────────────" : run.text
            if run.style.contains(.link), let url = URL(string: run.target) {
                attrs[.link] = url
                attrs[.foregroundColor] = FlashColor.accentText
                let range = NSRange(location: startOffset, length: (text as NSString).length)
                if range.length > 0 {
                    links.append((range: range, url: url))
                }
            }
            out.append(NSAttributedString(string: text, attributes: attrs))
        }
        return (out, links)
    }

    private static func font(for run: DocRun) -> NSFont {
        if run.block == .code || run.style.contains(.code) {
            return FlashFont.code
        }
        if run.block == .title {
            return FlashFont.heading1
        }
        if run.block == .heading {
            switch run.level {
            case 1: return FlashFont.heading1
            case 2: return FlashFont.heading2
            case 3: return FlashFont.heading3
            default: return FlashFont.headingSub
            }
        }
        let bold =
            run.style.contains(.strong) || run.style.contains(.headerCell)
            || run.style.contains(.metaLabel)
        let italic = run.style.contains(.emphasis)
        if bold && italic { return FlashFont.bodyBoldItalic }
        if bold { return FlashFont.bodyBold }
        if italic { return FlashFont.bodyItalic }
        return FlashFont.body
    }

    private static func foregroundColor(for run: DocRun) -> NSColor {
        if run.style.contains(.metaLabel) || run.block == .rule {
            return FlashColor.textSecondary
        }
        return FlashColor.textPrimary
    }

    private static func paragraphStyle(for run: DocRun) -> NSParagraphStyle {
        let style = NSMutableParagraphStyle()
        style.paragraphSpacing = PageMetrics.blockGap
        switch run.block {
        case .meta:
            style.tabStops = [NSTextTab(textAlignment: .left, location: PageMetrics.metaLabelWidth)]
        case .listItem, .quote:
            let indent = PageMetrics.listIndent * CGFloat(max(1, Int(run.level)))
            style.headIndent = indent
            style.firstLineHeadIndent = indent
        case .tableRow:
            let col = PageMetrics.metaLabelWidth
            style.tabStops = (1...6).map {
                NSTextTab(textAlignment: .left, location: col * CGFloat($0))
            }
        default:
            break
        }
        return style
    }

    private static func blockPrefix(for run: DocRun) -> String {
        switch run.block {
        case .listItem:
            if run.style.contains(.taskDone) { return "☑ " }
            if run.style.contains(.taskOpen) { return "☐ " }
            if run.style.contains(.ordered) { return "\(run.number). " }
            return "• "
        case .quote:
            return "│ "
        case .attachment:
            return "📎 "
        default:
            return ""
        }
    }

    private static func inlinePrefix(for run: DocRun) -> String {
        if run.style.contains(.lineBreak) {
            return "\n"
        }
        if run.block == .meta, !run.style.contains(.metaLabel) {
            return "\t"
        }
        if run.block == .tableRow,
            run.style.contains(.cell) || run.style.contains(.headerCell)
        {
            return "\t"
        }
        return ""
    }
}

private final class FlippedMetaDocumentView: NSView {
    override var isFlipped: Bool { true }
}

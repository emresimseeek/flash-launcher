import AppKit
import FlashCore

/// Display model for the Clipboard History split-pane right preview card.
public struct ClipboardPreviewContent: Equatable {
    public enum Body: Equatable {
        case text(String)
        case color(rgba: UInt32, description: String)
        case image(NSImage)
        case files(String)
        case empty
    }

    public var body: Body
    public var sourceLabel: String
    public var metaLabel: String
    public var appName: String
    public var appIcon: NSImage?
    public var contentType: String
    public var detailStats: String
    public var copiedAgo: String
    public var linkHost: String
    public var isMonospace: Bool

    public init(
        body: Body,
        sourceLabel: String,
        metaLabel: String,
        appName: String = "",
        appIcon: NSImage? = nil,
        contentType: String = "",
        detailStats: String = "",
        copiedAgo: String = "",
        linkHost: String = "",
        isMonospace: Bool = false
    ) {
        self.body = body
        self.sourceLabel = sourceLabel
        self.metaLabel = metaLabel
        self.appName = appName
        self.appIcon = appIcon
        self.contentType = contentType
        self.detailStats = detailStats
        self.copiedAgo = copiedAgo
        self.linkHost = linkHost
        self.isMonospace = isMonospace
    }

    public static var empty: ClipboardPreviewContent {
        ClipboardPreviewContent(body: .empty, sourceLabel: "", metaLabel: "")
    }

    /// Builds a preview model from a loaded clipboard payload and resolved source app name.
    public static func make(
        payload: ClipPayload,
        sourceName: String?,
        sourceIcon: NSImage? = nil,
        copiedAgo: String = "",
        image: NSImage? = nil,
        homeFolder: String = NSHomeDirectory()
    ) -> ClipboardPreviewContent {
        let cleanApp = sourceName.flatMap { $0.isEmpty ? nil : $0 } ?? "Clipboard"
        let source = sourceName.flatMap { $0.isEmpty ? nil : "Copied from \($0)" } ?? "Clipboard"
        switch payload.kind {
        case .text:
            let trimmed = payload.text.trimmingCharacters(in: .whitespacesAndNewlines)
            if let rgba = FlashColor.parseHexColor(trimmed) {
                let red = (rgba >> 24) & 0xFF
                let green = (rgba >> 16) & 0xFF
                let blue = (rgba >> 8) & 0xFF
                let summary = "\(trimmed.uppercased())\nrgb(\(red), \(green), \(blue))"
                return ClipboardPreviewContent(
                    body: .color(rgba: rgba, description: summary),
                    sourceLabel: source,
                    metaLabel: "\(trimmed.uppercased()) \u{2022} Color",
                    appName: cleanApp,
                    appIcon: sourceIcon,
                    contentType: "Color",
                    detailStats: "\(trimmed.uppercased()) \u{00B7} rgb(\(red), \(green), \(blue))",
                    copiedAgo: copiedAgo,
                    isMonospace: true
                )
            }
            let display = truncatedText(payload.text)
            let count = payload.text.count
            let isLink = looksLikeURL(trimmed)
            let isCode = !isLink && looksLikeCode(trimmed)
            let kindWord = isLink ? "Link" : "Text"
            let contentType = isLink ? "Link" : (isCode ? "Code" : "Plain Text")
            let charsWord = count == 1 ? "1 char" : "\(count) chars"
            let lineCount = max(1, payload.text.split(separator: "\n", omittingEmptySubsequences: false).count)
            let linesWord = lineCount == 1 ? "1 line" : "\(lineCount) lines"
            let host = isLink ? (URL(string: trimmed)?.host ?? "") : ""
            return ClipboardPreviewContent(
                body: .text(display),
                sourceLabel: source,
                metaLabel: "\(charsWord) \u{2022} \(kindWord)",
                appName: cleanApp,
                appIcon: sourceIcon,
                contentType: contentType,
                detailStats: "\(charsWord) \u{00B7} \(linesWord)",
                copiedAgo: copiedAgo,
                linkHost: host,
                isMonospace: isCode || isLink
            )
        case .image:
            if let image {
                let pixels = pixelDimensions(of: image)
                let meta = pixels.map { "\($0.width) \u{00D7} \($0.height) \u{2022} Image" } ?? "Image"
                let stats = pixels.map { "\($0.width) \u{00D7} \($0.height) px" } ?? "Image"
                return ClipboardPreviewContent(
                    body: .image(image),
                    sourceLabel: source,
                    metaLabel: meta,
                    appName: cleanApp,
                    appIcon: sourceIcon,
                    contentType: "Image",
                    detailStats: stats,
                    copiedAgo: copiedAgo
                )
            }
            return ClipboardPreviewContent(
                body: .text("Image preview unavailable"),
                sourceLabel: source,
                metaLabel: "Image",
                appName: cleanApp,
                appIcon: sourceIcon,
                contentType: "Image",
                detailStats: "Unavailable",
                copiedAgo: copiedAgo
            )
        case .files:
            let paths =
                payload.filePaths.isEmpty
                ? payload.text.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
                : payload.filePaths
            let rendered = paths.map { shortenedHome($0, home: homeFolder) }.joined(separator: "\n")
            let count = paths.count
            let itemsWord = count == 1 ? "1 file" : "\(count) files"
            return ClipboardPreviewContent(
                body: .files(truncatedText(rendered)),
                sourceLabel: source,
                metaLabel: "\(itemsWord) \u{2022} Files",
                appName: cleanApp,
                appIcon: sourceIcon,
                contentType: "Files",
                detailStats: itemsWord,
                copiedAgo: copiedAgo,
                isMonospace: true
            )
        }
    }

    /// Lightweight placeholder built from a row before `core.clipPayload(id:)` completes.
    public static func placeholder(title: String, subtitle: String) -> ClipboardPreviewContent {
        let source = subtitle.isEmpty ? "Clipboard" : subtitle
        return ClipboardPreviewContent(
            body: title.isEmpty ? .empty : .text(title),
            sourceLabel: source,
            metaLabel: "",
            appName: source,
            contentType: "Clipboard",
            detailStats: ""
        )
    }

    private static func truncatedText(_ raw: String) -> String {
        let limit = ClipboardPreviewMetrics.maxPreviewCharacters
        guard raw.count > limit else { return raw }
        return String(raw.prefix(limit)) + "\n\n\u{2026}"
    }

    private static func looksLikeURL(_ trimmed: String) -> Bool {
        guard !trimmed.isEmpty, !trimmed.contains(where: \.isWhitespace) else { return false }
        let lower = trimmed.lowercased()
        return lower.hasPrefix("https://") || lower.hasPrefix("http://")
    }

    private static func looksLikeCode(_ trimmed: String) -> Bool {
        if trimmed.hasPrefix("{") || trimmed.hasPrefix("[") || trimmed.hasPrefix("<")
            || trimmed.hasPrefix("import ") || trimmed.hasPrefix("func ") || trimmed.hasPrefix("const ")
            || trimmed.hasPrefix("def ") || trimmed.hasPrefix("SELECT ") || trimmed.hasPrefix("git ")
            || trimmed.hasPrefix("curl ") || trimmed.hasPrefix("swift ") || trimmed.hasPrefix("cargo ")
        {
            return true
        }
        return trimmed.contains("=>") || trimmed.contains("();") || trimmed.contains("</")
    }

    private static func pixelDimensions(of image: NSImage) -> (width: Int, height: Int)? {
        if let rep = image.representations.first, rep.pixelsWide > 0, rep.pixelsHigh > 0 {
            return (rep.pixelsWide, rep.pixelsHigh)
        }
        let width = Int(image.size.width.rounded())
        let height = Int(image.size.height.rounded())
        guard width > 0, height > 0 else { return nil }
        return (width, height)
    }
}

/// Right-hand split-pane preview inspector for Clipboard History: clean content canvas on top
/// (prose/code/link-host/color-swatch/image) plus a hairline-divided `INFORMATION` metadata table.
@MainActor
public final class ClipboardPreviewPane: NSView {
    private let card = FlippedView()
    private let linkPill = FlippedView()
    private let linkIcon = NSImageView()
    private let linkHostLabel = NSTextField(labelWithString: "")
    private let swatch = NSView()
    private let imageView = NSImageView()
    private let textScroll: NSScrollView
    private let textView: NSTextView?

    private let footerDivider = NSView()
    private let infoHeaderLabel = NSTextField(labelWithString: "INFORMATION")
    private let appRowKey = NSTextField(labelWithString: "Application")
    private let appIconView = NSImageView()
    private let sourceLabel = NSTextField(labelWithString: "")
    private let typeRowKey = NSTextField(labelWithString: "Content Type")
    private let typeRowValue = NSTextField(labelWithString: "")
    private let metaRowKey = NSTextField(labelWithString: "Details")
    private let metaLabel = NSTextField(labelWithString: "")
    private let copiedRowKey = NSTextField(labelWithString: "Copied")
    private let copiedRowValue = NSTextField(labelWithString: "")

    public let pinButton = PinOverlayIconButton(
        symbol: "pin", label: PinOverlayAction.title, id: "flash.clipboard.preview.pin")

    public private(set) var currentPreview: ClipboardPreviewContent = .empty
    /// Invoked when the user clicks the Pin button on a clipboard image preview.
    public var onPinImage: (@MainActor (NSImage) -> Void)?

    public override var isFlipped: Bool { true }

    public override init(frame frameRect: NSRect) {
        self.textScroll = NSTextView.scrollableTextView()
        self.textView = textScroll.documentView as? NSTextView
        super.init(frame: frameRect)
        setAccessibilityIdentifier("flash.clipboard.preview")

        card.wantsLayer = true
        card.layer?.cornerRadius = ClipboardPreviewMetrics.cardRadius
        card.layer?.borderWidth = PanelChromeMetrics.dividerWidth
        card.layer?.masksToBounds = true
        addSubview(card)

        linkPill.wantsLayer = true
        linkPill.layer?.cornerRadius = ClipboardPreviewMetrics.linkPillRadius
        linkPill.layer?.borderWidth = PanelChromeMetrics.dividerWidth
        linkPill.isHidden = true
        linkIcon.image = NSImage(systemSymbolName: "globe", accessibilityDescription: "Link")
        linkIcon.contentTintColor = FlashColor.textSecondary
        linkIcon.imageScaling = .scaleProportionallyDown
        linkPill.addSubview(linkIcon)
        linkHostLabel.font = FlashFont.badge
        linkHostLabel.textColor = FlashColor.textSecondary
        linkHostLabel.lineBreakMode = .byTruncatingTail
        linkPill.addSubview(linkHostLabel)
        card.addSubview(linkPill)

        swatch.wantsLayer = true
        swatch.layer?.cornerRadius = ClipboardPreviewMetrics.swatchRadius
        swatch.layer?.borderWidth = PanelChromeMetrics.dividerWidth
        swatch.isHidden = true
        card.addSubview(swatch)

        imageView.imageScaling = .scaleProportionallyDown
        imageView.imageAlignment = .alignCenter
        imageView.wantsLayer = true
        imageView.layer?.cornerRadius = ClipboardPreviewMetrics.imageRadius
        imageView.layer?.masksToBounds = true
        imageView.isHidden = true
        card.addSubview(imageView)

        pinButton.isHidden = true
        pinButton.onClick = { [weak self] in self?.triggerPinImage() }
        card.addSubview(pinButton)

        textScroll.drawsBackground = false
        textScroll.borderType = .noBorder
        textScroll.hasVerticalScroller = true
        textScroll.hasHorizontalScroller = false
        textScroll.autohidesScrollers = true
        textScroll.scrollerStyle = .overlay
        if let tv = textView {
            tv.isEditable = false
            tv.isSelectable = true
            tv.isRichText = false
            tv.drawsBackground = false
            tv.font = FlashFont.clipboardProsePreview
            tv.textColor = FlashColor.textPrimary
            tv.textContainerInset = .zero
            tv.textContainer?.lineFragmentPadding = 0
            tv.setAccessibilityIdentifier("flash.clipboard.preview.text")
        }
        card.addSubview(textScroll)

        footerDivider.wantsLayer = true
        card.addSubview(footerDivider)

        infoHeaderLabel.font = FlashFont.clipboardInfoHeader
        infoHeaderLabel.textColor = FlashColor.textTertiary
        card.addSubview(infoHeaderLabel)

        for keyLabel in [appRowKey, typeRowKey, metaRowKey, copiedRowKey] {
            keyLabel.font = FlashFont.badge
            keyLabel.textColor = FlashColor.textTertiary
            keyLabel.lineBreakMode = .byTruncatingTail
            card.addSubview(keyLabel)
        }

        appIconView.imageScaling = .scaleProportionallyDown
        appIconView.isHidden = true
        card.addSubview(appIconView)

        sourceLabel.font = FlashFont.clipboardInfoValue
        sourceLabel.textColor = FlashColor.textPrimary
        sourceLabel.alignment = .right
        sourceLabel.lineBreakMode = .byTruncatingTail
        sourceLabel.setAccessibilityIdentifier("flash.clipboard.preview.source")
        card.addSubview(sourceLabel)

        typeRowValue.font = FlashFont.clipboardInfoValue
        typeRowValue.textColor = FlashColor.textPrimary
        typeRowValue.alignment = .right
        typeRowValue.lineBreakMode = .byTruncatingTail
        card.addSubview(typeRowValue)

        metaLabel.font = FlashFont.clipboardInfoValue
        metaLabel.textColor = FlashColor.textPrimary
        metaLabel.alignment = .right
        metaLabel.lineBreakMode = .byTruncatingHead
        metaLabel.setAccessibilityIdentifier("flash.clipboard.preview.meta")
        card.addSubview(metaLabel)

        copiedRowValue.font = FlashFont.clipboardInfoValue
        copiedRowValue.textColor = FlashColor.textSecondary
        copiedRowValue.alignment = .right
        copiedRowValue.lineBreakMode = .byTruncatingTail
        card.addSubview(copiedRowValue)

        resolveColors()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public func show(_ preview: ClipboardPreviewContent) {
        currentPreview = preview
        let isEmpty = preview.body == .empty
        let displayApp = preview.appName.isEmpty ? preview.sourceLabel : preview.appName
        sourceLabel.stringValue = displayApp
        appIconView.image = preview.appIcon
        appIconView.isHidden = preview.appIcon == nil || isEmpty
        typeRowValue.stringValue = preview.contentType
        metaLabel.stringValue = preview.detailStats.isEmpty ? preview.metaLabel : preview.detailStats
        copiedRowValue.stringValue = preview.copiedAgo

        let showHost = !preview.linkHost.isEmpty
        linkPill.isHidden = !showHost
        linkHostLabel.stringValue = preview.linkHost

        infoHeaderLabel.isHidden = isEmpty
        appRowKey.isHidden = isEmpty || displayApp.isEmpty
        sourceLabel.isHidden = appRowKey.isHidden
        typeRowKey.isHidden = isEmpty || preview.contentType.isEmpty
        typeRowValue.isHidden = typeRowKey.isHidden
        metaRowKey.isHidden = isEmpty || metaLabel.stringValue.isEmpty
        metaLabel.isHidden = metaRowKey.isHidden
        copiedRowKey.isHidden = isEmpty || preview.copiedAgo.isEmpty
        copiedRowValue.isHidden = copiedRowKey.isHidden
        footerDivider.isHidden = isEmpty

        switch preview.body {
        case .text(let text):
            swatch.isHidden = true
            imageView.isHidden = true
            imageView.image = nil
            pinButton.isHidden = true
            textScroll.isHidden = false
            applyText(text, monospace: preview.isMonospace)
        case .files(let text):
            swatch.isHidden = true
            imageView.isHidden = true
            imageView.image = nil
            pinButton.isHidden = true
            textScroll.isHidden = false
            applyText(text, monospace: true)
        case .color(let rgba, let description):
            swatch.isHidden = false
            swatch.layer?.backgroundColor = FlashColor.swatch(rgba: rgba).cgColor
            imageView.isHidden = true
            imageView.image = nil
            pinButton.isHidden = true
            textScroll.isHidden = false
            applyText(description, monospace: true)
        case .image(let image):
            swatch.isHidden = true
            textScroll.isHidden = true
            textView?.string = ""
            imageView.image = image
            imageView.isHidden = false
            pinButton.isHidden = false
        case .empty:
            swatch.isHidden = true
            imageView.isHidden = true
            imageView.image = nil
            pinButton.isHidden = true
            textScroll.isHidden = true
            textView?.string = ""
        }
        needsLayout = true
    }

    public func clear() {
        show(.empty)
    }

    /// Triggers pinning the currently shown clipboard image, if any.
    public func triggerPinImage() {
        guard case .image(let image) = currentPreview.body else { return }
        onPinImage?(image)
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
        switch currentPreview.body {
        case .text(let text):
            applyText(text, monospace: currentPreview.isMonospace)
        case .files(let text):
            applyText(text, monospace: true)
        case .color(_, let description):
            applyText(description, monospace: true)
        case .image, .empty:
            break
        }
    }

    public func resolveColors() {
        card.layer?.backgroundColor = FlashColor.clipboardCardBackground(for: self)
        let border = FlashColor.clipboardCardBorder(for: self)
        card.layer?.borderColor = border
        swatch.layer?.borderColor = border
        linkPill.layer?.backgroundColor = FlashColor.stitchPillCGColor(for: self)
        linkPill.layer?.borderColor = border
        footerDivider.layer?.backgroundColor = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
    }

    private func applyText(_ text: String, monospace: Bool) {
        guard let tv = textView else { return }
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineHeightMultiple = ClipboardPreviewMetrics.lineHeightMultiple
        paragraph.lineBreakMode = .byWordWrapping
        let font = monospace ? FlashFont.clipboardPreview : FlashFont.clipboardProsePreview
        let attributed = NSAttributedString(
            string: text,
            attributes: [
                .font: font,
                .foregroundColor: FlashColor.textPrimary,
                .paragraphStyle: paragraph,
            ])
        tv.textStorage?.setAttributedString(attributed)
        tv.scroll(.zero)
    }

    public override func layout() {
        super.layout()
        let insetH = ClipboardPreviewMetrics.paneInsetH
        let insetTop = ClipboardPreviewMetrics.paneInsetTop
        let insetBottom = ClipboardPreviewMetrics.paneInsetBottom
        let cardW = max(bounds.width - insetH * ClipboardPreviewMetrics.halfDivisor, 0)
        let cardH = max(bounds.height - insetTop - insetBottom, 0)
        card.frame = NSRect(x: insetH, y: insetTop, width: cardW, height: cardH)
        resolveColors()

        let pad = ClipboardPreviewMetrics.cardPadding
        let innerW = max(cardW - pad * ClipboardPreviewMetrics.halfDivisor, 0)

        let infoRows: [(NSTextField, NSTextField, Bool)] = [
            (appRowKey, sourceLabel, !appRowKey.isHidden),
            (typeRowKey, typeRowValue, !typeRowKey.isHidden),
            (metaRowKey, metaLabel, !metaRowKey.isHidden),
            (copiedRowKey, copiedRowValue, !copiedRowKey.isHidden),
        ]
        let visibleInfoCount = infoRows.filter { $0.2 }.count
        let headerH = infoHeaderLabel.isHidden ? 0 : FlashFont.lineHeight(FlashFont.clipboardInfoHeader)
        let rowH = ClipboardPreviewMetrics.infoRowHeight
        let rowGap = ClipboardPreviewMetrics.infoRowGap
        let rowsBlockH =
            visibleInfoCount > 0
            ? CGFloat(visibleInfoCount) * rowH + CGFloat(max(0, visibleInfoCount - 1)) * rowGap
            : 0
        let inspectorH =
            infoHeaderLabel.isHidden
            ? 0
            : headerH + ClipboardPreviewMetrics.infoHeaderGap + rowsBlockH

        let dividerY: CGFloat
        if inspectorH > 0 {
            let inspectorTop = max(cardH - pad - inspectorH, pad)
            dividerY = max(inspectorTop - ClipboardPreviewMetrics.footerInnerTop - PanelChromeMetrics.dividerWidth, pad)
            footerDivider.frame = NSRect(x: pad, y: dividerY, width: innerW, height: PanelChromeMetrics.dividerWidth)
            infoHeaderLabel.frame = NSRect(x: pad, y: inspectorTop, width: innerW, height: headerH)

            var cursorY = inspectorTop + headerH + ClipboardPreviewMetrics.infoHeaderGap
            let keyW = min(ClipboardPreviewMetrics.infoLabelWidth, innerW)
            let valX = pad + keyW + ClipboardPreviewMetrics.footerMetaGap
            let valW = max(innerW - keyW - ClipboardPreviewMetrics.footerMetaGap, 0)
            let lineH = FlashFont.lineHeight(FlashFont.clipboardInfoValue)
            let lineOffset = (rowH - lineH) / ClipboardPreviewMetrics.halfDivisor

            for (idx, item) in infoRows.enumerated() where item.2 {
                item.0.frame = NSRect(x: pad, y: cursorY + lineOffset, width: keyW, height: lineH)
                if idx == 0 && !appIconView.isHidden {
                    let iconSize = ClipboardPreviewMetrics.infoIconSize
                    let iconGap = ClipboardPreviewMetrics.infoIconGap
                    let textW = min(RowLayout.textWidth(item.1), max(valW - iconSize - iconGap, 0))
                    let textX = pad + innerW - textW
                    appIconView.frame = NSRect(
                        x: textX - iconGap - iconSize,
                        y: cursorY + (rowH - iconSize) / ClipboardPreviewMetrics.halfDivisor,
                        width: iconSize,
                        height: iconSize
                    )
                    item.1.frame = NSRect(x: textX, y: cursorY + lineOffset, width: textW, height: lineH)
                } else {
                    item.1.frame = NSRect(x: valX, y: cursorY + lineOffset, width: valW, height: lineH)
                }
                cursorY += rowH + rowGap
            }
        } else {
            dividerY = cardH - pad
            footerDivider.frame = .zero
            infoHeaderLabel.frame = .zero
            appIconView.frame = .zero
        }

        var contentTop = pad
        if !linkPill.isHidden {
            let pillH = ClipboardPreviewMetrics.linkPillHeight
            let padH = ClipboardPreviewMetrics.linkPillPadH
            let iconSize = ClipboardPreviewMetrics.infoIconSize
            let iconGap = ClipboardPreviewMetrics.infoIconGap
            let hostW = min(RowLayout.textWidth(linkHostLabel), max(innerW - padH * 2 - iconSize - iconGap, 0))
            let pillW = min(innerW, padH * 2 + iconSize + iconGap + hostW)
            linkPill.frame = NSRect(x: pad, y: contentTop, width: pillW, height: pillH)
            linkIcon.frame = NSRect(
                x: padH,
                y: (pillH - iconSize) / ClipboardPreviewMetrics.halfDivisor,
                width: iconSize,
                height: iconSize
            )
            let hostH = FlashFont.lineHeight(FlashFont.badge)
            linkHostLabel.frame = NSRect(
                x: padH + iconSize + iconGap,
                y: (pillH - hostH) / ClipboardPreviewMetrics.halfDivisor,
                width: hostW,
                height: hostH
            )
            contentTop += pillH + ClipboardPreviewMetrics.linkPillGap
        } else {
            linkPill.frame = .zero
        }

        let contentHeight = max(dividerY - ClipboardPreviewMetrics.footerTopGap - contentTop, 0)
        if !swatch.isHidden {
            let swatchH = min(ClipboardPreviewMetrics.swatchHeight, contentHeight)
            swatch.frame = NSRect(x: pad, y: contentTop, width: innerW, height: swatchH)
            let textY = contentTop + swatchH + ClipboardPreviewMetrics.swatchGap
            let textH = max(contentTop + contentHeight - textY, 0)
            textScroll.frame = NSRect(x: pad, y: textY, width: innerW, height: textH)
        } else {
            swatch.frame = .zero
            textScroll.frame = NSRect(x: pad, y: contentTop, width: innerW, height: contentHeight)
        }
        imageView.frame = NSRect(x: pad, y: contentTop, width: innerW, height: contentHeight)
        let pinSize = PinOverlayMetrics.previewPinButtonHeight
        pinButton.frame = NSRect(
            x: max(imageView.frame.maxX - pinSize - PinOverlayMetrics.hudInset, imageView.frame.minX),
            y: imageView.frame.minY + PinOverlayMetrics.hudInset,
            width: pinSize,
            height: pinSize
        )
        if let tv = textView {
            tv.frame.size.width = textScroll.contentSize.width
            tv.textContainer?.containerSize = NSSize(
                width: textScroll.contentSize.width, height: .greatestFiniteMagnitude)
        }
    }
}

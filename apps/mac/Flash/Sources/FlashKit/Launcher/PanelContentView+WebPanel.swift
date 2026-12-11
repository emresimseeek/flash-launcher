import AppKit

extension PanelContentView {
    func setUpWebPanelLabels() {
        configureWebNavButton(webBackBtn, symbol: "chevron.left", tip: "Back (⌘[)", action: #selector(webBackClicked))
        configureWebNavButton(
            webForwardBtn, symbol: "chevron.right", tip: "Forward (⌘])", action: #selector(webForwardClicked))
        configureWebNavButton(
            webReloadBtn, symbol: "arrow.clockwise", tip: "Reload (⌘R)", action: #selector(webReloadClicked))
        for btn in [webBackBtn, webForwardBtn, webReloadBtn] {
            btn.isHidden = true
            body.addSubview(btn)
        }

        webTitleLabel.font = FlashFont.search
        webTitleLabel.textColor = FlashColor.textPrimary
        webTitleLabel.lineBreakMode = .byTruncatingTail
        webTitleLabel.isHidden = true
        webTitleLabel.setAccessibilityIdentifier("flash.web.title")
        body.addSubview(webTitleLabel)

        webHostPill.wantsLayer = true
        webHostPill.layer?.cornerRadius = StitchPagesMetrics.webHostPillRadius
        webHostPill.layer?.borderWidth = PanelMetrics.dividerWidth
        webHostPill.isHidden = true
        let pillClick = NSClickGestureRecognizer(target: self, action: #selector(webHostPillClicked))
        webHostPill.addGestureRecognizer(pillClick)
        body.addSubview(webHostPill)

        webHostLabel.font = FlashFont.stitchMonitorBadgeMono
        webHostLabel.textColor = FlashColor.textSecondary
        webHostLabel.alignment = .center
        webHostLabel.lineBreakMode = .byTruncatingMiddle
        webHostLabel.isHidden = true
        webHostLabel.setAccessibilityIdentifier("flash.web.host")
        webHostPill.addSubview(webHostLabel)

        webAddressField.isBordered = false
        webAddressField.isBezeled = false
        webAddressField.drawsBackground = false
        webAddressField.focusRingType = .none
        webAddressField.font = FlashFont.stitchMonitorBadgeMono
        webAddressField.textColor = FlashColor.textPrimary
        webAddressField.placeholderString = "Enter URL or search…"
        webAddressField.cell?.usesSingleLineMode = true
        webAddressField.cell?.isScrollable = true
        webAddressField.isHidden = true
        webAddressField.setAccessibilityIdentifier("flash.web.address")
        webAddressField.delegate = self
        webHostPill.addSubview(webAddressField)
    }

    private func configureWebNavButton(_ btn: NSButton, symbol: String, tip: String, action: Selector) {
        btn.title = ""
        btn.isBordered = false
        btn.wantsLayer = true
        btn.layer?.cornerRadius = SurfaceCraftMetrics.webNavBtnRadius
        btn.toolTip = tip
        btn.setAccessibilityLabel(tip)
        btn.refusesFirstResponder = true
        btn.target = self
        btn.action = action
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: SurfaceCraftMetrics.webNavGlyphSize, bold: true)
        btn.image = NSImage(systemSymbolName: symbol, accessibilityDescription: tip)?.withSymbolConfiguration(cfg)
        btn.contentTintColor = FlashColor.textPrimary
    }

    @objc private func webBackClicked() { onWebBack?() }
    @objc private func webForwardClicked() { onWebForward?() }
    @objc private func webReloadClicked() { onWebReload?() }
    @objc private func webHostPillClicked() {
        guard !isEditingWebAddress else { return }
        onWebAddressClick?()
    }

    func layoutWebPanelSearchRow(width: CGFloat, inset: CGFloat, titleInset: CGFloat, row: CGFloat, fieldLine: CGFloat)
    {
        let pillBorder =
            isEditingWebAddress
            ? FlashColor.accentFill.cgColor
            : FlashColor.stitchCardBorder(for: self)
        webHostPill.layer?.backgroundColor = FlashColor.stitchPillCGColor(for: self)
        webHostPill.layer?.borderColor = pillBorder
        webHostPill.layer?.borderWidth =
            isEditingWebAddress ? SurfaceCraftMetrics.gridSelectedBorderWidth : PanelMetrics.dividerWidth

        let btnSize = SurfaceCraftMetrics.webNavBtnSize
        let btnGap = SurfaceCraftMetrics.webNavGap
        let btnY = RowLayout.centred(btnSize, in: row)
        var navX = titleInset
        for btn in [webBackBtn, webForwardBtn, webReloadBtn] {
            btn.frame = NSRect(x: navX, y: btnY, width: btnSize, height: btnSize)
            btn.layer?.backgroundColor = FlashColor.stitchPillCGColor(for: self)
            navX += btnSize + btnGap
        }
        let titleStart = navX + CGFloat(FlashTokens.Space.s)

        let hostLine = FlashFont.lineHeight(FlashFont.stitchMonitorBadgeMono)
        let pillPad = StitchPagesMetrics.webHostPillPadH
        let pillHeight = StitchPagesMetrics.webHostPillHeight
        let pillWidth: CGFloat
        if isEditingWebAddress {
            pillWidth = min(
                SurfaceCraftMetrics.webAddressEditingWidth,
                max(SurfaceCraftMetrics.webAddressMinWidth, width - titleStart - inset))
        } else {
            let hostTextWidth = min(RowLayout.textWidth(webHostLabel), SurfaceCraftMetrics.webAddressMaxWidth)
            pillWidth = max(
                min(hostTextWidth + pillPad * StitchMonitorMetrics.halfDivisor, SurfaceCraftMetrics.webAddressMaxWidth),
                hostTextWidth + pillPad * StitchMonitorMetrics.halfDivisor)
        }
        webHostPill.frame = NSRect(
            x: width - inset - pillWidth,
            y: RowLayout.centred(pillHeight, in: row),
            width: pillWidth,
            height: pillHeight
        )
        let innerWidth = max(pillWidth - pillPad * StitchMonitorMetrics.halfDivisor, .zero)
        webHostLabel.frame = NSRect(
            x: pillPad,
            y: RowLayout.centred(hostLine, in: pillHeight),
            width: innerWidth,
            height: hostLine
        )
        webAddressField.frame = NSRect(
            x: pillPad,
            y: RowLayout.centred(hostLine, in: pillHeight),
            width: innerWidth,
            height: hostLine
        )

        let titleEnd =
            webHostPill.isHidden ? (width - inset) : (webHostPill.frame.minX - CGFloat(FlashTokens.Space.m))
        webTitleLabel.frame = NSRect(
            x: titleStart,
            y: RowLayout.centred(fieldLine, in: row),
            width: max(titleEnd - titleStart, .zero),
            height: fieldLine)
    }

    /// Configures the search row and list area for the active in-app web panel.
    public func showWebPanelContent(
        title: String,
        host: String,
        isNotSecure: Bool,
        statusMessage: String?,
        isLoading: Bool,
        progress: Double,
        canGoBack: Bool = false,
        canGoForward: Bool = false
    ) {
        showsWebPanel = true
        showsClipboardHint = false
        showsKindFilter = false
        field.isHidden = true
        unlockField.isHidden = true

        webBackBtn.isHidden = false
        webForwardBtn.isHidden = false
        webReloadBtn.isHidden = false
        webBackBtn.isEnabled = canGoBack
        webForwardBtn.isEnabled = canGoForward
        webBackBtn.alphaValue =
            canGoBack ? SurfaceCraftMetrics.webNavEnabledAlpha : SurfaceCraftMetrics.webNavDisabledAlpha
        webForwardBtn.alphaValue =
            canGoForward ? SurfaceCraftMetrics.webNavEnabledAlpha : SurfaceCraftMetrics.webNavDisabledAlpha
        let reloadSymbol = isLoading ? "xmark" : "arrow.clockwise"
        let reloadTip = isLoading ? "Stop Loading (⌘R)" : "Reload (⌘R)"
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: SurfaceCraftMetrics.webNavGlyphSize, bold: true)
        webReloadBtn.image = NSImage(systemSymbolName: reloadSymbol, accessibilityDescription: reloadTip)?
            .withSymbolConfiguration(cfg)
        webReloadBtn.toolTip = reloadTip

        webTitleLabel.stringValue = title
        webTitleLabel.isHidden = false
        let hostText = isNotSecure && !host.isEmpty ? "Not Secure \u{00B7} \(host)" : host
        webHostLabel.stringValue = hostText
        webHostLabel.textColor = isNotSecure ? FlashColor.statusWarning : FlashColor.textPrimary
        webHostLabel.isHidden = isEditingWebAddress || hostText.isEmpty
        webAddressField.isHidden = !isEditingWebAddress
        webHostPill.isHidden = !isEditingWebAddress && hostText.isEmpty

        header.isHidden = true
        scroll.isHidden = true
        setMounted(monitorBento, visible: false, below: bottomScrim)
        setMounted(calcHero, visible: false, below: bottomScrim)
        setMounted(storeMarketplace, visible: false, below: bottomScrim)
        setMounted(storeMarketplace.categoryMenu, visible: false, below: body.beamView)
        setMounted(emojiGrid, visible: false, below: bottomScrim)
        setMounted(mediaController, visible: false, below: bottomScrim)
        setMounted(storeSourcePane, visible: false, below: bottomScrim)
        setMounted(clipboardDivider, visible: false, below: bottomScrim)
        setMounted(clipboardPreview, visible: false, below: bottomScrim)
        unlockError.isHidden = true
        if let statusMessage {
            setMounted(webPanelContainer, visible: false, below: bottomScrim)
            message.stringValue = statusMessage
            message.isHidden = false
        } else {
            message.isHidden = true
            setMounted(webPanelContainer, visible: true, below: bottomScrim)
            webPanelContainer.updateProgress(isLoading: isLoading, fraction: progress)
        }
        needsLayout = true
    }

    /// Enters or exits inline URL editing in the Mini Browser address pill (`⌘L`).
    public func setWebAddressEditing(_ editing: Bool, currentURL: String = "") {
        isEditingWebAddress = editing
        if editing {
            webHostPill.isHidden = false
            webHostLabel.isHidden = true
            webAddressField.isHidden = false
            webAddressField.stringValue = currentURL
            window?.makeFirstResponder(webAddressField)
            webAddressField.selectText(nil)
        } else {
            webAddressField.isHidden = true
            webHostLabel.isHidden = webHostLabel.stringValue.isEmpty
            webHostPill.isHidden = webHostLabel.stringValue.isEmpty
        }
        needsLayout = true
    }

    /// Leaves web panel presentation and restores normal search-row visibility.
    public func hideWebPanelContent() {
        showsWebPanel = false
        isEditingWebAddress = false
        webBackBtn.isHidden = true
        webForwardBtn.isHidden = true
        webReloadBtn.isHidden = true
        webTitleLabel.isHidden = true
        webHostPill.isHidden = true
        webHostLabel.isHidden = true
        webAddressField.isHidden = true
        setFooterLeading(nil, swatchHex: nil)
        setMounted(webPanelContainer, visible: false, below: bottomScrim)
        field.isHidden = false
        needsLayout = true
    }

    /// Footer while the web panel is shown: keyboard hint on left, `Open in Browser ⌘↵` and `Actions ⌘K` in capsule.
    public func showWebPanelFooter(
        hasURL: Bool, showActions: Bool = true, zoomPercent: Int = Int(SurfaceCraftMetrics.webZoomPercentScale)
    ) {
        hasAppliedEnterAction = false
        cachedFooterActionWidth = nil
        cachedFooterAlternateWidth = nil
        footerAction.stringValue = ""
        enterButton.isHidden = true
        footerAlternate.stringValue = hasURL ? "Open in Browser \u{2318}\u{21B5}" : ""
        footerAlternate.isHidden = !hasURL
        let hasActions = hasURL && showActions
        actionsButton.isHidden = !hasActions
        footerDivider.isHidden = !hasActions
        if hasURL && showActions {
            let defaultPct = Int(SurfaceCraftMetrics.webZoomPercentScale)
            let zoomTag = zoomPercent != defaultPct ? "  \u{00B7}  \(zoomPercent)%" : ""
            setFooterLeading(
                "\u{2318}L Address  \u{00B7}  \u{2318}[ \u{2318}] History  \u{00B7}  \u{2318}R Reload  \u{00B7}  \u{2318}\u{00B1} Zoom\(zoomTag)"
            )
        } else {
            setFooterLeading(nil, swatchHex: nil)
        }
        needsLayout = true
    }
}

extension PanelContentView: NSTextFieldDelegate {
    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard control === webAddressField else { return false }
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)):
            let raw = webAddressField.stringValue
            setWebAddressEditing(false)
            onWebAddressSubmit?(raw)
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            setWebAddressEditing(false)
            onWebAddressCancel?()
            return true
        default:
            return false
        }
    }
}

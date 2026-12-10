import AppKit
import FlashCore
import PDFKit
import UniformTypeIdentifiers

extension PdfStudioSurfaceView: NSTextFieldDelegate {
    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)):
            switch activeDrawer {
            case .stamp:
                applyStampClicked()
                return true
            case .metadata:
                applyMetaClicked()
                return true
            case .splitRange:
                applySplitRangeClicked()
                return true
            case .goToPage:
                applyGoToPageClicked()
                return true
            case .none:
                return false
            }
        case #selector(NSResponder.cancelOperation(_:)):
            activeDrawer = .none
            updateDrawerUI()
            onRequestFocusSearchField?()
            return true
        default:
            return false
        }
    }
}

extension PdfStudioSurfaceView {
    func setupDrawerBar() {
        drawerBar.wantsLayer = true
        drawerBar.isHidden = true
        drawerBar.translatesAutoresizingMaskIntoConstraints = false
        drawerDivider.wantsLayer = true
        drawerDivider.isHidden = true
        drawerDivider.translatesAutoresizingMaskIntoConstraints = false

        stampField.placeholderString = "Watermark text (e.g. CONFIDENTIAL)"
        stampField.stringValue = "CONFIDENTIAL"
        stampField.font = SurfaceCraftMetrics.pdfToolbarFont
        stampField.delegate = self
        stampField.translatesAutoresizingMaskIntoConstraints = false

        stampScopePopup.addItems(withTitles: ["Current Page", "All Pages"])
        stampScopePopup.font = SurfaceCraftMetrics.pdfToolbarFont
        stampScopePopup.refusesFirstResponder = true
        stampScopePopup.translatesAutoresizingMaskIntoConstraints = false

        configurePrimaryButton(
            stampApplyBtn, title: "Apply Stamp", symbol: "checkmark", action: #selector(applyStampClicked))

        for field in [metaTitleField, metaAuthorField, metaSubjectField] {
            field.font = SurfaceCraftMetrics.pdfToolbarFont
            field.delegate = self
            field.translatesAutoresizingMaskIntoConstraints = false
        }
        metaTitleField.placeholderString = "Title"
        metaAuthorField.placeholderString = "Author"
        metaSubjectField.placeholderString = "Subject"
        configurePrimaryButton(
            metaApplyBtn, title: "Apply Metadata", symbol: "checkmark", action: #selector(applyMetaClicked))

        splitRangeField.placeholderString = "Pages: e.g. 1-3, 5, odd, even"
        splitRangeField.font = SurfaceCraftMetrics.pdfToolbarFont
        splitRangeField.delegate = self
        splitRangeField.translatesAutoresizingMaskIntoConstraints = false
        configurePrimaryButton(
            splitApplyBtn, title: "Extract PDF…", symbol: "scissors", action: #selector(applySplitRangeClicked))

        goToPageField.placeholderString = "Page #"
        goToPageField.font = SurfaceCraftMetrics.pdfToolbarFont
        goToPageField.delegate = self
        goToPageField.translatesAutoresizingMaskIntoConstraints = false
        configurePrimaryButton(
            goToPageApplyBtn, title: "Jump", symbol: "arrow.right", action: #selector(applyGoToPageClicked))
    }

    func configureToolButton(_ button: NSButton, title: String, symbol: String?, action: Selector) {
        button.title = "  \(title)  "
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = SurfaceCraftMetrics.pdfButtonRadius
        button.layer?.borderWidth = PanelMetrics.dividerWidth
        button.font = SurfaceCraftMetrics.pdfToolbarFont
        button.contentTintColor = FlashColor.textPrimary
        button.refusesFirstResponder = true
        button.target = self
        button.action = action
        if let symbol {
            let cfg = SurfaceCraftMetrics.mediaSymbolConfig(
                pointSize: SurfaceCraftMetrics.pdfButtonGlyphSize, bold: false)
            button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)?
                .withSymbolConfiguration(cfg)
            button.imagePosition = .imageLeading
        }
        button.translatesAutoresizingMaskIntoConstraints = false
        button.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfButtonHeight).isActive = true
    }

    func configureIconButton(_ button: NSButton, symbol: String, tip: String, action: Selector) {
        button.title = ""
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = SurfaceCraftMetrics.pdfButtonRadius
        button.layer?.borderWidth = PanelMetrics.dividerWidth
        button.toolTip = tip
        button.setAccessibilityLabel(tip)
        button.refusesFirstResponder = true
        button.target = self
        button.action = action
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: SurfaceCraftMetrics.pdfButtonGlyphSize, bold: true)
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: tip)?
            .withSymbolConfiguration(cfg)
        button.contentTintColor = FlashColor.textPrimary
        button.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            button.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfButtonHeight),
            button.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfButtonHeight),
        ])
    }

    func configurePrimaryButton(_ button: NSButton, title: String, symbol: String, action: Selector) {
        button.title = "  \(title)  "
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = SurfaceCraftMetrics.pdfButtonRadius
        button.font = SurfaceCraftMetrics.pdfToolbarFont
        button.contentTintColor = SurfaceCraftMetrics.pdfPrimaryBtnText
        button.refusesFirstResponder = true
        button.target = self
        button.action = action
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: SurfaceCraftMetrics.pdfButtonGlyphSize, bold: true)
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)?
            .withSymbolConfiguration(cfg)
        button.imagePosition = .imageLeading
        button.translatesAutoresizingMaskIntoConstraints = false
        button.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfButtonHeight).isActive = true
    }

    func applyPalette() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = SurfaceCraftMetrics.ooklaBg(dark: dark).cgColor
        toolbar.layer?.backgroundColor = SurfaceCraftMetrics.ooklaBg(dark: dark).cgColor
        drawerBar.layer?.backgroundColor = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        let border = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        toolbarDivider.layer?.backgroundColor = border
        drawerDivider.layer?.backgroundColor = border
        railDivider.layer?.backgroundColor = border
        emptySplitDivider.layer?.backgroundColor = border
        pdfView.backgroundColor = SurfaceCraftMetrics.pdfCanvas(dark: dark)

        previewThumbBox.layer?.backgroundColor = SurfaceCraftMetrics.pdfDropFill(dark: dark).cgColor
        previewThumbBox.layer?.borderColor = SurfaceCraftMetrics.pdfDropBorder(dark: dark).cgColor

        let btnFill = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        let toolBtns = [
            backToRecentsBtn, sidebarToggleBtn, prevPageBtn, nextPageBtn, zoomOutBtn, zoomFitBtn, zoomInBtn,
            rotateBtn, splitBtn, stampBtn, moreToolsBtn, dropMergeBtn,
        ]
        for btn in toolBtns {
            btn.layer?.backgroundColor = btnFill
            btn.layer?.borderColor = border
            btn.contentTintColor = FlashColor.textPrimary
        }
        let primaryFill = SurfaceCraftMetrics.mediaPlayFill(dark: dark).cgColor
        let primaryInk = SurfaceCraftMetrics.pdfPrimaryBtnText(dark: dark)
        for btn in [saveBtn, dropOpenBtn, stampApplyBtn, metaApplyBtn, splitApplyBtn, goToPageApplyBtn] {
            btn.layer?.backgroundColor = primaryFill
            btn.contentTintColor = primaryInk
            btn.attributedTitle = NSAttributedString(
                string: btn.title,
                attributes: [.font: SurfaceCraftMetrics.pdfToolbarFont, .foregroundColor: primaryInk]
            )
        }
        updateThumbnailSelection()
        updateRecentSelectionAppearance()
    }

    func refreshDocumentUI() {
        let hasDoc = (document?.pageCount ?? 0) > 0
        toolbar.isHidden = !hasDoc
        toolbarDivider.isHidden = !hasDoc
        workspaceContainer.isHidden = !hasDoc
        emptyContainer.isHidden = hasDoc
        if !hasDoc {
            activeDrawer = .none
            onPlaceholderChange?("Filter recent PDFs…  (↑↓ Select · ↵ Open · ⌘O Browse · ⌘M Merge)")
        } else {
            let name = sourceURL?.lastPathComponent ?? "PDF"
            onPlaceholderChange?("Search text in \(name)…  (←→ Pages · ⌘K All Tools · Esc Close)")
        }
        updateDrawerUI()
        updateToolbarState()
    }

    func updateToolbarState() {
        guard let doc = document, doc.pageCount > 0 else {
            onFooterMetaChange?("↑↓ Select  ·  ↵ Open PDF  ·  ⌘O Browse  ·  ⌘M Merge  ·  Drop PDFs here")
            return
        }
        let count = doc.pageCount
        currentPageIndex = min(max(currentPageIndex, 0), count - 1)
        let name = sourceURL?.lastPathComponent ?? "Untitled.pdf"
        fileNameLabel.stringValue = isModified ? "\(name) •" : name
        pageCounterLabel.stringValue = "\(currentPageIndex + 1) / \(count)"
        let multiPage = count > 1
        prevPageBtn.isHidden = !multiPage
        nextPageBtn.isHidden = !multiPage
        prevPageBtn.isEnabled = currentPageIndex > 0
        nextPageBtn.isEnabled = currentPageIndex < count - 1

        thumbScroll.isHidden = !isThumbnailRailVisible
        railDivider.isHidden = !isThumbnailRailVisible
        thumbRailWidthConstraint?.constant =
            isThumbnailRailVisible ? SurfaceCraftMetrics.pdfThumbRailWidth : 0

        if searchMatches.isEmpty {
            searchMatchBadge.isHidden = true
            searchMatchBadge.stringValue = ""
        } else {
            searchMatchBadge.isHidden = false
            searchMatchBadge.stringValue = "\(currentMatchIndex + 1)/\(searchMatches.count)"
        }

        var metaParts = ["\(name) · \(count) \(count == 1 ? "page" : "pages")"]
        if let page = doc.page(at: currentPageIndex) {
            let box = page.bounds(for: .mediaBox)
            metaParts.append("\(Int(box.width.rounded()))×\(Int(box.height.rounded())) pt")
            if page.rotation != 0 {
                metaParts.append("\(page.rotation)°")
            }
        }
        if isModified {
            metaParts.append("Unsaved")
        }
        metaParts.append("⌘R Rotate · ⌘E Split · ⌘T Stamp · ⌘S Save")
        onFooterMetaChange?(metaParts.joined(separator: "  ·  "))
    }

    func updateDrawerUI() {
        for sub in drawerBar.subviews {
            sub.removeFromSuperview()
        }
        guard activeDrawer != .none, document != nil else {
            drawerBar.isHidden = true
            drawerDivider.isHidden = true
            drawerHeightConstraint?.constant = 0
            return
        }
        drawerBar.isHidden = false
        drawerDivider.isHidden = false
        drawerHeightConstraint?.constant = SurfaceCraftMetrics.pdfSubBarHeight

        let row = NSStackView()
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = SurfaceCraftMetrics.pdfToolbarGap
        row.translatesAutoresizingMaskIntoConstraints = false

        var focusTarget: NSTextField?

        switch activeDrawer {
        case .stamp:
            let lbl = NSTextField(labelWithString: "Watermark:")
            lbl.font = SurfaceCraftMetrics.pdfToolbarFont
            lbl.textColor = FlashColor.textSecondary
            stampField.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfStampFieldWidth).isActive = true
            for v in [lbl, stampField, stampScopePopup, stampApplyBtn] as [NSView] {
                row.addArrangedSubview(v)
            }
            focusTarget = stampField
        case .metadata:
            populateMetadataFields()
            for field in [metaTitleField, metaAuthorField, metaSubjectField] {
                field.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfMetaFieldWidth).isActive = true
                row.addArrangedSubview(field)
            }
            row.addArrangedSubview(metaApplyBtn)
            focusTarget = metaTitleField
        case .splitRange:
            let lbl = NSTextField(labelWithString: "Extract Pages:")
            lbl.font = SurfaceCraftMetrics.pdfToolbarFont
            lbl.textColor = FlashColor.textSecondary
            splitRangeField.stringValue = "\(currentPageIndex + 1)"
            splitRangeField.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfRangeFieldWidth).isActive =
                true
            for v in [lbl, splitRangeField, splitApplyBtn] as [NSView] {
                row.addArrangedSubview(v)
            }
            focusTarget = splitRangeField
        case .goToPage:
            let lbl = NSTextField(labelWithString: "Go to Page (1–\(document?.pageCount ?? 1)):")
            lbl.font = SurfaceCraftMetrics.pdfToolbarFont
            lbl.textColor = FlashColor.textSecondary
            goToPageField.stringValue = "\(currentPageIndex + 1)"
            goToPageField.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfGoToFieldWidth).isActive = true
            for v in [lbl, goToPageField, goToPageApplyBtn] as [NSView] {
                row.addArrangedSubview(v)
            }
            focusTarget = goToPageField
        case .none:
            break
        }
        drawerBar.addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(
                equalTo: drawerBar.leadingAnchor, constant: SurfaceCraftMetrics.pdfToolbarPadH),
            row.trailingAnchor.constraint(
                lessThanOrEqualTo: drawerBar.trailingAnchor, constant: -SurfaceCraftMetrics.pdfToolbarPadH),
            row.centerYAnchor.constraint(equalTo: drawerBar.centerYAnchor),
        ])
        if let target = focusTarget {
            window?.makeFirstResponder(target)
            target.selectText(nil)
        }
    }

    // MARK: In-PDF Live Search

    func performInDocumentSearch(_ rawQuery: String) {
        guard let doc = document else { return }
        let needle = rawQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else {
            searchMatches = []
            currentMatchIndex = 0
            pdfView.highlightedSelections = nil
            pdfView.clearSelection()
            updateToolbarState()
            return
        }
        let found = doc.findString(needle, withOptions: [.caseInsensitive])
        searchMatches = found
        currentMatchIndex = 0
        pdfView.highlightedSelections = found.isEmpty ? nil : found
        if let first = found.first {
            pdfView.setCurrentSelection(first, animate: true)
            pdfView.go(to: first)
            syncCurrentPageFromPDFView()
        }
        updateToolbarState()
        onDocumentStateChange?()
    }

    public func stepSearchMatch(delta: Int) -> Bool {
        guard !searchMatches.isEmpty else { return false }
        let count = searchMatches.count
        currentMatchIndex = (currentMatchIndex + delta % count + count) % count
        let match = searchMatches[currentMatchIndex]
        pdfView.setCurrentSelection(match, animate: true)
        pdfView.go(to: match)
        syncCurrentPageFromPDFView()
        updateToolbarState()
        return true
    }

    // MARK: Thumbnails & Sync

    func rebuildThumbnails() {
        for sub in thumbStack.arrangedSubviews {
            thumbStack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }
        thumbCards.removeAll()
        guard let doc = document else { return }
        let thumbSize = NSSize(
            width: SurfaceCraftMetrics.pdfThumbCardWidth,
            height: SurfaceCraftMetrics.pdfThumbImageHeight)
        for idx in 0..<doc.pageCount {
            guard let page = doc.page(at: idx) else { continue }
            let card = NSView()
            card.wantsLayer = true
            card.layer?.cornerRadius = SurfaceCraftMetrics.pdfThumbRadius
            card.layer?.borderWidth = PanelMetrics.dividerWidth
            card.translatesAutoresizingMaskIntoConstraints = false

            let imgBtn = NSButton(title: "", target: self, action: #selector(thumbnailClicked(_:)))
            imgBtn.tag = idx
            imgBtn.isBordered = false
            imgBtn.image = page.thumbnail(of: thumbSize, for: .mediaBox)
            imgBtn.imageScaling = .scaleProportionallyDown
            imgBtn.refusesFirstResponder = true
            imgBtn.translatesAutoresizingMaskIntoConstraints = false

            let numLabel = NSTextField(labelWithString: "\(idx + 1)")
            numLabel.font = SurfaceCraftMetrics.pdfThumbNumberFont
            numLabel.textColor = FlashColor.textSecondary
            numLabel.alignment = .center
            numLabel.translatesAutoresizingMaskIntoConstraints = false

            let col = NSStackView(views: [imgBtn, numLabel])
            col.orientation = .vertical
            col.alignment = .centerX
            col.spacing = DashboardMetrics.smallGap
            col.translatesAutoresizingMaskIntoConstraints = false
            card.addSubview(col)

            NSLayoutConstraint.activate([
                card.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfThumbCardWidth),
                imgBtn.widthAnchor.constraint(
                    equalToConstant: SurfaceCraftMetrics.pdfThumbCardWidth - SurfaceCraftMetrics.pdfThumbPad),
                imgBtn.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfThumbImageHeight),
                col.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: DashboardMetrics.smallGap),
                col.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -DashboardMetrics.smallGap),
                col.topAnchor.constraint(equalTo: card.topAnchor, constant: DashboardMetrics.smallGap),
                col.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -DashboardMetrics.smallGap),
            ])
            thumbStack.addArrangedSubview(card)
            thumbCards.append(card)
        }
        updateThumbnailSelection()
    }

    func updateThumbnailSelection() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let restBg = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        let selBg = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: true).cgColor
        let restBorder = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        let selBorder = FlashColor.accentFill.cgColor
        for (idx, card) in thumbCards.enumerated() {
            let selected = idx == currentPageIndex
            card.layer?.backgroundColor = selected ? selBg : restBg
            card.layer?.borderColor = selected ? selBorder : restBorder
            card.layer?.borderWidth =
                selected ? SurfaceCraftMetrics.gridSelectedBorderWidth : PanelMetrics.dividerWidth
        }
    }

    func scrollSelectedThumbnailIntoView() {
        guard thumbCards.indices.contains(currentPageIndex) else { return }
        thumbCards[currentPageIndex].scrollToVisible(thumbCards[currentPageIndex].bounds)
    }

    func syncCurrentPageFromPDFView() {
        guard let doc = document, let page = pdfView.currentPage else { return }
        let idx = doc.index(for: page)
        if idx != NSNotFound, idx != currentPageIndex {
            currentPageIndex = idx
            updateThumbnailSelection()
            scrollSelectedThumbnailIntoView()
            updateToolbarState()
        }
    }

    func populateMetadataFields() {
        let attrs = document?.documentAttributes ?? [:]
        metaTitleField.stringValue = (attrs[PDFDocumentAttribute.titleAttribute] as? String) ?? ""
        metaAuthorField.stringValue = (attrs[PDFDocumentAttribute.authorAttribute] as? String) ?? ""
        metaSubjectField.stringValue = (attrs[PDFDocumentAttribute.subjectAttribute] as? String) ?? ""
    }

    func openMergedDocuments(urls: [URL]) -> Bool {
        let merged = PDFDocument()
        for url in urls {
            guard let part = PDFDocument(url: url) else { continue }
            for i in 0..<part.pageCount {
                if let page = part.page(at: i) {
                    merged.insert(page, at: merged.pageCount)
                }
            }
        }
        guard merged.pageCount > 0 else {
            onToast?("No readable PDF pages found")
            return false
        }
        document = merged
        sourceURL = urls.first?.deletingLastPathComponent().appendingPathComponent("merged.pdf")
        isModified = true
        currentPageIndex = 0
        isThumbnailRailVisible = merged.pageCount > 1
        pdfView.document = merged
        pdfView.autoScales = true
        if let first = merged.page(at: 0) {
            pdfView.go(to: first)
        }
        rebuildThumbnails()
        refreshDocumentUI()
        onDocumentStateChange?()
        onToast?("Merged \(urls.count) PDFs (\(merged.pageCount) pages)")
        return true
    }

    // MARK: Actions

    @objc func closeDocumentClicked() { closeDocument() }

    @objc func toggleSidebarClicked() {
        isThumbnailRailVisible.toggle()
        updateToolbarState()
    }

    @objc func moreToolsClicked() {
        onOpenToolsMenu?()
    }

    @objc func openClicked() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.title = "Open PDF in Flash Studio"
        PluginFileSaver.isDialogOpen = true
        let response = panel.runModal()
        PluginFileSaver.isDialogOpen = false
        if response == .OK, let url = panel.url {
            _ = openDocument(at: url)
        }
    }

    @objc func mergeInitialClicked() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.title = "Select PDFs to Merge"
        PluginFileSaver.isDialogOpen = true
        let response = panel.runModal()
        PluginFileSaver.isDialogOpen = false
        if response == .OK, !panel.urls.isEmpty {
            _ = openMergedDocuments(urls: panel.urls)
        }
    }

    @objc func mergeMoreClicked() {
        guard let doc = document else {
            mergeInitialClicked()
            return
        }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.pdf]
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.title = "Append PDF Pages"
        PluginFileSaver.isDialogOpen = true
        let response = panel.runModal()
        PluginFileSaver.isDialogOpen = false
        guard response == .OK, !panel.urls.isEmpty else { return }
        var added = 0
        for url in panel.urls {
            guard let extra = PDFDocument(url: url) else { continue }
            for i in 0..<extra.pageCount {
                if let page = extra.page(at: i) {
                    doc.insert(page, at: doc.pageCount)
                    added += 1
                }
            }
        }
        if added > 0 {
            isModified = true
            pdfView.layoutDocumentView()
            rebuildThumbnails()
            updateToolbarState()
            onToast?("Appended \(added) \(added == 1 ? "page" : "pages")")
        }
    }

    @objc func prevPageClicked() { _ = stepPage(delta: -1) }
    @objc func nextPageClicked() { _ = stepPage(delta: 1) }

    @objc func zoomOutClicked() {
        pdfView.autoScales = false
        pdfView.scaleFactor = max(SurfaceCraftMetrics.pdfMinZoom, pdfView.scaleFactor / SurfaceCraftMetrics.pdfZoomStep)
    }

    @objc func zoomFitClicked() {
        pdfView.autoScales = true
    }

    @objc func zoomInClicked() {
        pdfView.autoScales = false
        pdfView.scaleFactor = min(SurfaceCraftMetrics.pdfMaxZoom, pdfView.scaleFactor * SurfaceCraftMetrics.pdfZoomStep)
    }

    @objc func cycleViewModeClicked() {
        let nextMode: PDFDisplayMode
        let label: String
        switch pdfView.displayMode {
        case .singlePageContinuous:
            nextMode = .singlePage
            label = "Single Page View"
        case .singlePage:
            nextMode = .twoUpContinuous
            label = "Two-Up Facing View"
        default:
            nextMode = .singlePageContinuous
            label = "Continuous Scroll View"
        }
        pdfView.displayMode = nextMode
        pdfView.autoScales = true
        onToast?(label)
    }

    @objc func rotateClicked() {
        rotateCurrentPage(by: SurfaceCraftMetrics.pdfRotateStepDegrees)
    }

    func rotateCounterClockwise() {
        rotateCurrentPage(
            by: SurfaceCraftMetrics.pdfFullCircleDegrees - SurfaceCraftMetrics.pdfRotateStepDegrees)
    }

    private func rotateCurrentPage(by degrees: Int) {
        guard let doc = document, let page = doc.page(at: currentPageIndex) else { return }
        page.rotation = (page.rotation + degrees) % SurfaceCraftMetrics.pdfFullCircleDegrees
        isModified = true
        pdfView.layoutDocumentView()
        rebuildThumbnails()
        updateToolbarState()
        onToast?("Rotated page \(currentPageIndex + 1) to \(page.rotation)°")
    }

    @objc func movePageUpClicked() {
        guard let doc = document, currentPageIndex > 0 else { return }
        doc.exchangePage(at: currentPageIndex, withPageAt: currentPageIndex - 1)
        currentPageIndex -= 1
        isModified = true
        if let page = doc.page(at: currentPageIndex) { pdfView.go(to: page) }
        rebuildThumbnails()
        updateToolbarState()
    }

    @objc func movePageDownClicked() {
        guard let doc = document, currentPageIndex + 1 < doc.pageCount else { return }
        doc.exchangePage(at: currentPageIndex, withPageAt: currentPageIndex + 1)
        currentPageIndex += 1
        isModified = true
        if let page = doc.page(at: currentPageIndex) { pdfView.go(to: page) }
        rebuildThumbnails()
        updateToolbarState()
    }

    @objc func duplicatePageClicked() {
        guard let doc = document, let page = doc.page(at: currentPageIndex), let copy = page.copy() as? PDFPage else {
            return
        }
        doc.insert(copy, at: currentPageIndex + 1)
        currentPageIndex += 1
        isModified = true
        pdfView.go(to: copy)
        rebuildThumbnails()
        updateToolbarState()
        onToast?("Duplicated page \(currentPageIndex)")
    }

    @objc func deletePageClicked() {
        guard let doc = document, doc.pageCount > 1 else { return }
        let removed = currentPageIndex + 1
        doc.removePage(at: currentPageIndex)
        currentPageIndex = min(currentPageIndex, doc.pageCount - 1)
        isModified = true
        if let page = doc.page(at: currentPageIndex) { pdfView.go(to: page) }
        rebuildThumbnails()
        updateToolbarState()
        onToast?("Deleted page \(removed)")
    }

    @objc func toggleStampDrawer() {
        activeDrawer = activeDrawer == .stamp ? .none : .stamp
        updateDrawerUI()
    }

    @objc func toggleMetaDrawer() {
        activeDrawer = activeDrawer == .metadata ? .none : .metadata
        updateDrawerUI()
    }

    @objc func toggleSplitDrawer() {
        activeDrawer = activeDrawer == .splitRange ? .none : .splitRange
        updateDrawerUI()
    }

    func toggleGoToDrawer() {
        activeDrawer = activeDrawer == .goToPage ? .none : .goToPage
        updateDrawerUI()
    }

    @objc func applyStampClicked() {
        guard let doc = document else { return }
        let text = stampField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        let allPages = stampScopePopup.indexOfSelectedItem == 1
        let range = allPages ? (0..<doc.pageCount) : (currentPageIndex..<(currentPageIndex + 1))
        for idx in range {
            guard let page = doc.page(at: idx) else { continue }
            let box = page.bounds(for: .mediaBox)
            let rect = NSRect(
                x: SurfaceCraftMetrics.pdfStampInsetX,
                y: (box.height - SurfaceCraftMetrics.pdfStampBoxHeight) / SurfaceCraftMetrics.mediaHalfRadiusDivisor,
                width: max(
                    SurfaceCraftMetrics.pdfThumbCardWidth,
                    box.width - SurfaceCraftMetrics.pdfStampInsetX * SurfaceCraftMetrics.mediaHalfRadiusDivisor),
                height: SurfaceCraftMetrics.pdfStampBoxHeight
            )
            let annotation = PDFAnnotation(bounds: rect, forType: .freeText, withProperties: nil)
            annotation.contents = text
            annotation.font = SurfaceCraftMetrics.pdfStampFont
            annotation.fontColor = SurfaceCraftMetrics.pdfStampColor
            annotation.color = .clear
            annotation.alignment = .center
            page.addAnnotation(annotation)
        }
        isModified = true
        pdfView.needsDisplay = true
        rebuildThumbnails()
        updateToolbarState()
        activeDrawer = .none
        updateDrawerUI()
        onRequestFocusSearchField?()
        onToast?(allPages ? "Stamped all \(doc.pageCount) pages" : "Stamped page \(currentPageIndex + 1)")
    }

    @objc func applyMetaClicked() {
        guard let doc = document else { return }
        var attrs = doc.documentAttributes ?? [:]
        attrs[PDFDocumentAttribute.titleAttribute] = metaTitleField.stringValue
        attrs[PDFDocumentAttribute.authorAttribute] = metaAuthorField.stringValue
        attrs[PDFDocumentAttribute.subjectAttribute] = metaSubjectField.stringValue
        doc.documentAttributes = attrs
        isModified = true
        activeDrawer = .none
        updateDrawerUI()
        updateToolbarState()
        onRequestFocusSearchField?()
        onToast?("Updated PDF metadata")
    }

    @objc func applySplitRangeClicked() {
        guard let doc = document else { return }
        let indices = Self.parsePageIndices(splitRangeField.stringValue, pageCount: doc.pageCount)
        guard !indices.isEmpty else {
            onToast?("Invalid page range (use e.g. 1-3, 5, odd, even)")
            return
        }
        let outDoc = PDFDocument()
        for idx in indices {
            if let page = doc.page(at: idx) {
                outDoc.insert(page, at: outDoc.pageCount)
            }
        }
        activeDrawer = .none
        updateDrawerUI()
        onRequestFocusSearchField?()
        let base = sourceURL?.deletingPathExtension().lastPathComponent ?? "document"
        let suffix = indices.count == 1 ? "page-\(indices[0] + 1)" : "extracted-\(indices.count)p"
        _ = savePdfDocument(outDoc, suggestedName: "\(base)-\(suffix).pdf")
    }

    @objc func applyGoToPageClicked() {
        guard let doc = document else { return }
        let raw = goToPageField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let oneBased = Int(raw), oneBased >= 1, oneBased <= doc.pageCount,
            let page = doc.page(at: oneBased - 1)
        else {
            onToast?("Enter a page number between 1 and \(doc.pageCount)")
            return
        }
        currentPageIndex = oneBased - 1
        pdfView.go(to: page)
        updateThumbnailSelection()
        scrollSelectedThumbnailIntoView()
        updateToolbarState()
        activeDrawer = .none
        updateDrawerUI()
        onRequestFocusSearchField?()
    }

    public static func parsePageIndices(_ spec: String, pageCount: Int) -> [Int] {
        guard pageCount > 0 else { return [] }
        let trimmed = spec.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if trimmed == "odd" {
            return (0..<pageCount).filter { ($0 + 1) % 2 == 1 }
        }
        if trimmed == "even" {
            return (0..<pageCount).filter { ($0 + 1) % 2 == 0 }
        }
        if trimmed == "reverse" {
            return Array((0..<pageCount).reversed())
        }
        var out: [Int] = []
        for token in trimmed.split(separator: ",") {
            let part = token.trimmingCharacters(in: .whitespaces)
            if part.contains("-") {
                let bounds = part.split(separator: "-").compactMap { Int($0.trimmingCharacters(in: .whitespaces)) }
                guard bounds.count == 2 else { return [] }
                let lo = bounds[0]
                let hi = bounds[1]
                guard lo >= 1, hi >= 1, lo <= pageCount, hi <= pageCount else { return [] }
                if lo <= hi {
                    out.append(contentsOf: (lo - 1)..<hi)
                } else {
                    out.append(contentsOf: ((hi - 1)..<lo).reversed())
                }
            } else if let single = Int(part), single >= 1, single <= pageCount {
                out.append(single - 1)
            } else {
                return []
            }
        }
        return out
    }

    @objc func copyTextClicked() {
        guard let doc = document else { return }
        let pageText = doc.page(at: currentPageIndex)?.string?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let text = pageText.isEmpty ? (doc.string ?? "") : pageText
        guard !text.isEmpty else {
            onToast?("No selectable text on this page")
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        onToast?("Copied page \(currentPageIndex + 1) text to clipboard")
    }

    func copyAllDocumentText() {
        guard let doc = document, let text = doc.string?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty
        else {
            onToast?("No selectable text in this PDF")
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        onToast?("Copied full PDF text (\(text.count) chars)")
    }

    func exportCurrentPageAsPNG() {
        guard let doc = document, let page = doc.page(at: currentPageIndex) else { return }
        let box = page.bounds(for: .mediaBox)
        let scale = SurfaceCraftMetrics.pdfExportScale
        let targetSize = NSSize(width: box.width * scale, height: box.height * scale)
        let img = page.thumbnail(of: targetSize, for: .mediaBox)
        guard let tiff = img.tiffRepresentation,
            let rep = NSBitmapImageRep(data: tiff),
            let png = rep.representation(using: .png, properties: [:])
        else {
            onToast?("Could not render page as PNG")
            return
        }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        let base = sourceURL?.deletingPathExtension().lastPathComponent ?? "document"
        panel.nameFieldStringValue = "\(base)-page-\(currentPageIndex + 1).png"
        panel.title = "Export Page as PNG"
        PluginFileSaver.isDialogOpen = true
        let response = panel.runModal()
        PluginFileSaver.isDialogOpen = false
        guard response == .OK, let url = panel.url else { return }
        do {
            try png.write(to: url)
            onToast?("Exported \(url.lastPathComponent)")
        } catch {
            onToast?("Failed to export PNG")
        }
    }

    @objc func saveAsClicked() {
        guard let doc = document else { return }
        let base = sourceURL?.deletingPathExtension().lastPathComponent ?? "edited"
        if savePdfDocument(doc, suggestedName: "\(base)-edited.pdf") {
            isModified = false
            updateToolbarState()
        }
    }

    @discardableResult
    private func savePdfDocument(_ doc: PDFDocument, suggestedName: String) -> Bool {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.pdf]
        panel.nameFieldStringValue = suggestedName
        panel.title = "Save PDF"
        PluginFileSaver.isDialogOpen = true
        let response = panel.runModal()
        PluginFileSaver.isDialogOpen = false
        guard response == .OK, let url = panel.url else { return false }
        if doc.write(to: url) {
            onToast?("Saved \(url.lastPathComponent)")
            return true
        }
        onToast?("Failed to save PDF")
        return false
    }

    @objc func thumbnailClicked(_ sender: NSButton) {
        guard let doc = document, let page = doc.page(at: sender.tag) else { return }
        currentPageIndex = sender.tag
        pdfView.go(to: page)
        updateThumbnailSelection()
        updateToolbarState()
    }
}

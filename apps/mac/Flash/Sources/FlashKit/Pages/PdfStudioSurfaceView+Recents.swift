import AppKit
import Foundation
import PDFKit

extension PdfStudioSurfaceView {
    func setupEmptyHomeView() {
        emptyContainer.translatesAutoresizingMaskIntoConstraints = false

        let leftPane = NSView()
        leftPane.translatesAutoresizingMaskIntoConstraints = false

        recentHeaderLabel.font = SurfaceCraftMetrics.pdfRecentHeaderFont
        recentHeaderLabel.textColor = FlashColor.textTertiary
        recentHeaderLabel.translatesAutoresizingMaskIntoConstraints = false

        recentCountBadge.font = SurfaceCraftMetrics.pdfRecentBadgeFont
        recentCountBadge.textColor = FlashColor.textTertiary
        recentCountBadge.alignment = .right
        recentCountBadge.translatesAutoresizingMaskIntoConstraints = false

        let headerRow = NSStackView(views: [recentHeaderLabel, NSView(), recentCountBadge])
        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.translatesAutoresizingMaskIntoConstraints = false

        recentStack.orientation = .vertical
        recentStack.alignment = .leading
        recentStack.spacing = SurfaceCraftMetrics.pdfToolbarGap
        recentStack.translatesAutoresizingMaskIntoConstraints = false

        let clip = FlippedClipView()
        clip.drawsBackground = false
        recentScroll.contentView = clip
        recentScroll.documentView = recentStack
        recentScroll.hasVerticalScroller = true
        recentScroll.hasHorizontalScroller = false
        recentScroll.autohidesScrollers = true
        recentScroll.scrollerStyle = .overlay
        recentScroll.drawsBackground = false
        recentScroll.borderType = .noBorder
        recentScroll.translatesAutoresizingMaskIntoConstraints = false
        recentScroll.setAccessibilityIdentifier("flash.pdf.recents")

        leftPane.addSubview(headerRow)
        leftPane.addSubview(recentScroll)

        emptySplitDivider.wantsLayer = true
        emptySplitDivider.translatesAutoresizingMaskIntoConstraints = false

        previewPane.translatesAutoresizingMaskIntoConstraints = false

        previewThumbBox.wantsLayer = true
        previewThumbBox.layer?.cornerRadius = SurfaceCraftMetrics.pdfDropZoneRadius
        previewThumbBox.layer?.borderWidth = PanelMetrics.dividerWidth
        previewThumbBox.translatesAutoresizingMaskIntoConstraints = false

        previewThumbImage.imageScaling = .scaleProportionallyDown
        previewThumbImage.translatesAutoresizingMaskIntoConstraints = false
        previewThumbBox.addSubview(previewThumbImage)

        previewTitleLabel.font = SurfaceCraftMetrics.pdfDropTitleFont
        previewTitleLabel.textColor = FlashColor.textPrimary
        previewTitleLabel.alignment = .center
        previewTitleLabel.lineBreakMode = .byTruncatingMiddle
        previewTitleLabel.translatesAutoresizingMaskIntoConstraints = false

        previewMetaLabel.font = SurfaceCraftMetrics.pdfDropSubFont
        previewMetaLabel.textColor = FlashColor.textSecondary
        previewMetaLabel.alignment = .center
        previewMetaLabel.lineBreakMode = .byWordWrapping
        previewMetaLabel.translatesAutoresizingMaskIntoConstraints = false

        configurePrimaryButton(dropOpenBtn, title: "Open PDF… ⌘O", symbol: "folder", action: #selector(openClicked))
        dropOpenBtn.setAccessibilityIdentifier("flash.pdf.openButton")
        configureToolButton(
            dropMergeBtn, title: "Merge PDFs… ⌘M", symbol: "doc.badge.plus", action: #selector(mergeInitialClicked))

        let btnRow = NSStackView(views: [dropOpenBtn, dropMergeBtn])
        btnRow.orientation = .horizontal
        btnRow.alignment = .centerY
        btnRow.spacing = SurfaceCraftMetrics.mediaAudioGap
        btnRow.translatesAutoresizingMaskIntoConstraints = false

        let previewStack = NSStackView(views: [previewThumbBox, previewTitleLabel, previewMetaLabel, btnRow])
        previewStack.orientation = .vertical
        previewStack.alignment = .centerX
        previewStack.spacing = SurfaceCraftMetrics.mediaSectionGap
        previewStack.translatesAutoresizingMaskIntoConstraints = false
        previewPane.addSubview(previewStack)

        emptyContainer.addSubview(leftPane)
        emptyContainer.addSubview(emptySplitDivider)
        emptyContainer.addSubview(previewPane)

        NSLayoutConstraint.activate([
            leftPane.leadingAnchor.constraint(equalTo: emptyContainer.leadingAnchor),
            leftPane.topAnchor.constraint(equalTo: emptyContainer.topAnchor),
            leftPane.bottomAnchor.constraint(equalTo: emptyContainer.bottomAnchor),
            leftPane.widthAnchor.constraint(
                equalTo: emptyContainer.widthAnchor, multiplier: SurfaceCraftMetrics.pdfRecentLeftRatio),

            headerRow.leadingAnchor.constraint(
                equalTo: leftPane.leadingAnchor, constant: SurfaceCraftMetrics.pdfEmptyPad),
            headerRow.trailingAnchor.constraint(
                equalTo: leftPane.trailingAnchor, constant: -SurfaceCraftMetrics.pdfEmptyPad),
            headerRow.topAnchor.constraint(equalTo: leftPane.topAnchor, constant: SurfaceCraftMetrics.pdfEmptyPad),

            recentScroll.leadingAnchor.constraint(
                equalTo: leftPane.leadingAnchor, constant: SurfaceCraftMetrics.pdfEmptyPad),
            recentScroll.trailingAnchor.constraint(
                equalTo: leftPane.trailingAnchor, constant: -SurfaceCraftMetrics.pdfEmptyPad),
            recentScroll.topAnchor.constraint(
                equalTo: headerRow.bottomAnchor, constant: SurfaceCraftMetrics.mediaSectionGap),
            recentScroll.bottomAnchor.constraint(
                equalTo: leftPane.bottomAnchor, constant: -SurfaceCraftMetrics.pdfEmptyPad),

            recentStack.leadingAnchor.constraint(equalTo: clip.leadingAnchor),
            recentStack.trailingAnchor.constraint(equalTo: clip.trailingAnchor),
            recentStack.topAnchor.constraint(equalTo: clip.topAnchor),

            emptySplitDivider.leadingAnchor.constraint(equalTo: leftPane.trailingAnchor),
            emptySplitDivider.topAnchor.constraint(equalTo: emptyContainer.topAnchor),
            emptySplitDivider.bottomAnchor.constraint(equalTo: emptyContainer.bottomAnchor),
            emptySplitDivider.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfRecentDividerWidth),

            previewPane.leadingAnchor.constraint(equalTo: emptySplitDivider.trailingAnchor),
            previewPane.trailingAnchor.constraint(equalTo: emptyContainer.trailingAnchor),
            previewPane.topAnchor.constraint(equalTo: emptyContainer.topAnchor),
            previewPane.bottomAnchor.constraint(equalTo: emptyContainer.bottomAnchor),

            previewThumbBox.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfPreviewThumbWidth),
            previewThumbBox.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfPreviewThumbHeight),

            previewThumbImage.leadingAnchor.constraint(
                equalTo: previewThumbBox.leadingAnchor, constant: SurfaceCraftMetrics.pdfPreviewCardPad),
            previewThumbImage.trailingAnchor.constraint(
                equalTo: previewThumbBox.trailingAnchor, constant: -SurfaceCraftMetrics.pdfPreviewCardPad),
            previewThumbImage.topAnchor.constraint(
                equalTo: previewThumbBox.topAnchor, constant: SurfaceCraftMetrics.pdfPreviewCardPad),
            previewThumbImage.bottomAnchor.constraint(
                equalTo: previewThumbBox.bottomAnchor, constant: -SurfaceCraftMetrics.pdfPreviewCardPad),

            previewStack.leadingAnchor.constraint(
                equalTo: previewPane.leadingAnchor, constant: SurfaceCraftMetrics.pdfEmptyPad),
            previewStack.trailingAnchor.constraint(
                equalTo: previewPane.trailingAnchor, constant: -SurfaceCraftMetrics.pdfEmptyPad),
            previewStack.centerYAnchor.constraint(equalTo: previewPane.centerYAnchor),
        ])
    }

    /// Scans Desktop, Downloads, and Documents (fast, bounded depth) for recent `.pdf` files.
    public func loadRecentPdfs(in roots: [(label: String, url: URL)]? = nil) {
        hasLoadedRecents = true
        let fm = FileManager.default
        let home = fm.homeDirectoryForCurrentUser
        let scanRoots =
            roots ?? [
                ("Desktop", home.appendingPathComponent("Desktop", isDirectory: true)),
                ("Downloads", home.appendingPathComponent("Downloads", isDirectory: true)),
                ("Documents", home.appendingPathComponent("Documents", isDirectory: true)),
            ]

        var found: [RecentPdfItem] = []
        var seenPaths = Set<String>()
        let keys: [URLResourceKey] = [.isDirectoryKey, .contentModificationDateKey, .fileSizeKey, .isRegularFileKey]

        func scanDir(_ dir: URL, folderLabel: String, depth: Int) {
            guard depth <= SurfaceCraftMetrics.pdfRecentScanDepth else { return }
            guard
                let items = try? fm.contentsOfDirectory(
                    at: dir, includingPropertiesForKeys: keys, options: [.skipsHiddenFiles])
            else { return }
            for url in items {
                guard let vals = try? url.resourceValues(forKeys: Set(keys)) else { continue }
                if vals.isDirectory == true {
                    if depth < SurfaceCraftMetrics.pdfRecentScanDepth {
                        scanDir(url, folderLabel: folderLabel, depth: depth + 1)
                    }
                    continue
                }
                guard vals.isRegularFile == true, url.pathExtension.lowercased() == "pdf" else { continue }
                let path = url.path
                guard seenPaths.insert(path).inserted else { continue }
                let sizeBytes = Int64(vals.fileSize ?? 0)
                let sizeLabel = ByteCountFormatter.string(fromByteCount: sizeBytes, countStyle: .file)
                let modified = vals.contentModificationDate ?? .distantPast
                found.append(
                    RecentPdfItem(
                        url: url,
                        name: url.lastPathComponent,
                        folderLabel: folderLabel,
                        sizeLabel: sizeLabel,
                        modifiedDate: modified
                    ))
            }
        }

        for root in scanRoots {
            scanDir(root.url, folderLabel: root.label, depth: 1)
        }

        found.sort { $0.modifiedDate > $1.modifiedDate }
        recentPdfs = Array(found.prefix(SurfaceCraftMetrics.pdfRecentMaxItems))
        filterRecentPdfs(query: lastQueryText)
    }

    public func filterRecentPdfs(query: String) {
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if needle.isEmpty {
            filteredRecents = recentPdfs
        } else {
            filteredRecents = recentPdfs.filter {
                $0.name.lowercased().contains(needle) || $0.folderLabel.lowercased().contains(needle)
            }
        }
        selectedRecentIndex = filteredRecents.isEmpty ? 0 : min(selectedRecentIndex, filteredRecents.count - 1)
        rebuildRecentRows()
        updateRecentPreview()
    }

    /// Moves the Recent PDF selection with `↑` / `↓` keys.
    public func moveRecentSelection(by delta: Int) -> Bool {
        guard document == nil else { return false }
        guard !filteredRecents.isEmpty else { return true }
        let next = min(max(selectedRecentIndex + delta, 0), filteredRecents.count - 1)
        if next != selectedRecentIndex {
            selectedRecentIndex = next
            updateRecentSelectionAppearance()
            updateRecentPreview()
            scrollSelectedRecentIntoView()
        }
        return true
    }

    /// Opens the currently highlighted Recent PDF on `↵`, or launches the Open dialog if none exist.
    @discardableResult
    public func openSelectedRecent() -> Bool {
        guard document == nil else { return false }
        if filteredRecents.indices.contains(selectedRecentIndex) {
            return openDocument(at: filteredRecents[selectedRecentIndex].url)
        }
        openClicked()
        return true
    }

    func rebuildRecentRows() {
        for sub in recentStack.arrangedSubviews {
            recentStack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }
        recentRowViews.removeAll()

        let countText =
            filteredRecents.isEmpty
            ? "No PDFs found"
            : "\(filteredRecents.count) \(filteredRecents.count == 1 ? "file" : "files")"
        recentCountBadge.stringValue = countText

        if filteredRecents.isEmpty {
            let emptyLabel = NSTextField(
                labelWithString: lastQueryText.isEmpty
                    ? "No recent PDFs in Desktop, Downloads, or Documents.\nPress ⌘O to browse or drop a PDF here."
                    : "No recent PDF matching \"\(lastQueryText)\". Press ⌘O to browse.")
            emptyLabel.font = SurfaceCraftMetrics.pdfDropSubFont
            emptyLabel.textColor = FlashColor.textSecondary
            emptyLabel.lineBreakMode = .byWordWrapping
            emptyLabel.translatesAutoresizingMaskIntoConstraints = false
            recentStack.addArrangedSubview(emptyLabel)
            return
        }

        let relFmt = RelativeDateTimeFormatter()
        relFmt.unitsStyle = .abbreviated

        for (idx, item) in filteredRecents.enumerated() {
            let row = NSView()
            row.wantsLayer = true
            row.layer?.cornerRadius = SurfaceCraftMetrics.pdfRecentRadius
            row.layer?.borderWidth = PanelMetrics.dividerWidth
            row.translatesAutoresizingMaskIntoConstraints = false

            let click = NSClickGestureRecognizer(target: self, action: #selector(recentRowClicked(_:)))
            row.addGestureRecognizer(click)

            let iconView = NSImageView()
            let cfg = SurfaceCraftMetrics.mediaSymbolConfig(
                pointSize: SurfaceCraftMetrics.pdfRecentIconSize, bold: false)
            iconView.image = NSImage(systemSymbolName: "doc.richtext", accessibilityDescription: nil)?
                .withSymbolConfiguration(cfg)
            iconView.contentTintColor = FlashColor.accentFill
            iconView.translatesAutoresizingMaskIntoConstraints = false

            let titleLbl = NSTextField(labelWithString: item.name)
            titleLbl.font = SurfaceCraftMetrics.pdfRecentTitleFont
            titleLbl.textColor = FlashColor.textPrimary
            titleLbl.lineBreakMode = .byTruncatingMiddle
            titleLbl.translatesAutoresizingMaskIntoConstraints = false

            let dateStr = relFmt.localizedString(for: item.modifiedDate, relativeTo: Date())
            let subLbl = NSTextField(labelWithString: "\(item.folderLabel)  ·  \(item.sizeLabel)  ·  \(dateStr)")
            subLbl.font = SurfaceCraftMetrics.pdfRecentSubFont
            subLbl.textColor = FlashColor.textSecondary
            subLbl.lineBreakMode = .byTruncatingTail
            subLbl.translatesAutoresizingMaskIntoConstraints = false

            let textCol = NSStackView(views: [titleLbl, subLbl])
            textCol.orientation = .vertical
            textCol.alignment = .leading
            textCol.spacing = DashboardMetrics.smallGap
            textCol.translatesAutoresizingMaskIntoConstraints = false

            let enterHint = NSTextField(labelWithString: "↵")
            enterHint.font = SurfaceCraftMetrics.pdfRecentBadgeFont
            enterHint.textColor = FlashColor.textTertiary
            enterHint.translatesAutoresizingMaskIntoConstraints = false

            row.addSubview(iconView)
            row.addSubview(textCol)
            row.addSubview(enterHint)

            NSLayoutConstraint.activate([
                row.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfRecentRowHeight),
                iconView.leadingAnchor.constraint(
                    equalTo: row.leadingAnchor, constant: SurfaceCraftMetrics.pdfRecentPadH),
                iconView.centerYAnchor.constraint(equalTo: row.centerYAnchor),
                iconView.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfRecentIconSize),

                textCol.leadingAnchor.constraint(
                    equalTo: iconView.trailingAnchor, constant: SurfaceCraftMetrics.pdfRecentPadH),
                textCol.trailingAnchor.constraint(
                    lessThanOrEqualTo: enterHint.leadingAnchor, constant: -SurfaceCraftMetrics.pdfToolbarGap),
                textCol.centerYAnchor.constraint(equalTo: row.centerYAnchor),

                enterHint.trailingAnchor.constraint(
                    equalTo: row.trailingAnchor, constant: -SurfaceCraftMetrics.pdfRecentPadH),
                enterHint.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            ])

            recentStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: recentStack.widthAnchor).isActive = true
            row.setAccessibilityIdentifier("flash.pdf.recent.\(idx)")
            recentRowViews.append(row)
        }
        updateRecentSelectionAppearance()
    }

    func updateRecentSelectionAppearance() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let restBg = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        let selBg = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: true).cgColor
        let restBorder = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        let selBorder = FlashColor.accentFill.cgColor
        for (idx, row) in recentRowViews.enumerated() {
            let selected = idx == selectedRecentIndex
            row.layer?.backgroundColor = selected ? selBg : restBg
            row.layer?.borderColor = selected ? selBorder : restBorder
            row.layer?.borderWidth =
                selected ? SurfaceCraftMetrics.gridSelectedBorderWidth : PanelMetrics.dividerWidth
        }
    }

    func updateRecentPreview() {
        guard filteredRecents.indices.contains(selectedRecentIndex) else {
            let iconCfg = SurfaceCraftMetrics.mediaSymbolConfig(
                pointSize: SurfaceCraftMetrics.pdfDropIconSize, bold: false)
            previewThumbImage.image = NSImage(systemSymbolName: "doc.richtext", accessibilityDescription: "PDF Studio")?
                .withSymbolConfiguration(iconCfg)
            previewThumbImage.contentTintColor = FlashColor.accentFill
            previewTitleLabel.stringValue = "Drop a PDF here to open & edit"
            previewMetaLabel.stringValue = "⌘O Browse  ·  ⌘M Merge  ·  100% Offline"
            return
        }
        let item = filteredRecents[selectedRecentIndex]
        previewTitleLabel.stringValue = item.name
        if let cached = recentThumbCache[item.url] {
            previewThumbImage.contentTintColor = nil
            previewThumbImage.image = cached.image
            previewMetaLabel.stringValue =
                "\(cached.pages) \(cached.pages == 1 ? "page" : "pages")  ·  \(item.sizeLabel)  ·  \(cached.sizeText)  ·  Press ↵ to open"
            return
        }
        if let doc = PDFDocument(url: item.url), let page = doc.page(at: 0) {
            let thumbSize = NSSize(
                width: SurfaceCraftMetrics.pdfPreviewThumbWidth,
                height: SurfaceCraftMetrics.pdfPreviewThumbHeight)
            let img = page.thumbnail(of: thumbSize, for: .mediaBox)
            let box = page.bounds(for: .mediaBox)
            let sizeText = "\(Int(box.width.rounded()))×\(Int(box.height.rounded())) pt"
            recentThumbCache[item.url] = (img, doc.pageCount, sizeText)
            previewThumbImage.contentTintColor = nil
            previewThumbImage.image = img
            previewMetaLabel.stringValue =
                "\(doc.pageCount) \(doc.pageCount == 1 ? "page" : "pages")  ·  \(item.sizeLabel)  ·  \(sizeText)  ·  Press ↵ to open"
        } else {
            let iconCfg = SurfaceCraftMetrics.mediaSymbolConfig(
                pointSize: SurfaceCraftMetrics.pdfDropIconSize, bold: false)
            previewThumbImage.image = NSImage(systemSymbolName: "doc.richtext", accessibilityDescription: item.name)?
                .withSymbolConfiguration(iconCfg)
            previewThumbImage.contentTintColor = FlashColor.accentFill
            previewMetaLabel.stringValue = "\(item.folderLabel)  ·  \(item.sizeLabel)  ·  Press ↵ to open"
        }
    }

    func scrollSelectedRecentIntoView() {
        guard recentRowViews.indices.contains(selectedRecentIndex) else { return }
        recentRowViews[selectedRecentIndex].scrollToVisible(recentRowViews[selectedRecentIndex].bounds)
    }

    @objc private func recentRowClicked(_ sender: NSClickGestureRecognizer) {
        guard let clicked = sender.view, let idx = recentRowViews.firstIndex(where: { $0 === clicked }) else {
            return
        }
        selectedRecentIndex = idx
        updateRecentSelectionAppearance()
        updateRecentPreview()
        if filteredRecents.indices.contains(idx) {
            _ = openDocument(at: filteredRecents[idx].url)
        }
    }
}

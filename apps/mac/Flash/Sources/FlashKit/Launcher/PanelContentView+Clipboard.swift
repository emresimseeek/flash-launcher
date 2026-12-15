import AppKit

extension PanelContentView {
    /// Positions whichever list-area surface is active: marketplace grid, emoji grid, store source
    /// split pane, clipboard history split pane, monitor bento, or the full-width result list.
    func layoutListArea(width: CGFloat, height: CGFloat, tableTop: CGFloat, footerTop: CGFloat, side: CGFloat) {
        let fullListFrame = NSRect(x: side, y: tableTop, width: width - 2 * side, height: max(footerTop - tableTop, 0))
        let listFrame = NSRect(
            x: side, y: tableTop, width: width - 2 * side,
            height: max(footerTop - PanelMetrics.listBottomPadding - tableTop, 0))
        for view in [
            monitorBento, calcHero, widgetStrip, storeMarketplace, emojiGrid, mediaController, inlineQuickAi,
            storeSourcePane, clipboardDivider, clipboardPreview,
        ] as [NSView] where view.isHidden && view.frame != .zero {
            view.frame = .zero
        }
        if showsInlineQuickAi {
            scroll.frame = .zero
            inlineQuickAi.frame = NSRect(x: 0, y: tableTop, width: width, height: max(height - tableTop, 0))
            return
        }
        if showsStoreMarketplace, content == .list {
            scroll.frame = .zero
            // Run to the panel's bottom edge under the floating capsule and its fade, matching `scroll`;
            // `StoreMarketplaceView` applies tokenized bottom content margins so the last item clears the HUD.
            storeMarketplace.frame = NSRect(x: 0, y: tableTop, width: width, height: max(height - tableTop, 0))
        } else if showsEmojiGrid, content == .list {
            scroll.frame = .zero
            emojiGrid.frame = NSRect(x: 0, y: tableTop, width: width, height: max(footerTop - tableTop, 0))
        } else if showsMediaController, content == .list {
            scroll.frame = .zero
            mediaController.frame = NSRect(x: 0, y: tableTop, width: width, height: max(footerTop - tableTop, 0))
        } else if showsStoreSource, content == .list {
            let listW = min(PanelMetrics.sourceListWidth, max(listFrame.width, 0))
            scroll.frame = NSRect(x: side, y: tableTop, width: listW, height: listFrame.height)
            let paneX = side + listW + PanelMetrics.dividerWidth
            storeSourcePane.frame = NSRect(
                x: paneX, y: tableTop, width: max(width - paneX - side, 0), height: listFrame.height)
        } else if showsClipboardPreview, content == .list {
            let listPaneWidth: CGFloat
            if width > PanelMetrics.width {
                let proportional = (width * ClipboardPreviewMetrics.studioListRatio).rounded(.down)
                listPaneWidth = min(
                    max(proportional, ClipboardPreviewMetrics.listWidth), ClipboardPreviewMetrics.studioMaxListWidth)
            } else {
                listPaneWidth = min(ClipboardPreviewMetrics.listWidth, max(width, 0))
            }
            let dividerWidth = PanelMetrics.dividerWidth
            scroll.frame = NSRect(
                x: side, y: tableTop, width: max(listPaneWidth - 2 * side, 0), height: fullListFrame.height)
            clipboardDivider.frame = NSRect(
                x: listPaneWidth, y: tableTop, width: dividerWidth, height: fullListFrame.height)
            let paneX = listPaneWidth + dividerWidth
            clipboardPreview.frame = NSRect(
                x: paneX, y: tableTop, width: max(width - paneX, 0), height: fullListFrame.height)
        } else if showsMonitorBento, content == .list {
            let bentoH = min(PanelMetrics.bentoHeight, listFrame.height)
            monitorBento.frame = NSRect(x: 0, y: tableTop, width: width, height: bentoH)
            scroll.frame = NSRect(
                x: side, y: tableTop + bentoH, width: width - 2 * side,
                height: max(fullListFrame.height - bentoH, 0))
        } else if showsCalcHero, content == .list {
            let heroH = min(StitchLookupCalcMetrics.calcHeroHeight, listFrame.height)
            calcHero.frame = NSRect(x: 0, y: tableTop, width: width, height: heroH)
            scroll.frame = NSRect(
                x: side, y: tableTop + heroH, width: width - 2 * side,
                height: max(fullListFrame.height - heroH, 0))
        } else if showsPluginSplitDetail, content == .list {
            let splitTop = tableTop + pluginTopInset
            let leftWidth = (width * SurfaceCraftMetrics.pluginSplitLeftRatio).rounded(.down)
            scroll.frame = NSRect(
                x: side, y: splitTop, width: max(leftWidth - 2 * side, 0),
                height: max(footerTop - splitTop, 0))
        } else {
            // Rows run to the panel's bottom edge, under the floating capsule and its fade; the
            // scroll view's bottom inset lets the last row scroll clear of the capsule.
            let widgetsOffset = layoutWidgetStripIfVisible(width: width, tableTop: tableTop, side: side)
            let top = tableTop + pluginTopInset + widgetsOffset
            scroll.frame = NSRect(
                x: side, y: top, width: width - 2 * side,
                height: max(height - top, 0))
        }
    }
}

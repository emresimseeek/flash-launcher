import AppKit

extension PanelContentView {
    /// Mounts or unmounts the opt-in Root Search widget strip so disabled state pays zero layout cost.
    func updateWidgetStripMount() {
        setMounted(widgetStrip, visible: showsWidgetStrip && content == .list, below: footer)
    }

    /// Lays out `widgetStrip` right beneath the search row when visible, returning the vertical space
    /// to offset the result list by (`0` whenever widgets are off or hidden).
    func layoutWidgetStripIfVisible(width: CGFloat, tableTop: CGFloat, side: CGFloat) -> CGFloat {
        guard showsWidgetStrip, content == .list else {
            if widgetStrip.frame != .zero {
                widgetStrip.frame = .zero
            }
            return 0
        }
        let stripWidth = max(width - 2 * side, 0)
        widgetStrip.frame = NSRect(
            x: side, y: tableTop, width: stripWidth, height: WidgetMetrics.stripHeight)
        return WidgetMetrics.totalStripHeight
    }
}

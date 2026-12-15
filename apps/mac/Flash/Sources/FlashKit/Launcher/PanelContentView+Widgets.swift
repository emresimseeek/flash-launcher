import AppKit

extension PanelContentView {
    /// Mounts or unmounts the opt-in Root Search widget strip so disabled state pays zero layout cost.
    func updateWidgetStripMount() {
        setMounted(widgetStrip, visible: showsWidgetStrip && content == .list, below: footer)
    }

    /// Lays out `widgetStrip` right beneath the search row when visible, aligned cleanly to
    /// `WidgetMetrics.stripInset` (`contentInset`) so Bento cards line up with the search mark.
    func layoutWidgetStripIfVisible(width: CGFloat, tableTop: CGFloat, side: CGFloat) -> CGFloat {
        guard showsWidgetStrip, content == .list else {
            if widgetStrip.frame != .zero {
                widgetStrip.frame = .zero
            }
            return 0
        }
        let inset = max(WidgetMetrics.stripInset, side)
        let stripWidth = max(width - 2 * inset, 0)
        let innerH = widgetStrip.preferredInnerHeight(forPanelHeight: bounds.height)
        guard innerH > 0 else {
            if widgetStrip.frame != .zero {
                widgetStrip.frame = .zero
            }
            return 0
        }
        widgetStrip.frame = NSRect(
            x: inset,
            y: tableTop + WidgetMetrics.stripPadTop,
            width: stripWidth,
            height: innerH)
        return WidgetMetrics.stripPadTop + innerH + WidgetMetrics.stripPadBottom
    }
}

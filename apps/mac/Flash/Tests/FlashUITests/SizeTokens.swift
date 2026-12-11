import AppKit
import CoreGraphics
import Foundation

/// The sizes of `design/tokens/size.tokens.json` as points, by dotted path (`launcher.height`), so
/// the real-app steps measure against the token values, never against copies of them. A missing
/// or unreadable token is 0, which every size check then fails on.
enum SizeTokens {
    private static let points: [String: Double] = {
        let file = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appending(path: "design/tokens/size.tokens.json")
        guard let data = try? Data(contentsOf: file),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return [:] }
        var out: [String: Double] = [:]
        func walk(_ node: [String: Any], _ prefix: String) {
            for (key, value) in node where !key.hasPrefix("$") {
                guard let child = value as? [String: Any] else { continue }
                if let raw = child["$value"] {
                    let text = "\(raw)".replacingOccurrences(of: "px", with: "")
                    if let number = Double(text) { out[prefix + key] = number }
                } else {
                    walk(child, prefix + key + ".")
                }
            }
        }
        walk(root, "")
        return out
    }()

    static func value(_ path: String) -> CGFloat {
        CGFloat(points[path] ?? 0)
    }

    /// Monitor-responsive base size for the active display (matches `PanelFrame.swift`).
    static var expectedBaseSize: CGSize {
        let visible =
            (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame
            ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        let rawW = (visible.width * 0.42).rounded()
        let rawH = (visible.height * 0.48).rounded()
        let baseW = min(max(rawW, 700), 960)
        let baseH = min(max(rawH, 450), 600)
        let capW = min((visible.width * 0.90).rounded(.down), max(visible.width - 2 * 16, 0))
        let capH = (visible.height * 0.90).rounded(.down)
        return CGSize(width: min(baseW, capW), height: min(baseH, capH))
    }

    /// Monitor-responsive studio preset size for the active display (matches `PanelFrame.swift`).
    static var expectedStudioSize: CGSize {
        let visible =
            (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame
            ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        let base = expectedBaseSize
        let studioW = min(max((visible.width * 0.56).rounded(), 880), 1180)
        let studioH = min(max((visible.height * 0.64).rounded(), 560), 760)
        let capW = min((visible.width * 0.90).rounded(.down), max(visible.width - 2 * 16, 0))
        let capH = (visible.height * 0.90).rounded(.down)
        return CGSize(width: min(max(base.width, studioW), capW), height: min(max(base.height, studioH), capH))
    }

    /// Full visible rows in the responsive base panel (matches `PanelMetrics.visibleRows(forPanelHeight:)`).
    static func expectedVisibleRows(forPanelHeight panelHeight: CGFloat) -> Int {
        let rowHeight = value("launcher.rowHeight")
        let chrome =
            searchHeight + dividerWidth + value("launcher.listTopPadding")
            + value("launcher.sectionHeaderHeight") + value("space.s") + dividerWidth + footerHeight
        let available = max(panelHeight - chrome, rowHeight)
        return max(1, Int((available / rowHeight).rounded(.down)))
    }

    static var launcherWidth: CGFloat { value("launcher.width") }
    static var contentInset: CGFloat { value("launcher.contentInset") }
    static var searchIconSize: CGFloat { value("launcher.searchIconSize") }
    static var searchHeight: CGFloat { value("launcher.searchHeight") }
    static var searchFieldHeight: CGFloat { value("launcher.searchFieldHeight") }
    static var launcherHeight: CGFloat { value("launcher.height") }
    static var footerHeight: CGFloat { value("launcher.footerHeight") }
    static var footerButtonHeight: CGFloat { value("launcher.footerButtonHeight") }
    static var dividerWidth: CGFloat { value("launcher.dividerWidth") }
    static var actionsOffset: CGFloat { value("actions.offset") }
    static var actionItem: CGFloat { value("actions.itemHeight") }
    static var actionsShown: Int { Int(value("actions.maxVisibleItems")) }
    /// The ⌘K window without its items: its header, the two row insets, the divider and the filter.
    static var actionsChrome: CGFloat {
        value("launcher.sectionHeaderHeight") + 2 * value("launcher.rowInset") + dividerWidth
            + value("actions.filterHeight")
    }
}

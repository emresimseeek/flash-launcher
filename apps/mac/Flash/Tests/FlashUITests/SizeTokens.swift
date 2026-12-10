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

import AppKit
import FlashCore
import Foundation

/// Design tokens and geometry constants for the floating drag-and-drop File Shelf panel.
/// Lives inside `Design/` so all UI metrics stay centralized and `ui-values` stays clean.
public enum FileShelfMetrics {
    /// Maximum number of files held on the shelf at once.
    public static let maxCount = 64

    /// Default panel dimensions and screen margin.
    public static let panelWidth: CGFloat = 340
    public static let panelHeight: CGFloat = 400
    public static let screenMargin: CGFloat = 24
    public static let halfDivisor: CGFloat = 2

    /// Space Black Matte chrome metrics.
    public static let cornerRadius = CGFloat(FlashTokens.Radius.popover)
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let dropBorderWidth: CGFloat = 2
    public static let headerHeight: CGFloat = 40
    public static let footerHeight: CGFloat = 38
    public static let rowHeight: CGFloat = 40
    public static let padH: CGFloat = 12
    public static let padV: CGFloat = 8
    public static let iconSize: CGFloat = 22
    public static let buttonSize: CGFloat = 24
    public static let buttonIconSize: CGFloat = 12
    public static let rowRemoveSize: CGFloat = 20
    public static let gap: CGFloat = 6
    public static let smallGap: CGFloat = 4
    public static let actionPillHeight: CGFloat = 24
    public static let actionPillPadH: CGFloat = 10
    public static let actionPillRadius = CGFloat(FlashTokens.Radius.keycap)
    public static let emptyHintMaxWidth: CGFloat = 240
    public static let emptyHintHeight: CGFloat = 44
    public static let sizeColumnWidth: CGFloat = 64

    /// Byte-size formatting thresholds.
    public static let byteUnit: Double = 1024
    public static let kiloLimit: UInt64 = 1024
    public static let megaLimit: UInt64 = 1_048_576
    public static let gigaLimit: UInt64 = 1_073_741_824
    public static let singleItemCount = 1
}

/// Shared identity and shortcut for the Swift-only "Add to File Shelf" action in ⌘K.
public enum FileShelfAction {
    public static let title = "Add to File Shelf"
    public static let shortcut = Shortcut(.letter("B"), hasPrimary: true, hasAlt: true)

    public static let rowAction = RowAction(
        kind: .pin,
        shortcut: shortcut,
        title: title
    )

    public static func isMatch(_ action: RowAction) -> Bool {
        action.kind == .pin && action.title == title
    }
}

import AppKit
import FlashCore
import Foundation

/// Design tokens and geometry constants for floating pinned image overlays.
/// Lives inside `Design/` so all UI metrics stay centralized and `ui-values` stays clean.
public enum PinOverlayMetrics {
    /// Maximum number of simultaneous pinned overlays before the oldest is evicted.
    public static let maxCount = 8

    /// Scale bounds and step sizes for zooming pinned overlays.
    public static let minScale: CGFloat = 0.25
    public static let maxScale: CGFloat = 4.0
    public static let defaultScale: CGFloat = 1.0
    public static let scaleStep: CGFloat = 0.15
    public static let scrollScaleFactor: CGFloat = 0.04
    public static let percentMultiplier: CGFloat = 100

    /// Opacity bounds and step sizes for translucent overlays.
    public static let minOpacity: CGFloat = 0.25
    public static let maxOpacity: CGFloat = 1.0
    public static let defaultOpacity: CGFloat = 1.0
    public static let opacityStep: CGFloat = 0.10

    /// Initial panel sizing and screen cascade geometry.
    public static let minEdge: CGFloat = 140
    public static let defaultMaxEdge: CGFloat = 640
    public static let fallbackWidth: CGFloat = 320
    public static let fallbackHeight: CGFloat = 240
    public static let cascadeStep: CGFloat = 28
    public static let screenMargin: CGFloat = 24
    public static let halfDivisor: CGFloat = 2

    /// Space Black Matte chrome geometry for the borderless overlay and hover HUD.
    public static let cornerRadius = CGFloat(FlashTokens.Radius.popover)
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let hudHeight: CGFloat = 30
    public static let hudCornerRadius = CGFloat(FlashTokens.Radius.control)
    public static let hudInset: CGFloat = 8
    public static let hudPadH: CGFloat = 8
    public static let hudGap: CGFloat = 4
    public static let hudButtonSize: CGFloat = 22
    public static let hudButtonIconSize: CGFloat = 12
    public static let hudButtonCount: CGFloat = 6
    public static let hudGapCount: CGFloat = 6
    public static let hudBadgeMinWidth: CGFloat = 68
    public static let hudBackgroundAlpha: CGFloat = 0.90
    public static let hudFadeDuration: TimeInterval = 0.14
    public static let doubleClickCount = 2

    /// Compact "Pin" action pill placed inside the Clipboard image preview footer.
    public static let previewPinButtonHeight: CGFloat = 22
    public static let previewPinButtonPadH: CGFloat = 8
    public static let previewPinIconSize: CGFloat = 11
    public static let previewPinGap: CGFloat = 4
    public static let previewPinRadius: CGFloat = 6

    /// Space Black Matte translucent background for the floating overlay HUD capsule.
    @MainActor
    public static func hudBackground(for view: NSView) -> CGColor {
        let base = FlashColor.cgColor(FlashColor.bgElevated, for: view)
        return base.copy(alpha: hudBackgroundAlpha) ?? base
    }
}

/// Shared identity and shortcut for the Swift-only "Pin to Screen" action in ⌘K and previews.
public enum PinOverlayAction {
    public static let title = "Pin to Screen"
    public static let shortcut = Shortcut(.letter("P"), hasPrimary: true, hasAlt: true)

    public static let rowAction = RowAction(
        kind: .pin,
        shortcut: shortcut,
        title: title,
        icon: "pin"
    )

    public static func isMatch(_ action: RowAction) -> Bool {
        action.kind == .pin && action.title == title
    }
}

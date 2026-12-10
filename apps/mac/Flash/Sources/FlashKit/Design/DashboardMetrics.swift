import AppKit
import FlashCore

/// Layout metrics, typography, and color helpers for API 1.13 Dashboard, Hero Banner,
/// Swatch Grid, and Glyph Grid surfaces.
/// Centralized under `Design/` to satisfy `cargo xtask ui-values`.
public enum DashboardMetrics {
    public static let inset: CGFloat = 14
    public static let gridGap: CGFloat = 10
    public static let sectionGap: CGFloat = 10
    public static let cardRadius: CGFloat = 10
    public static let heroRadius: CGFloat = 12
    public static let cardPad: CGFloat = 12
    public static let heroPad: CGFloat = 14
    public static let elementGap: CGFloat = 6
    public static let smallGap: CGFloat = 4
    public static let badgeGap: CGFloat = 6

    public static let heroHeight: CGFloat = 112
    public static let heroCompactHeight: CGFloat = 88
    public static let kpiCardHeight: CGFloat = 116
    public static let secondaryRowHeight: CGFloat = 56
    public static let secondaryRowRadius: CGFloat = 10
    public static let secondaryRowPadH: CGFloat = 14
    public static let secondaryIconBoxSize: CGFloat = 32
    public static let secondaryIconBoxRadius: CGFloat = 8
    public static let secondaryBadgePadH: CGFloat = 8
    public static let secondaryBadgePadV: CGFloat = 3
    public static let secondaryBadgeRadius: CGFloat = 6
    public static let secondaryIconBgAlpha: CGFloat = 0.14
    public static let secondarySubtitleLines: Int = 2

    public static let progressHeight: CGFloat = 4
    public static let progressRadius: CGFloat = 2
    public static let sparklineHeight: CGFloat = 26
    public static let sparklineHeroHeight: CGFloat = 34
    public static let sparklineStrokeWidth: CGFloat = 1.75
    public static let sparklineFillAlpha: CGFloat = 0.18
    public static let sparklineDotRadius: CGFloat = 2.5
    public static let sparklineInsetY: CGFloat = 3

    public static let selectedBorderWidth: CGFloat = 1.5
    public static let normalBorderWidth: CGFloat = 1
    public static let iconSize: CGFloat = 16
    public static let swatchPillPadH: CGFloat = 6
    public static let swatchPillPadV: CGFloat = 2
    public static let swatchPillRadius: CGFloat = 4
    public static let swatchPillBgAlpha: CGFloat = 0.22

    public static var heroValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 28, weight: .bold) }
    public static var kpiValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 22, weight: .bold) }
    public static var heroTitleFont: NSFont { NSFont.systemFont(ofSize: 14.5, weight: .semibold) }
    public static var cardTitleFont: NSFont { NSFont.systemFont(ofSize: 12, weight: .medium) }
    public static var cardSubtitleFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var secondaryTitleFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .semibold) }
    public static var secondarySubtitleFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var secondaryBadgeFont: NSFont { NSFont.systemFont(ofSize: 10.5, weight: .semibold) }
    public static var glyphFont: NSFont { NSFont.systemFont(ofSize: 28, weight: .medium) }
    public static var swatchHexFont: NSFont { NSFont.monospacedSystemFont(ofSize: 10.5, weight: .semibold) }

    public static let lightInk = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.96)
    public static let darkInk = NSColor(srgbRed: 0.07, green: 0.08, blue: 0.10, alpha: 0.92)
    public static let lightInkPillBg = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: swatchPillBgAlpha)
    public static let darkInkPillBg = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: swatchPillBgAlpha)
    public static let progressTrackDark = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.10)
    public static let progressTrackLight = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.08)

    public static func inkColor(light: Bool) -> NSColor {
        light ? lightInk : darkInk
    }

    public static func swatchPillBackground(lightInk: Bool) -> NSColor {
        lightInk ? lightInkPillBg : darkInkPillBg
    }

    public static func progressTrackColor(dark: Bool) -> NSColor {
        dark ? progressTrackDark : progressTrackLight
    }

    public static func sparklineFillColor(tone: UInt32, dark: Bool) -> NSColor {
        RichUIColors.badgeForeground(tone: tone, dark: dark).withAlphaComponent(sparklineFillAlpha)
    }

    public static func secondaryIconFill(tone: UInt32, dark: Bool) -> NSColor {
        RichUIColors.badgeForeground(tone: tone, dark: dark).withAlphaComponent(secondaryIconBgAlpha)
    }

    /// Parses canonical `#RRGGBB` into an sRGB `NSColor`.
    public static func color(fromHex hex: String) -> NSColor? {
        let trimmed = hex.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("#"), trimmed.count == 7 else { return nil }
        let start = trimmed.index(after: trimmed.startIndex)
        guard let value = UInt32(trimmed[start...], radix: 16) else { return nil }
        let r = CGFloat((value >> 16) & 0xFF) / 255.0
        let g = CGFloat((value >> 8) & 0xFF) / 255.0
        let b = CGFloat(value & 0xFF) / 255.0
        return NSColor(srgbRed: r, green: g, blue: b, alpha: 1.0)
    }

    public static func clampedColumns(_ raw: UInt32) -> Int {
        let n = Int(raw)
        return (2...6).contains(n) ? n : 3
    }
}

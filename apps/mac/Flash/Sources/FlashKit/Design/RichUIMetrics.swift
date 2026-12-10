import AppKit
import FlashCore
import SwiftUI

/// Layout metrics, fonts, and timing constants for M6a plugin rich UI surfaces.
/// Lives inside `Design/` so `cargo xtask ui-values` keeps all literals centralized here.
public enum RichUIMetrics {
    public static let splitListWidth = CGFloat(FlashTokens.RichUi.splitListWidth)
    public static let splitDetailMinWidth = CGFloat(FlashTokens.RichUi.splitDetailMinWidth)
    public static let badgeHeight = CGFloat(FlashTokens.RichUi.badgeHeight)
    public static let badgePaddingH = CGFloat(FlashTokens.RichUi.badgePaddingH)
    public static let badgeRadius = CGFloat(FlashTokens.RichUi.badgeRadius)
    public static let badgeGap = CGFloat(FlashTokens.RichUi.badgeGap)
    public static let filterMinWidth = CGFloat(FlashTokens.RichUi.filterMinWidth)
    public static let toastHeight = CGFloat(FlashTokens.RichUi.toastHeight)
    public static let toastPaddingH = CGFloat(FlashTokens.RichUi.toastPaddingH)
    public static let toastRadius = CGFloat(FlashTokens.RichUi.toastRadius)
    public static let hudPaddingH = CGFloat(FlashTokens.RichUi.hudPaddingH)
    public static let hudPaddingV = CGFloat(FlashTokens.RichUi.hudPaddingV)
    public static let hudRadius = CGFloat(FlashTokens.RichUi.hudRadius)
    public static let hudMaxWidth = CGFloat(FlashTokens.RichUi.hudMaxWidth)
    public static let emptyIconSize = CGFloat(FlashTokens.RichUi.emptyIconSize)

    public static let filterBarHeight: CGFloat = 34
    public static let filterBarPaddingH: CGFloat = CGFloat(FlashTokens.Space.l)
    public static let toastBottomInset: CGFloat = 10
    public static let toastSideInset: CGFloat = 14
    public static let hudBottomMargin: CGFloat = 72
    public static let hudHeight: CGFloat = 40
    public static let hudIconSize: CGFloat = 16
    public static let hudGap: CGFloat = 8
    public static let emptyStackGap: CGFloat = 8
    public static let emptyMaxWidth: CGFloat = 340
    public static let sectionBadgeHeight: CGFloat = 18
    public static let toastDismissDelay: Duration = .seconds(3.5)
    public static let hudDismissDelay: Duration = .seconds(1.8)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)

    public static var badgeFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .medium) }
    public static var toastTitleFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .semibold) }
    public static var toastMessageFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var hudFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .medium) }
    public static var emptyTitleFont: NSFont { NSFont.systemFont(ofSize: 15, weight: .semibold) }
    public static var emptyDescriptionFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .regular) }
    public static var filterFont: NSFont { NSFont.systemFont(ofSize: 12, weight: .medium) }
}

/// Dynamic Space Black Matte colors for plugin badges, toasts, and floating HUD.
public enum RichUIColors {
    public static func badgeBackground(tone: UInt32, dark: Bool) -> NSColor {
        switch tone {
        case 1: FlashTokens.Color.Badge.accentBg.nsColor(dark: dark)
        case 2: FlashTokens.Color.Badge.successBg.nsColor(dark: dark)
        case 3: FlashTokens.Color.Badge.warningBg.nsColor(dark: dark)
        case 4: FlashTokens.Color.Badge.dangerBg.nsColor(dark: dark)
        case 5: FlashTokens.Color.Badge.purpleBg.nsColor(dark: dark)
        case 6: FlashTokens.Color.Badge.orangeBg.nsColor(dark: dark)
        default: FlashTokens.Color.Badge.neutralBg.nsColor(dark: dark)
        }
    }

    public static func badgeForeground(tone: UInt32, dark: Bool) -> NSColor {
        switch tone {
        case 1: FlashTokens.Color.Badge.accentFg.nsColor(dark: dark)
        case 2: FlashTokens.Color.Badge.successFg.nsColor(dark: dark)
        case 3: FlashTokens.Color.Badge.warningFg.nsColor(dark: dark)
        case 4: FlashTokens.Color.Badge.dangerFg.nsColor(dark: dark)
        case 5: FlashTokens.Color.Badge.purpleFg.nsColor(dark: dark)
        case 6: FlashTokens.Color.Badge.orangeFg.nsColor(dark: dark)
        default: FlashTokens.Color.Badge.neutralFg.nsColor(dark: dark)
        }
    }

    public static func toastBackground(dark: Bool) -> NSColor {
        FlashTokens.Color.Toast.bg.nsColor(dark: dark)
    }

    public static func toastBorder(dark: Bool) -> NSColor {
        FlashTokens.Color.Toast.border.nsColor(dark: dark)
    }

    public static func toastTitle(dark: Bool) -> NSColor {
        FlashTokens.Color.Toast.title.nsColor(dark: dark)
    }

    public static func toastMessage(dark: Bool) -> NSColor {
        FlashTokens.Color.Toast.message.nsColor(dark: dark)
    }

    public static func toastAccent(style: PluginToastStyle, dark: Bool) -> NSColor {
        switch style {
        case .success: FlashTokens.Color.Badge.successFg.nsColor(dark: dark)
        case .failure: FlashTokens.Color.Badge.dangerFg.nsColor(dark: dark)
        case .animated: FlashTokens.Color.Badge.accentFg.nsColor(dark: dark)
        }
    }

    public static func hudBackground(dark: Bool) -> NSColor {
        FlashTokens.Color.Hud.bg.nsColor(dark: dark)
    }

    public static func hudBorder(dark: Bool) -> NSColor {
        FlashTokens.Color.Hud.border.nsColor(dark: dark)
    }

    public static func hudText(dark: Bool) -> NSColor {
        FlashTokens.Color.Hud.text.nsColor(dark: dark)
    }
}

/// Maps plugin semantic token icon names to macOS SF Symbol names.
public enum RichUISymbols {
    public static func symbolName(for token: String) -> String? {
        switch token.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "": nil
        case "check", "checkmark", "success": "checkmark.circle.fill"
        case "alert", "warning": "exclamationmark.triangle.fill"
        case "error", "xmark", "failure": "xmark.circle.fill"
        case "info": "info.circle.fill"
        case "code": "chevron.left.forwardslash.chevron.right"
        case "trash", "delete": "trash"
        case "search", "magnifyingglass": "magnifyingglass"
        case "folder": "folder"
        case "file", "doc", "document": "doc"
        case "globe", "web": "globe"
        case "link": "link"
        case "star": "star.fill"
        case "clock", "timer": "clock"
        case "terminal": "terminal"
        case "key", "lock": "lock.fill"
        case "mail", "envelope": "envelope"
        case "calendar": "calendar"
        case "user", "person": "person.circle"
        case "gear", "settings": "gearshape"
        case "plus", "add": "plus.circle"
        case "copy", "clipboard": "doc.on.doc"
        case "edit", "pencil": "pencil"
        case "refresh", "sync": "arrow.clockwise"
        case "download": "arrow.down.circle.fill"
        case "upload": "arrow.up.circle.fill"
        case "bolt": "bolt.fill"
        case "tag": "tag"
        case "bookmark": "bookmark"
        case "sun", "clear", "clear-day": "sun.max.fill"
        case "moon", "clear-night": "moon.stars.fill"
        case "partly-cloudy", "cloud-sun": "cloud.sun.fill"
        case "cloud", "cloudy": "cloud.fill"
        case "fog": "cloud.fog.fill"
        case "drizzle", "rain": "cloud.rain.fill"
        case "snow": "cloud.snow.fill"
        case "storm", "thunder": "cloud.bolt.rain.fill"
        case "wind": "wind"
        case "drop", "humidity": "drop.fill"
        case "uv", "sun-uv": "sun.max.trianglebadge.exclamationmark"
        case "gauge", "speed", "speedometer", "barometer", "pressure": "gauge.with.needle.fill"
        case "thermometer", "feels": "thermometer.medium"
        case "sunrise", "sunset": "sunrise.fill"
        case "pin": "pin.fill"
        default: "sparkles"
        }
    }
}

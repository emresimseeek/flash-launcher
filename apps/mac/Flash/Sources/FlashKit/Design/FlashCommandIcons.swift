import AppKit
import FlashCore
import SwiftUI

extension FlashCommandIcon {
    /// The layered icon for a launcher row that has no icon of its own (no app, file, plugin or
    /// thumbnail image), or nil to keep the symbol tile. The icon key wins over the row kind, so a
    /// command keeps its own picture whatever kind it is listed as.
    public static func forResultRow(_ row: ResultRow) -> FlashCommandIcon? {
        forIconKey(row.iconKey.lowercased()) ?? forKind(row.kind)
    }

    /// The layered icon for a Settings extension page; nil keeps that page's symbol tile.
    public static func forSettingsPage(_ page: SettingsPage) -> FlashCommandIcon? {
        switch page {
        case .clipboard: .clipboard
        case .snippets: .snippets
        case .quicklinks: .quicklinks
        case .files: .files
        case .windowManagement: .windows
        case .timers: .timers
        case .calendar: .calendar
        case .plugins: .store
        default: nil
        }
    }

    /// Icon-key prefixes that share one picture, checked after the exact keys.
    private static let families: [(prefix: String, icon: FlashCommandIcon)] = [
        ("clipboard.", .clipboard), ("snippets.", .snippets), ("store.", .store), ("calendar.", .calendar),
        ("window.", .windows), ("emoji.", .emoji), ("timers.", .timers), ("quicklinks.", .quicklinks),
        ("notes.", .notes), ("tasks.", .notes), ("app_notes.", .notes), ("calculator.", .calculator),
    ]

    static func forIconKey(_ key: String) -> FlashCommandIcon? {
        guard !key.isEmpty else { return nil }
        switch key {
        case "flash.settings": return .settings
        case CommandSymbols.whatsNewIconKey: return .whatsNew
        case "system.lock": return .lock
        case "system.toggle_dark_mode", "tool.auto_theme": return .darkMode
        case "system.monitor", "tool.menubar_monitor": return .monitor
        case "system.shut_down", "system.restart", "system.sleep", "system.log_out": return .power
        case "files.search", "files.browse", "files.recent", "files.downloads": return .files
        case "navigation.switch_windows", "tool.visual_switcher", "tool.snap_zones", "workspaces.open": return .windows
        case "tool.floating_timer": return .timers
        case "plugins.store": return .store
        default: break
        }
        if let family = families.first(where: { key.hasPrefix($0.prefix) }) {
            return family.icon
        }
        if key.hasPrefix("system."), let symbol = CommandSymbols.byIconKey[key] {
            return .machined(symbol: symbol)
        }
        return nil
    }

    static func forKind(_ kind: UInt16) -> FlashCommandIcon? {
        switch kind {
        case ResultRow.snippetKind: .snippets
        case ResultRow.quicklinkKind: .quicklinks
        case ResultRow.calcKind: .calculator
        case ResultRow.timerKind: .timers
        case ResultRow.emojiKind: .emoji
        case ResultRow.calendarEventKind: .calendar
        case ResultRow.windowKind: .windows
        case ResultRow.flashNoteKind, ResultRow.flashTaskKind: .notes
        case ResultRow.pluginKind, ResultRow.pluginItemKind: .store
        default: nil
        }
    }

    /// A short name for VoiceOver; the row reads its own title, so this only names the picture.
    var accessibilityName: String {
        switch self {
        case .clipboard: "Clipboard"
        case .snippets: "Snippets"
        case .store: "Store"
        case .calendar: "Calendar"
        case .files: "Files"
        case .windows: "Windows"
        case .emoji: "Emoji"
        case .settings: "Settings"
        case .lock: "Lock"
        case .darkMode: "Appearance"
        case .monitor: "Monitor"
        case .power: "Power"
        case .calculator: "Calculator"
        case .timers: "Timer"
        case .quicklinks: "Quicklinks"
        case .notes: "Notes"
        case .whatsNew: "What's New"
        case .machined: "System"
        }
    }
}

/// Rendered icons, kept for the life of the app: a handful of images, each drawn once, so a
/// scrolling list only hands out cached `NSImage`s.
@MainActor
public enum FlashCommandIconCache {
    private struct Key: Hashable {
        let icon: FlashCommandIcon
        let points: CGFloat
    }

    private static var images: [Key: NSImage] = [:]
    /// Display scales a representation is drawn for; AppKit picks the one that fits the screen.
    private static let scales: [CGFloat] = [1, 2]
    /// The squircle fills this share of the canvas, as an app icon's artwork sits inside its
    /// canvas, so a command and an app in the same column read as the same size.
    public static let artworkShare: CGFloat = 0.9

    /// The full-colour icon `points` wide, drawn for 1x and 2x screens; never a template.
    public static func image(_ icon: FlashCommandIcon, points: CGFloat, share: CGFloat = artworkShare) -> NSImage {
        let key = Key(icon: icon, points: points * share)
        if let cached = images[key] {
            return cached
        }
        let image = NSImage(size: NSSize(width: points, height: points))
        for scale in scales {
            let side = Int((points * scale).rounded())
            let art = Int((points * share * scale).rounded())
            guard let artwork = FlashCommandIconArt.cgImage(icon, pixels: art),
                let canvas = centred(artwork, in: side)
            else { continue }
            let rep = NSBitmapImageRep(cgImage: canvas)
            rep.size = NSSize(width: points, height: points)
            image.addRepresentation(rep)
        }
        image.isTemplate = false
        image.accessibilityDescription = icon.accessibilityName
        images[key] = image
        return image
    }

    private static func centred(_ artwork: CGImage, in side: Int) -> CGImage? {
        guard artwork.width < side else { return artwork }
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
            let ctx = CGContext(
                data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        let origin = CGFloat(side - artwork.width) / 2
        ctx.draw(
            artwork,
            in: CGRect(
                x: origin.rounded(.down), y: origin.rounded(.down), width: CGFloat(artwork.width),
                height: CGFloat(artwork.height)))
        return ctx.makeImage()
    }
}

/// A layered command icon in SwiftUI (Settings sidebar, module headers), drawn from the same
/// cache as the launcher rows so both windows share one icon language.
public struct FlashCommandIconView: View {
    public let icon: FlashCommandIcon
    public let size: CGFloat

    public init(icon: FlashCommandIcon, size: CGFloat) {
        self.icon = icon
        self.size = size
    }

    public var body: some View {
        Image(nsImage: FlashCommandIconCache.image(icon, points: size, share: 1))
            .resizable()
            .interpolation(.high)
            .frame(width: size, height: size)
            .shadow(color: RaycastIconTone.swiftUIShadowColor, radius: 2, y: 1)
            .accessibilityHidden(true)
    }
}

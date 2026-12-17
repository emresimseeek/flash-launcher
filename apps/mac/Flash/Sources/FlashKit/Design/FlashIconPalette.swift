import AppKit
import FlashCore
import QuartzCore
import SwiftUI

/// Vibrant jewel gradient palette for built-in commands, Settings modules, and Store
/// extensions. Kept inside `Design/` so every colour, gradient stop, and gloss rim stays token-gated.
public enum FlashIconTone: CaseIterable, Hashable, Sendable {
    case coral
    case indigo
    case emerald
    case amber
    case violet
    case sky
    case azure
    case rose
    case teal
    case gold
    case slate
    case magenta

    /// Top and bottom sRGB hex stops for the vertical gradient: balanced system-icon tones, a step
    /// below full saturation so a column of command tiles reads calm rather than candy-bright.
    var rgbStops: (top: UInt32, bottom: UInt32) {
        switch self {
        case .coral: return (0xF0716C, 0xC8444C)
        case .indigo: return (0x7382EE, 0x4A50BE)
        case .emerald: return (0x4DC598, 0x1E8C66)
        case .amber: return (0xF2AE52, 0xCB7230)
        case .violet: return (0xA675EC, 0x6D44C2)
        case .sky: return (0x5CBCEC, 0x237DBA)
        case .azure: return (0x5F9DEE, 0x3067C4)
        case .rose: return (0xEF7590, 0xC53F5E)
        case .teal: return (0x4CC9B8, 0x198A7E)
        case .gold: return (0xEFC052, 0xC5832A)
        case .slate: return (0x6F747F, 0x434750)
        case .magenta: return (0xE16BA6, 0xAF3672)
        }
    }

    /// Top-to-bottom `CGColor` gradient stops for AppKit `CAGradientLayer` tiles.
    public var cgGradientColors: [CGColor] {
        let stops = rgbStops
        return [
            FlashThemedColor.srgb(stops.top).cgColor,
            FlashThemedColor.srgb(stops.bottom).cgColor,
        ]
    }

    /// Top-to-bottom SwiftUI `LinearGradient` for Settings & Store squircle tiles.
    public var swiftUIGradient: LinearGradient {
        let stops = rgbStops
        return LinearGradient(
            colors: [
                FlashThemedColor.swiftUIColor(stops.top),
                FlashThemedColor.swiftUIColor(stops.bottom),
            ],
            startPoint: .top,
            endPoint: .bottom
        )
    }

    /// Subtle glossy specular rim colour for AppKit squircle tiles.
    public static let specularBorderCGColor: CGColor = FlashTokens.Color.Chrome.highlight.cgColor(
        dark: true, alpha: 0.24)

    /// Subtle hover/selection boosted specular rim colour for AppKit squircle tiles.
    public static let selectedSpecularBorderCGColor: CGColor = FlashTokens.Color.Chrome.highlight.cgColor(
        dark: true, alpha: 0.36)

    /// Pure crisp white glyph tint inside gradient squircles (AppKit).
    public static let glyphNSColor: NSColor = FlashTokens.Color.Chrome.highlight.nsColor(dark: true)

    /// Pure crisp white glyph tint inside gradient squircles (SwiftUI).
    public static let glyphSwiftUIColor: Color = FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true)

    /// Top-to-bottom glossy glass highlight stroke for SwiftUI squircle icons.
    public static var swiftUISpecularStroke: LinearGradient {
        LinearGradient(
            colors: [
                FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.34),
                FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06),
            ],
            startPoint: .top,
            endPoint: .bottom
        )
    }

    /// Subtle dark ambient drop shadow beneath SwiftUI squircle icons.
    public static let swiftUIShadowColor: Color = FlashTokens.Color.Chrome.shadow.swiftUIColor(
        dark: true, opacity: 0.32)

    /// Gradient start/end points for AppKit flipped `CAGradientLayer`s.
    public static let gradientStartPoint = CGPoint(x: 0.5, y: 0.0)
    public static let gradientEndPoint = CGPoint(x: 0.5, y: 1.0)

    /// Resolves the signature Flash jewel tone for any Launcher `ResultRow`.
    public static func forResultRow(_ row: ResultRow) -> FlashIconTone {
        let key = row.iconKey.lowercased()
        if let byKey = toneForIconKey(key) {
            return byKey
        }
        if row.kind == ResultRow.commandKind, let byTitle = toneForCommandTitle(row.title.lowercased()) {
            return byTitle
        }
        return toneForKind(row.kind)
    }

    /// Resolves the signature jewel tone for a Settings module page.
    public static func forSettingsPage(_ page: SettingsPage) -> FlashIconTone {
        switch page {
        case .general: return .slate
        case .account: return .indigo
        case .search: return .coral
        case .commands: return .violet
        case .timers: return .rose
        case .calendar: return .coral
        case .widgets: return .violet
        case .dictation: return .teal
        case .ai: return .magenta
        case .mcpHub: return .teal
        case .themeStudio: return .violet
        case .windowManagement: return .violet
        case .quicklinks: return .sky
        case .fallbacks: return .amber
        case .clipboard: return .indigo
        case .snippets: return .emerald
        case .files: return .azure
        case .integrations: return .teal
        case .plugins: return .magenta
        case .importExport: return .sky
        case .appActions: return .azure
        case .advanced: return .slate
        }
    }

    /// Resolves a rich brand-aligned jewel tone for a Plugin Store item.
    public static func forStoreItem(iconKey: String, itemID: String, title: String, isNotice: Bool) -> FlashIconTone {
        if isNotice { return .coral }
        let combined = "\(iconKey) \(itemID) \(title)".lowercased()
        if combined.contains("homebrew") || combined.contains("brew") { return .amber }
        if combined.contains("linear") { return .indigo }
        if combined.contains("github") { return .slate }
        if combined.contains("spotify") { return .emerald }
        if combined.contains("docker") { return .sky }
        if combined.contains("calendar") { return .coral }
        if combined.contains("project") { return .azure }
        if combined.contains("obsidian") { return .violet }
        if combined.contains("onepassword") || combined.contains("1password") || combined.contains("bitwarden") {
            return .indigo
        }
        if combined.contains("browser") || combined.contains("web-search") || combined.contains("web search") {
            return .sky
        }
        if combined.contains("text_in_images") || combined.contains("ocr") { return .teal }
        if combined.contains("contact") { return .azure }
        if combined.contains("reminder") || combined.contains("apple_notes") || combined.contains("notion") {
            return .amber
        }
        if combined.contains("color") || combined.contains("palette") { return .rose }
        if combined.contains("translate") { return .azure }
        if combined.contains("pdf") { return .coral }
        if combined.contains("speed") { return .sky }
        if combined.contains("symbol") { return .violet }
        if combined.contains("publish") { return .magenta }

        let rotating: [FlashIconTone] = [.indigo, .coral, .emerald, .amber, .violet, .sky, .rose, .teal]
        let hash = itemID.unicodeScalars.reduce(0) { ($0 &* 31) &+ Int($1.value) }
        return rotating[abs(hash) % rotating.count]
    }

    private static func toneForIconKey(_ key: String) -> FlashIconTone? {
        guard !key.isEmpty else { return nil }
        if key.hasPrefix("clipboard.") { return .indigo }
        if key.hasPrefix("calendar.") { return .coral }
        if key.hasPrefix("store.") || key.hasPrefix("storeicon:") || key.hasPrefix("plugin") { return .magenta }
        if key == "flash.settings" { return .slate }
        if key == "flash.whats_new" { return .magenta }
        if key == "flash.update_ready" { return .emerald }
        if key == "flash.reload_apps" { return .sky }
        if key == "flash.quit" { return .rose }
        if key.hasPrefix("capture.") || key.hasPrefix("screenshots.") { return .coral }
        if key.hasPrefix("files.") || key.hasPrefix("projects.") { return .azure }
        if key.hasPrefix("obsidian.") { return .violet }
        if key.hasPrefix("browsers.") || key.hasPrefix("browser.") || key.hasPrefix("web.") { return .sky }
        if key.hasPrefix("timers.") || key.hasPrefix("tool.floating_timer") { return .rose }
        if key.hasPrefix("notes.") || key.hasPrefix("app_notes.") { return .amber }
        if key.hasPrefix("tasks.") || key.hasPrefix("reminders.") { return .gold }
        if key.hasPrefix("dev.") || key.hasPrefix("devtools.") || key.hasPrefix("shell.") || key.hasPrefix("ssh.") {
            return .teal
        }
        if key.hasPrefix("packages.") { return .amber }
        if key.hasPrefix("security.") || key.hasPrefix("passwords.") || key.hasPrefix("otp.") { return .indigo }
        if key.hasPrefix("network.") || key.hasPrefix("net.") || key.hasPrefix("ip.") || key.hasPrefix("wifi.")
            || key.hasPrefix("bluetooth.")
        {
            return .sky
        }
        if key == "system.monitor" || key.hasPrefix("monitor.") || key == "tool.battery_health" { return .emerald }
        if key.hasPrefix("system.") || key.hasPrefix("processes.") { return .slate }
        if key.hasPrefix("navigation.") || key.hasPrefix("workspaces.") || key == "tool.snap_zones"
            || key == "tool.visual_switcher"
        {
            return .violet
        }
        if key.hasPrefix("media.") || key.hasPrefix("audio.") || key == "tool.screen_recorder" { return .rose }
        if key.hasPrefix("color.") || key == "tool.color_loupe" { return .rose }
        if key.hasPrefix("emoji.") { return .gold }
        if key.hasPrefix("contacts.") { return .azure }
        if key.hasPrefix("focus.") { return .violet }
        if key.hasPrefix("dictation.") { return .teal }
        if key.hasPrefix("ai.") { return .magenta }
        if key.hasPrefix("mcp.") { return .teal }
        if key.hasPrefix("sparks.") { return .amber }
        if key.hasPrefix("studio.") { return .violet }
        if key.hasPrefix("migrator.") { return .emerald }
        if key.hasPrefix("text.") { return .teal }
        if key.hasPrefix("tool.") { return .teal }
        return nil
    }

    private static func toneForCommandTitle(_ title: String) -> FlashIconTone? {
        if title.contains("clipboard") { return .indigo }
        if title.contains("store") || title.contains("extension") || title.contains("plugin") { return .magenta }
        if title.contains("calendar") || title.contains("schedule") { return .coral }
        if title.contains("snippet") { return .emerald }
        if title.contains("quicklink") { return .sky }
        if title.contains("window") || title.contains("snap") { return .violet }
        if title.contains("timer") || title.contains("pomodoro") { return .rose }
        if title.contains("calculator") || title.contains("homebrew") { return .amber }
        if title.contains("setting") || title.contains("preference") { return .slate }
        if title.contains("screenshot") || title.contains("capture") { return .coral }
        if title.contains("note") || title.contains("task") { return .amber }
        if title.contains("emoji") { return .gold }
        if title.contains("file") || title.contains("folder") { return .azure }
        return nil
    }

    private static func toneForKind(_ kind: UInt16) -> FlashIconTone {
        switch kind {
        case ResultRow.clipKind, ResultRow.passwordItemKind: return .indigo
        case ResultRow.pluginKind, ResultRow.pluginItemKind: return .magenta
        case ResultRow.calendarEventKind: return .coral
        case ResultRow.calcKind, ResultRow.packageKind, ResultRow.noteKind, ResultRow.appNoteKind,
            ResultRow.flashNoteKind:
            return .amber
        case ResultRow.snippetKind, ResultRow.systemStatKind, ResultRow.processKind: return .emerald
        case ResultRow.quicklinkKind, ResultRow.webPageKind, ResultRow.tabKind, ResultRow.ipAddressKind,
            ResultRow.speedResultKind, ResultRow.bluetoothDeviceKind, ResultRow.wifiNetworkKind:
            return .sky
        case ResultRow.fileKind, ResultRow.dirKind, ResultRow.fileSelectionKind, ResultRow.projectKind,
            ResultRow.contactKind:
            return .azure
        case ResultRow.windowKind, ResultRow.menuItemKind, ResultRow.appleShortcutKind, ResultRow.bangKind:
            return .violet
        case ResultRow.timerKind, ResultRow.screenshotKind, ResultRow.trackKind, ResultRow.audioDeviceKind:
            return .rose
        case ResultRow.emojiKind, ResultRow.bookmarkKind, ResultRow.reminderKind, ResultRow.flashTaskKind:
            return .gold
        case ResultRow.gitRepoKind, ResultRow.sshHostKind, ResultRow.devTesterKind, ResultRow.scriptKind,
            ResultRow.textActionKind, ResultRow.generatorKind:
            return .teal
        case ResultRow.settingsPaneKind: return .slate
        default: return .indigo
        }
    }
}

/// Reusable glossy gradient squircle icon for SwiftUI views (Settings sidebar,
/// Settings module header, Store cards & drawer).
public struct FlashSquircleIcon: View {
    public let systemName: String
    public let tone: FlashIconTone
    public let size: CGFloat
    public let cornerRadius: CGFloat

    public init(systemName: String, tone: FlashIconTone, size: CGFloat, cornerRadius: CGFloat) {
        self.systemName = systemName
        self.tone = tone
        self.size = size
        self.cornerRadius = cornerRadius
    }

    public var body: some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        ZStack {
            shape
                .fill(tone.swiftUIGradient)
                .overlay(
                    shape.strokeBorder(FlashIconTone.swiftUISpecularStroke, lineWidth: PageMetrics.dividerWidth)
                )
            Image(systemName: systemName)
                .font(.system(size: (size * 0.48).rounded(), weight: .semibold))
                .foregroundStyle(FlashIconTone.glyphSwiftUIColor)
        }
        .frame(width: size, height: size)
        .shadow(color: FlashIconTone.swiftUIShadowColor, radius: 3, y: 1)
    }
}

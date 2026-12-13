import AppKit
import Foundation

/// A page of the settings window, in sidebar order.
public enum SettingsPage: String, CaseIterable, Identifiable, Sendable {
    case general = "General"
    case account = "Account"
    case search = "Search"
    case commands = "Commands"
    case timers = "Timers"
    case calendar = "Calendar"
    case widgets = "Widgets"
    case dictation = "Dictation"
    case ai = "AI"
    case mcpHub = "MCP Hub"
    case browserExtension = "Browser Extension"
    case themeStudio = "Theme Studio"
    case windowManagement = "Window Management"
    case quicklinks = "Quicklinks"
    case fallbacks = "Fallbacks"
    case clipboard = "Clipboard"
    case snippets = "Snippets"
    case files = "Files"
    case integrations = "Integrations"
    case plugins = "Plugins"
    case importExport = "Import & Export"
    case appActions = "App Actions"
    case advanced = "Advanced"

    public var id: String { rawValue }

    /// Accessibility identifier suffix: lower case, each run of non-alphanumeric characters
    /// collapsed to a single `-`, trimmed at both ends.
    public var axName: String {
        var result = ""
        var inSeparator = false
        for scalar in rawValue.lowercased().unicodeScalars {
            if CharacterSet.alphanumerics.contains(scalar) {
                if inSeparator, !result.isEmpty { result.append("-") }
                inSeparator = false
                result.unicodeScalars.append(scalar)
            } else {
                inSeparator = true
            }
        }
        return result
    }

    public var symbol: String {
        switch self {
        case .general: return "gearshape"
        case .account: return "person.crop.circle"
        case .search: return "magnifyingglass"
        case .commands: return "command"
        case .timers: return "timer"
        case .calendar: return "calendar"
        case .widgets: return "square.grid.2x2"
        case .dictation: return "waveform"
        case .ai: return "sparkles"
        case .mcpHub: return "server.rack"
        case .browserExtension: return "puzzlepiece.extension"
        case .themeStudio: return "paintpalette"
        case .windowManagement: return "macwindow.on.rectangle"
        case .quicklinks: return "link"
        case .fallbacks: return "arrow.turn.down.right"
        case .clipboard: return "doc.on.clipboard"
        case .snippets: return "text.badge.plus"
        case .files: return "folder"
        case .integrations: return "puzzlepiece.extension"
        case .plugins: return "puzzlepiece"
        case .importExport: return "square.and.arrow.up.on.square"
        case .appActions: return "app.connected.to.app.below.fill"
        case .advanced: return "ellipsis"
        }
    }
}

/// A control whose own error line the window shows under it.
public enum SettingsControl: Hashable, Sendable {
    case launcherShortcut, loginItem, appearance, theme, accent, windowSize, emojiSkinTone,
        windowMode, suggestions, pins, hidden, history, navigationKeys
    case showOn, popToRoot, inputSourceMacOS
    case learning, decimalSeparator, calcHistory, remPx, clearCalcHistory, developerMode,
        passwordLength, passwordSymbols, quicklink, fallbacks, networkProxy
    case projectsEnabled, obsidianEnabled, browsersEnabled
    case hotkey(String)
    case alias(String)
}

/// Item key spelling shared by Settings; pinned against the core's `rowItemKey` in logic tests.
public enum ItemKey {
    public static func app(_ stableID: String) -> String { "apps:\(stableID)" }
    public static func quicklink(_ id: Int64) -> String { "quicklinks:\(id)" }

    public static func appID(from key: String) -> String? {
        key.suffix(afterPrefix: "apps:").map(String.init)
    }

    public static func quicklinkID(from key: String) -> Int64? {
        key.suffix(afterPrefix: "quicklinks:").flatMap { Int64($0) }
    }
}

struct SkinToneOption: Identifiable, Sendable {
    let value: String
    let title: String
    let sampleGlyph: String
    var id: String { value }

    static let all: [SkinToneOption] = [
        SkinToneOption(value: "default", title: "Default", sampleGlyph: "\u{1F44B}"),
        SkinToneOption(value: "light", title: "Light", sampleGlyph: "\u{1F44B}\u{1F3FB}"),
        SkinToneOption(value: "medium_light", title: "Medium Light", sampleGlyph: "\u{1F44B}\u{1F3FC}"),
        SkinToneOption(value: "medium", title: "Medium", sampleGlyph: "\u{1F44B}\u{1F3FD}"),
        SkinToneOption(value: "medium_dark", title: "Medium Dark", sampleGlyph: "\u{1F44B}\u{1F3FE}"),
        SkinToneOption(value: "dark", title: "Dark", sampleGlyph: "\u{1F44B}\u{1F3FF}"),
    ]
}

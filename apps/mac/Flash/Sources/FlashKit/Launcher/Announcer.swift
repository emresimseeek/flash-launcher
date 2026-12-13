import AppKit
import FlashCore

/// Icons and folder text for rows; the icon cache provides them.
@MainActor
public protocol RowDecorations: AnyObject {
    func icon(for row: ResultRow, appearance: NSAppearance) -> NSImage?
    /// The folder shown after an app's name ("/Applications"), or "".
    func folder(for row: ResultRow) -> String
}

/// Posts VoiceOver announcements; injected so a test can record them.
@MainActor
public protocol Announcer: AnyObject {
    func announce(_ text: String)
}

/// The real announcer. The header says the notification "should be posted for the application
/// element" and requires the announcement and priority keys.
@MainActor
public final class AccessibilityAnnouncer: Announcer {
    public init() {}

    public func announce(_ text: String) {
        NSAccessibility.post(
            element: NSApp as Any, notification: .announcementRequested,
            userInfo: [.announcement: text, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
    }
}

/// Why the panel hid; for the timing log and tests.
public enum HideReason: String, Sendable {
    case escape, command, toggle, resignKey, action, system

    /// Whether a hide for this reason may keep a root search open for Pop to Root.
    public var keepsRootSearch: Bool {
        switch self {
        case .escape, .command, .toggle, .resignKey: return true
        case .action, .system: return false
        }
    }
}

/// A settings page to open, with an item to select on it.
public enum SettingsTarget: Equatable, Sendable {
    case general
    case account
    case commands(itemKey: String?)
    case quicklinks(itemKey: String?)
    case files
    case calendar
    case integrations
    case appActions
    case plugins(id: String?, field: String?)
    case advanced
    case widgets
    case dictation
    case ai
    case mcpHub
    case browserExtension
    case themeStudio
    case importExport
}

/// The texts a file action shows in the panel.
public enum FileActionText {
    public static let blocked = "Needs Full Disk Access: allow it in Settings > Files"
    public static let notDownloaded = "This file is in the cloud and not downloaded"
    public static let gone = "That file is no longer there"
    public static let diskGone = "That disk is not connected"
    public static let couldNotOpen = "That file could not be opened"
}

/// `path` with the home folder shown as `~`; the core sends the full parent path.
public func shortenedHome(_ path: String, home: String) -> String {
    let trimmedHome = trimmedPath(home)
    if path == trimmedHome { return "~" }
    if path.hasPrefix(trimmedHome + "/") { return "~" + path.dropFirst(trimmedHome.count) }
    return path
}

extension ScreenFrames {
    @MainActor
    init(_ screen: NSScreen) {
        self.init(frame: screen.frame, visibleFrame: screen.visibleFrame)
    }
}

import Foundation

/// Where macOS keeps the settings Flash asks for, by OS version. Only versions whose Privacy & Security
/// pane was read on a real Mac name a pane; every other version gets the generic text and the plain
/// Privacy & Security pane, so no text of Flash's names a setting that may not exist.
public struct PaneNames: Equatable, Sendable {
    /// The name of the setting that lets Flash post and watch keys.
    public var accessibilityName: String
    /// Opens that setting, or the Privacy & Security pane when its anchor is not known.
    public var accessibilityURL: URL
    /// The name of the clipboard setting.
    public var pasteboardName: String
    public var pasteboardURL: URL
    /// The name of the setting that lets Flash list protected folders.
    public var fullDiskAccessName: String
    public var fullDiskAccessURL: URL
    /// The name of the setting that lets Flash send Apple events to other apps.
    public var automationName: String
    public var automationURL: URL
    /// The name of the setting that lets Flash capture screen content.
    public var screenRecordingName: String
    public var screenRecordingURL: URL
    /// The name of the setting that lets Flash read macOS Contacts.
    public var contactsName: String
    public var contactsURL: URL
    /// The name of the setting that lets Flash read and update macOS Reminders.
    public var remindersName: String
    public var remindersURL: URL
    /// False when the names above are the generic fallback.
    public var areNamesKnown: Bool

    static let plainPane = "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension"
    static let genericName = "Privacy & Security settings"

    /// The names for `version`. 27.0 to 27.2: read on 27.0.1 from the Privacy extension's own strings
    /// (27.1 and 27.2 assumed the same). 27.3 splits the setting in two and does not say which half
    /// covers event taps and posting, so it and every later or earlier version stay generic until
    /// that is read on a shipped release.
    public static func forVersion(_ version: OperatingSystemVersion) -> PaneNames {
        let plain = URL(string: plainPane) ?? URL(fileURLWithPath: "/System/Applications/System Settings.app")
        if version.majorVersion == 27, version.minorVersion < 3 {
            return PaneNames(
                accessibilityName: "Device Control and Data Access",
                accessibilityURL: URL(string: plainPane + "?Privacy_Accessibility") ?? plain,
                pasteboardName: "Paste from Other Apps",
                pasteboardURL: URL(string: plainPane + "?Privacy_Pasteboard") ?? plain,
                fullDiskAccessName: "Full Disk Access",
                fullDiskAccessURL: URL(string: plainPane + "?Privacy_AllFiles") ?? plain,
                automationName: "Automation",
                automationURL: URL(string: plainPane + "?Privacy_Automation") ?? plain,
                screenRecordingName: "Screen Recording",
                screenRecordingURL: URL(string: plainPane + "?Privacy_ScreenCapture") ?? plain,
                contactsName: "Contacts",
                contactsURL: URL(string: plainPane + "?Privacy_Contacts") ?? plain,
                remindersName: "Reminders",
                remindersURL: URL(string: plainPane + "?Privacy_Reminders") ?? plain,
                areNamesKnown: true)
        }
        return PaneNames(
            accessibilityName: genericName, accessibilityURL: plain, pasteboardName: genericName,
            pasteboardURL: plain, fullDiskAccessName: genericName, fullDiskAccessURL: plain,
            automationName: genericName, automationURL: plain,
            screenRecordingName: genericName, screenRecordingURL: plain,
            contactsName: genericName, contactsURL: plain,
            remindersName: genericName, remindersURL: plain,
            areNamesKnown: false)
    }

    /// What the welcome window and the Files page say to do in the Full Disk Access pane. 27.3 lets
    /// the user pick the app from a list instead of adding it with +, so its text drops that step.
    public var fullDiskAccessSteps: String {
        areNamesKnown
            ? "Switch Flash on in Full Disk Access. If Flash is not in the list, press + and choose Flash. macOS then offers Quit & Reopen: choose it, and Flash comes back here."
            : "Allow Flash in \(fullDiskAccessName). macOS then offers Quit & Reopen: choose it, and Flash comes back here."
    }

    public static var current: PaneNames { forVersion(ProcessInfo.processInfo.operatingSystemVersion) }
}

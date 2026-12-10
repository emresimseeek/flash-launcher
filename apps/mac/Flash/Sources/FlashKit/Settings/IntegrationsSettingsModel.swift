import FlashCore
import Foundation
import Observation

/// Terminal choices offered in Settings > Integrations.
public struct TerminalChoice: Identifiable, Equatable, Sendable {
    public let value: String
    public let label: String
    public var id: String { value }

    public static let macChoices: [TerminalChoice] = [
        TerminalChoice(value: "terminal", label: "Terminal"),
        TerminalChoice(value: "iterm", label: "iTerm2"),
        TerminalChoice(value: "ghostty", label: "Ghostty"),
        TerminalChoice(value: "warp", label: "Warp"),
    ]
}

/// One option in the clipboard auto-clear picker on Settings > Integrations.
public struct ClearAfterOption: Identifiable, Equatable, Sendable {
    public let label: String
    public let seconds: Int
    public var id: Int { seconds }

    public init(label: String, seconds: Int) {
        self.label = label
        self.seconds = seconds
    }
}

/// Model for Settings > Integrations (Shell, Terminals, Homebrew, 1Password, and Bitwarden).
@MainActor
@Observable
public final class IntegrationsSettingsModel {
    public static let defaultClearAfterSeconds = 90
    public static let defaultLockAfterMinutes = 15
    public static let lockAfterRange: ClosedRange<Int> = 1...480
    public static let clearAfterPresets: [ClearAfterOption] = [
        ClearAfterOption(label: "Never", seconds: 0),
        ClearAfterOption(label: "30 seconds", seconds: 30),
        ClearAfterOption(label: "90 seconds", seconds: 90),
        ClearAfterOption(label: "3 minutes", seconds: 180),
        ClearAfterOption(label: "10 minutes", seconds: 600),
    ]

    private var core: any CoreClient

    public var contactsEnabled = false
    public var contactsError: String?
    public var remindersEnabled = false
    public var remindersError: String?
    public var appNotesEnabled = false
    public var appNotesError: String?

    public var shellHistory: Bool = true
    public var preferredTerminal: String = "terminal"
    public var homebrewEnabled: Bool = false
    public var error: String?
    public var historyClearedNote: String?

    public var onePasswordEnabled = false
    public var onePasswordClearAfterSeconds = defaultClearAfterSeconds
    public var onePasswordError: String?

    public var bitwardenEnabled = false
    public var bitwardenClearAfterSeconds = defaultClearAfterSeconds
    public var bitwardenLockAfterMinutes = defaultLockAfterMinutes
    public var bitwardenError: String?

    public init(core: any CoreClient) {
        self.core = core
        reload()
    }

    public func detach() {
        core = UnavailableCore()
    }

    public func reload(section: String? = nil) {
        if section == nil || section == "contacts" {
            contactsEnabled = core.boolSetting("contacts.enabled") ?? false
        }
        if section == nil || section == "reminders" {
            remindersEnabled = core.boolSetting("reminders.enabled") ?? false
        }
        if section == nil || section == "app_notes" {
            appNotesEnabled = core.boolSetting("app_notes.enabled") ?? false
        }
        if section == nil || section == "shell" {
            shellHistory = core.boolSetting("shell.history") ?? true
        }
        if section == nil || section == "terminals" {
            preferredTerminal = core.stringSetting("terminals.preferred") ?? "terminal"
        }
        if section == nil || section == "packages" {
            homebrewEnabled = core.boolSetting("packages.enabled") ?? false
        }
        if section == nil || section == "onepassword" {
            onePasswordEnabled = core.boolSetting("onepassword.enabled") ?? false
            onePasswordClearAfterSeconds = core.intSetting("onepassword.clear_after_s") ?? Self.defaultClearAfterSeconds
        }
        if section == nil || section == "bitwarden" {
            bitwardenEnabled = core.boolSetting("bitwarden.enabled") ?? false
            bitwardenClearAfterSeconds = core.intSetting("bitwarden.clear_after_s") ?? Self.defaultClearAfterSeconds
            bitwardenLockAfterMinutes = core.intSetting("bitwarden.lock_after_min") ?? Self.defaultLockAfterMinutes
        }
    }

    public func setContactsEnabled(_ enabled: Bool) {
        contactsError = nil
        do {
            try core.setSetting("contacts.enabled", TomlList.encodeBool(enabled))
            contactsEnabled = enabled
        } catch let err {
            contactsError = err.message
        }
    }

    public func setRemindersEnabled(_ enabled: Bool) {
        remindersError = nil
        do {
            try core.setSetting("reminders.enabled", TomlList.encodeBool(enabled))
            remindersEnabled = enabled
        } catch let err {
            remindersError = err.message
        }
    }

    public func setAppNotesEnabled(_ enabled: Bool) {
        appNotesError = nil
        do {
            try core.setSetting("app_notes.enabled", TomlList.encodeBool(enabled))
            appNotesEnabled = enabled
        } catch let err {
            appNotesError = err.message
        }
    }

    public func setShellHistory(_ enabled: Bool) {
        error = nil
        do {
            try core.setSetting("shell.history", TomlList.encodeBool(enabled))
            shellHistory = enabled
        } catch let err {
            error = err.message
        }
    }

    public func clearShellHistory() {
        error = nil
        historyClearedNote = nil
        do {
            try core.clearShellHistory()
            historyClearedNote = "Shell history cleared."
        } catch let err {
            error = err.message
        }
    }

    public func setPreferredTerminal(_ value: String) {
        error = nil
        do {
            try core.setSetting("terminals.preferred", TomlList.encodeString(value))
            preferredTerminal = value
        } catch let err {
            error = err.message
        }
    }

    public func setHomebrewEnabled(_ enabled: Bool) {
        error = nil
        do {
            try core.setSetting("packages.enabled", TomlList.encodeBool(enabled))
            homebrewEnabled = enabled
        } catch let err {
            error = err.message
        }
    }

    public func setOnePasswordEnabled(_ enabled: Bool) {
        onePasswordError = nil
        do {
            try core.setSetting("onepassword.enabled", TomlList.encodeBool(enabled))
            onePasswordEnabled = enabled
        } catch let err {
            onePasswordError = err.message
        }
    }

    public func setOnePasswordClearAfterSeconds(_ seconds: Int) {
        onePasswordError = nil
        do {
            try core.setSetting("onepassword.clear_after_s", String(seconds))
            onePasswordClearAfterSeconds = seconds
        } catch let err {
            onePasswordError = err.message
        }
    }

    public func setBitwardenEnabled(_ enabled: Bool) {
        bitwardenError = nil
        do {
            try core.setSetting("bitwarden.enabled", TomlList.encodeBool(enabled))
            bitwardenEnabled = enabled
        } catch let err {
            bitwardenError = err.message
        }
    }

    public func setBitwardenClearAfterSeconds(_ seconds: Int) {
        bitwardenError = nil
        do {
            try core.setSetting("bitwarden.clear_after_s", String(seconds))
            bitwardenClearAfterSeconds = seconds
        } catch let err {
            bitwardenError = err.message
        }
    }

    public func setBitwardenLockAfterMinutes(_ minutes: Int) {
        let clamped = min(max(minutes, Self.lockAfterRange.lowerBound), Self.lockAfterRange.upperBound)
        bitwardenError = nil
        do {
            try core.setSetting("bitwarden.lock_after_min", String(clamped))
            bitwardenLockAfterMinutes = clamped
        } catch let err {
            bitwardenError = err.message
        }
    }

    /// Preset options plus a custom entry if config.toml holds a valid non-preset value.
    public static func clearAfterOptions(current: Int) -> [ClearAfterOption] {
        if clearAfterPresets.contains(where: { $0.seconds == current }) {
            return clearAfterPresets
        }
        return clearAfterPresets + [ClearAfterOption(label: "\(current) seconds", seconds: current)]
    }
}

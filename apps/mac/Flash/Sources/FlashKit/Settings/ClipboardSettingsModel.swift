import FlashCore
import Foundation
import Observation

/// One app whose copies are never recorded.
public struct IgnoredApp: Equatable, Identifiable, Sendable {
    public var id: String { bundleID }
    public let bundleID: String
    /// The app's name, or nil when it is not installed (the id is shown alone).
    public let name: String?
}

/// Where a Clipboard page error is shown: `.general` is the ignored-apps card, which also
/// carries the older toggles' errors.
public enum ClipboardSettingsArea: Equatable, Sendable {
    case general, history, encryption, appTags
}

/// One `clipboard_history.app_tags` rule: copies from `bundleID` (or an app whose id ends in
/// `.bundleID`) get `tags`, a comma-separated list.
public struct AppTagRule: Equatable, Identifiable, Sendable {
    public var id: String { bundleID }
    public let bundleID: String
    public let tags: String
}

/// The Clipboard page: the history state, retention, encryption, auto-tags, Clear, and the
/// ignored apps.
@MainActor
@Observable
public final class ClipboardSettingsModel {
    public static let markerNote = "Copies marked as passwords or temporary by other apps are never recorded."
    public static let clearQuestion = "Delete all unpinned clips? This cannot be undone."
    public static let clearPinnedNote = "Pinned clips stay."
    public static let copyFallbackNote =
        "Copy the selection when an app does not share it. The copy may appear in other clipboard histories, such as Spotlight's, and on your other Apple devices through Universal Clipboard."
    public static let textInImagesNote = "More in the Store"
    /// The bridge refuses longer ids.
    public static let maxIDBytes = CoreLimits.clipMaxIdBytes
    /// The retention windows the core accepts, with their labels; 0 keeps everything.
    public static let retentionChoices: [(days: Int, label: String)] = [
        (1, "1 Day"), (7, "7 Days"), (30, "30 Days"), (90, "90 Days"), (180, "6 Months"), (365, "1 Year"),
        (0, "Unlimited"),
    ]
    public static let defaultRetentionDays = 90
    public static let encryptNote =
        "Clip text, metadata, and saved files are encrypted with a key kept in the macOS Keychain. Turning this on or off rewrites the whole history."

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let appName: @MainActor (String) -> String?
    @ObservationIgnored public var onOpenPasteboardPane: (@MainActor () -> Void)?
    /// Picks an app bundle and returns its bundle id; nil when the user cancelled.
    @ObservationIgnored public var pickApp: (@MainActor () -> String?)?
    /// Clear removed clips: copies of the latest clip kept elsewhere follow.
    @ObservationIgnored public var onClipHistoryRemoved: (@MainActor (ClipHistoryRemoval) -> Void)?

    public var ignored: [IgnoredApp] = []
    public var state: PasteboardAccessState = .recording
    public var isAskingToClear = false
    public var clearedText: String?
    public var copyFallback = false
    public var textInImages = false
    public var retentionDays = ClipboardSettingsModel.defaultRetentionDays
    public var encryptAtRest = false
    public var appTagRules: [AppTagRule] = []
    public var appTagBundleInput = ""
    public var appTagTagsInput = ""
    public var error: String?
    /// The card whose control produced `error`, so the message shows next to that control only.
    public var errorArea: ClipboardSettingsArea = .general

    public init(core: CoreClient, appName: @escaping @MainActor (String) -> String? = { _ in nil }) {
        self.core = core
        self.appName = appName
        reload()
    }

    public func detach() { core = UnavailableCore() }

    /// `[clipboard]`, `[clipboard_history]` or `[text]` changed (a write here or a hand edit): read
    /// them again.
    public func reload() {
        let fragment = (try? core.setting("clipboard.ignored_apps")) ?? "[]"
        ignored = (TomlList.decode(fragment) ?? []).map { IgnoredApp(bundleID: $0, name: appName($0)) }
        let fallbackRaw = (try? core.setting("text.copy_fallback")) ?? "false"
        copyFallback = fallbackRaw.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
        let ocrRaw = (try? core.setting("text_in_images.enabled")) ?? "false"
        textInImages = ocrRaw.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
        retentionDays = core.intSetting("clipboard_history.retention_days") ?? Self.defaultRetentionDays
        encryptAtRest = core.boolSetting("clipboard_history.encrypt_at_rest") ?? false
        appTagRules = core.stringMapSetting("clipboard_history.app_tags")
            .map { AppTagRule(bundleID: $0.key, tags: $0.value) }
            .sorted { $0.bundleID.localizedCaseInsensitiveCompare($1.bundleID) == .orderedAscending }
    }

    public func setTextInImages(_ enabled: Bool) {
        do {
            try core.setSetting("text_in_images.enabled", enabled ? "true" : "false")
            textInImages = enabled
            error = nil
        } catch {
            fail(error.message)
        }
    }

    public func setCopyFallback(_ enabled: Bool) {
        do {
            try core.setSetting("text.copy_fallback", enabled ? "true" : "false")
            copyFallback = enabled
            error = nil
        } catch {
            fail(error.message)
        }
    }

    private func fail(_ message: String, in area: ClipboardSettingsArea = .general) {
        error = message
        errorArea = area
    }

    // MARK: History retention, encryption and auto-tags (`[clipboard_history]`)

    public func setRetentionDays(_ days: Int) {
        guard days != retentionDays else { return }
        guard Self.retentionChoices.contains(where: { $0.days == days }) else {
            fail("Choose one of the listed retention periods", in: .history)
            return
        }
        if writeHistory("clipboard_history.retention_days", String(days), area: .history) { retentionDays = days }
    }

    /// The write fails (and the toggle stays) only when the core refuses the value; the re-encryption
    /// runs in the core's settings hook after the write, and a Keychain failure there is logged by
    /// the core, not returned here.
    public func setEncryptAtRest(_ enabled: Bool) {
        guard enabled != encryptAtRest else { return }
        if writeHistory("clipboard_history.encrypt_at_rest", TomlList.encodeBool(enabled), area: .encryption) {
            encryptAtRest = enabled
        }
    }

    /// Adds or replaces the rule for the typed bundle id; the inputs clear once it is saved.
    public func addAppTagRule() {
        let id = appTagBundleInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty, id.utf8.count <= Self.maxIDBytes else {
            fail("Enter an app bundle id", in: .appTags)
            return
        }
        let tags = Self.normalizedTags(appTagTagsInput)
        guard !tags.isEmpty else {
            fail("Enter at least one tag", in: .appTags)
            return
        }
        var map = appTagMap
        // A rule typed with other casing replaces the old one instead of shadowing it.
        for key in map.keys where key.caseInsensitiveCompare(id) == .orderedSame { map[key] = nil }
        map[id] = tags
        if writeAppTags(map) {
            appTagBundleInput = ""
            appTagTagsInput = ""
        }
    }

    /// Fills the bundle field from the app picker.
    public func pickAppForTags() {
        guard let id = pickApp?() else { return }
        appTagBundleInput = id
    }

    public func removeAppTagRule(_ bundleID: String) {
        var map = appTagMap
        map[bundleID] = nil
        _ = writeAppTags(map)
    }

    /// `"code,  dev,,Code"` -> `"code, dev"`: trimmed, empty parts dropped, case-insensitive
    /// duplicates removed, as the core matches tags.
    public static func normalizedTags(_ raw: String) -> String {
        var out: [String] = []
        for part in raw.split(separator: ",") {
            let tag = part.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !tag.isEmpty, !out.contains(where: { $0.caseInsensitiveCompare(tag) == .orderedSame }) else {
                continue
            }
            out.append(tag)
        }
        return out.joined(separator: ", ")
    }

    private var appTagMap: [String: String] {
        Dictionary(appTagRules.map { ($0.bundleID, $0.tags) }, uniquingKeysWith: { first, _ in first })
    }

    private func writeAppTags(_ map: [String: String]) -> Bool {
        guard writeHistory("clipboard_history.app_tags", TomlMap.encode(map), area: .appTags) else { return false }
        reload()
        return true
    }

    private func writeHistory(_ key: String, _ fragment: String, area: ClipboardSettingsArea) -> Bool {
        do {
            try core.setSetting(key, fragment)
            error = nil
            return true
        } catch {
            fail(error.message, in: area)
            return false
        }
    }

    /// The right side of the status row.
    public var statusText: String {
        switch state {
        case .recording: return "On"
        case .countsOnly: return "Paused: macOS asks before Flash may read the clipboard"
        case .stopped: return "Off: Flash may not read the clipboard"
        case .relaunchNeeded: return StatusText.clipboardRelaunch
        case .watchersOff: return "Off: --watchers off"
        }
    }

    /// Whether the row offers the pane and the "quit and reopen" line.
    public var offersPane: Bool { state.offersPane }

    public func add(_ bundleID: String) {
        let id = bundleID.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty, id.utf8.count <= Self.maxIDBytes else {
            fail("That app has no usable bundle id")
            return
        }
        guard !ignored.contains(where: { $0.bundleID.lowercased() == id.lowercased() }) else { return }
        write(ignored.map(\.bundleID) + [id])
    }

    public func addFromPicker() {
        guard let id = pickApp?() else { return }
        add(id)
    }

    public func remove(_ bundleID: String) {
        write(ignored.map(\.bundleID).filter { $0 != bundleID })
    }

    private func write(_ ids: [String]) {
        do {
            try core.setSetting("clipboard.ignored_apps", TomlList.encode(ids))
            error = nil
            reload()
        } catch {
            fail(error.message)
        }
    }

    public func confirmClear() {
        isAskingToClear = false
        do {
            let removed = try core.clearClips(.unpinned)
            clearedText = removed == 1 ? "Deleted 1 clip" : "Deleted \(removed) clips"
            // A Clear that removed nothing (no clips, or pinned ones only) leaves the latest clip in history.
            if removed > 0 {
                onClipHistoryRemoved?(.many)
            }
        } catch {
            fail(error.message)
        }
    }
}

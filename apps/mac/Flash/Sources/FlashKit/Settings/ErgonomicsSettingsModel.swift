import FlashCore
import Foundation
import Observation

/// One per-app paste override row.
public struct PasteShortcutRule: Equatable, Identifiable, Sendable {
    public var bundleID: String
    public var mode: AppPasteMode
    public var id: String { bundleID }
}

/// Settings state for the v0.1.4 ergonomics: `[hyperkey]`, `[auto_quit]`, `[quicklinks]`,
/// `[paste]` and `launcher.escape_behavior`. Every write goes through the core, which validates it;
/// a refused write keeps the old value and shows the core's message.
@MainActor
@Observable
public final class ErgonomicsSettingsModel {
    public static let idleChoices = [5, 15, 30, 60, 120]

    @ObservationIgnored private var core: CoreClient

    public var hyperEnabled = false
    public var hyperTapAction: HyperTapAction = .escape
    public var hyperIncludeShift = true
    public var hyperDiagnostics = HyperKeyDiagnostics()
    @ObservationIgnored public var onRestartHyperKey: (@MainActor () -> Void)?

    public var autoQuitEnabled = false
    public var autoQuitMinutes = AutoQuitSettings.defaultIdleMinutes
    public var excludedApps: [String] = []
    public var excludedInput = ""

    public var faviconProvider: FaviconProvider = .off
    public var passSelectedText = true

    public var escapeCloses = false

    public var pasteRules: [PasteShortcutRule] = []
    public var pasteBundleInput = ""
    public var pasteModeInput: AppPasteMode = .cmdShiftV

    public var errorText: String?

    public init(core: CoreClient) {
        self.core = core
        reloadAll()
    }

    public func detach() {
        core = UnavailableCore()
        onRestartHyperKey = nil
    }

    public func reloadAll() {
        for section in ["hyperkey", "auto_quit", "quicklinks", "paste", "launcher"] {
            reload(section: section)
        }
    }

    public func reload(section: String) {
        switch section {
        case "hyperkey":
            let settings = HyperKeySettings(core: core)
            hyperEnabled = settings.isEnabled
            hyperTapAction = settings.tapAction
            hyperIncludeShift = settings.includeShift
        case "auto_quit":
            let settings = AutoQuitSettings(core: core)
            autoQuitEnabled = settings.isEnabled
            autoQuitMinutes = settings.idleMinutes
            excludedApps = settings.excludedApps.sorted()
        case "quicklinks":
            faviconProvider = FaviconProvider(setting: core.stringSetting("quicklinks.favicon_provider"))
            passSelectedText = core.boolSetting("quicklinks.pass_selected_text") ?? true
        case "paste":
            pasteRules = core.stringMapSetting("paste.app_shortcuts")
                .map { PasteShortcutRule(bundleID: $0.key, mode: AppPasteMode(rawValue: $0.value) ?? .cmdV) }
                .sorted { $0.bundleID < $1.bundleID }
        case "launcher":
            escapeCloses = core.stringSetting("launcher.escape_behavior") == "close"
        default:
            break
        }
    }

    // MARK: Hyper key

    public func setHyperEnabled(_ on: Bool) {
        if write("hyperkey.enabled", TomlList.encodeBool(on)) { hyperEnabled = on }
    }

    public func setHyperTapAction(_ action: HyperTapAction) {
        if write("hyperkey.tap_action", TomlList.encodeString(action.rawValue)) { hyperTapAction = action }
    }

    public func setHyperIncludeShift(_ on: Bool) {
        if write("hyperkey.include_shift", TomlList.encodeBool(on)) { hyperIncludeShift = on }
    }

    /// The Hyper modifier mask while the key is on, for the ✦ keycaps; observable, so a toggle on
    /// the Shortcuts tab redraws them at once.
    public var hyperCarbonMask: UInt32? {
        hyperEnabled ? HyperModifiers.carbonMask(includeShift: hyperIncludeShift) : nil
    }

    public func restartHyperKey() {
        onRestartHyperKey?()
    }

    // MARK: Auto-Quit

    public func setAutoQuitEnabled(_ on: Bool) {
        if write("auto_quit.enabled", TomlList.encodeBool(on)) { autoQuitEnabled = on }
    }

    public func setAutoQuitMinutes(_ minutes: Int) {
        if write("auto_quit.idle_minutes", String(minutes)) { autoQuitMinutes = minutes }
    }

    /// Adds the typed bundle id to the excluded list; blank or duplicate input is ignored.
    public func addExcludedApp() {
        let id = excludedInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty, !excludedApps.contains(id) else { return }
        let next = (excludedApps + [id]).sorted()
        if write("auto_quit.excluded_apps", TomlList.encode(next)) {
            excludedApps = next
            excludedInput = ""
        }
    }

    public func removeExcludedApp(_ id: String) {
        let next = excludedApps.filter { $0 != id }
        if write("auto_quit.excluded_apps", TomlList.encode(next)) { excludedApps = next }
    }

    // MARK: Quicklinks

    public func setFaviconProvider(_ provider: FaviconProvider) {
        if write("quicklinks.favicon_provider", TomlList.encodeString(provider.rawValue)) {
            faviconProvider = provider
        }
    }

    public func setPassSelectedText(_ on: Bool) {
        if write("quicklinks.pass_selected_text", TomlList.encodeBool(on)) { passSelectedText = on }
    }

    // MARK: Launcher

    public func setEscapeCloses(_ close: Bool) {
        if write("launcher.escape_behavior", TomlList.encodeString(close ? "close" : "back")) { escapeCloses = close }
    }

    // MARK: Per-app paste

    public func addPasteRule() {
        let id = pasteBundleInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty else { return }
        var map = Dictionary(uniqueKeysWithValues: pasteRules.map { ($0.bundleID, $0.mode.rawValue) })
        map[id] = pasteModeInput.rawValue
        if writePasteRules(map) { pasteBundleInput = "" }
    }

    public func removePasteRule(_ bundleID: String) {
        var map = Dictionary(uniqueKeysWithValues: pasteRules.map { ($0.bundleID, $0.mode.rawValue) })
        map[bundleID] = nil
        _ = writePasteRules(map)
    }

    private func writePasteRules(_ map: [String: String]) -> Bool {
        guard write("paste.app_shortcuts", TomlMap.encode(map)) else { return false }
        reload(section: "paste")
        return true
    }

    private func write(_ key: String, _ fragment: String) -> Bool {
        do {
            try core.setSetting(key, fragment)
            errorText = nil
            return true
        } catch {
            errorText = error.message
            return false
        }
    }
}

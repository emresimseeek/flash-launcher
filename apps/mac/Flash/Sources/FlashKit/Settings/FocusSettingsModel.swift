import FlashCore
import Foundation
import Observation

/// The live session buttons on the Focus page; the app wires them to `FocusController` so paired
/// tools and app restore run the same way as from the menu bar.
@MainActor
public struct FocusSessionHooks {
    public var start: @MainActor (_ categoryID: String?, _ minutes: Int?) -> Void
    public var pauseOrResume: @MainActor () -> Void
    public var snooze: @MainActor (_ minutes: Int) -> Void
    public var complete: @MainActor () -> Void

    public init(
        start: @escaping @MainActor (String?, Int?) -> Void, pauseOrResume: @escaping @MainActor () -> Void,
        snooze: @escaping @MainActor (Int) -> Void, complete: @escaping @MainActor () -> Void
    ) {
        self.start = start
        self.pauseOrResume = pauseOrResume
        self.snooze = snooze
        self.complete = complete
    }
}

/// Settings > Focus: `[focus]` defaults, the reusable categories, and the running session.
@MainActor
@Observable
public final class FocusSettingsModel {
    public static let durationChoices = [15, 25, 45, 60, 90, 120]

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored public var hooks: FocusSessionHooks?

    public var session: FocusSessionState = .idle
    public var categories: [FocusCategory] = []
    public var defaultDuration = 25
    public var defaultMode: FocusBlockMode = .block
    public var snoozePolicy: FocusSnoozePolicy = .fiveMinutes
    public var restoreApps = true
    public var showCountdown = true
    public var pairDimmer = false
    public var pairAmbient = false
    public var pairPomodoro = false
    /// The category picked for Start.
    public var selectedCategoryID: String?
    /// The category open in the editor; a new one has an empty id until the core names it.
    public var editing: FocusCategory?
    public var appInput = ""
    public var urlInput = ""
    public var errorText: String?
    public var noticeText: String?

    public init(core: CoreClient) {
        self.core = core
        reload()
    }

    public func detach() {
        core = UnavailableCore()
        hooks = nil
    }

    public func reload() {
        defaultDuration = core.intSetting("focus.default_duration_min") ?? 25
        defaultMode = FocusBlockMode(rawValue: core.stringSetting("focus.default_mode") ?? "") ?? .block
        snoozePolicy = FocusSnoozePolicy(rawValue: core.stringSetting("focus.snooze_policy") ?? "") ?? .fiveMinutes
        restoreApps = core.boolSetting("focus.restore_terminated_apps") ?? true
        showCountdown = core.boolSetting("focus.show_menubar_countdown") ?? true
        pairDimmer = core.boolSetting("focus.pair_focus_dimmer") ?? false
        pairAmbient = core.boolSetting("focus.pair_ambient_noise") ?? false
        pairPomodoro = core.boolSetting("focus.pair_pomodoro") ?? false
        if let json = try? core.focusStateJSON(), let state = FocusJSON.decode(FocusSessionState.self, json) {
            session = state
        }
        if let json = try? core.focusCommandJSON(FocusJSON.command("categories_list")),
            let list = FocusJSON.decode([FocusCategory].self, json)
        {
            categories = list
        }
        if selectedCategoryID == nil || !categories.contains(where: { $0.id == selectedCategoryID }) {
            selectedCategoryID = categories.first?.id
        }
    }

    // MARK: Defaults

    public func setDefaultDuration(_ minutes: Int) {
        if write("focus.default_duration_min", String(minutes)) { defaultDuration = minutes }
    }

    public func setDefaultMode(_ mode: FocusBlockMode) {
        if write("focus.default_mode", TomlList.encodeString(mode.rawValue)) { defaultMode = mode }
    }

    public func setSnoozePolicy(_ policy: FocusSnoozePolicy) {
        if write("focus.snooze_policy", TomlList.encodeString(policy.rawValue)) { snoozePolicy = policy }
    }

    public func setRestoreApps(_ on: Bool) {
        if write("focus.restore_terminated_apps", TomlList.encodeBool(on)) { restoreApps = on }
    }

    public func setShowCountdown(_ on: Bool) {
        if write("focus.show_menubar_countdown", TomlList.encodeBool(on)) { showCountdown = on }
    }

    public func setPairDimmer(_ on: Bool) {
        if write("focus.pair_focus_dimmer", TomlList.encodeBool(on)) { pairDimmer = on }
    }

    public func setPairAmbient(_ on: Bool) {
        if write("focus.pair_ambient_noise", TomlList.encodeBool(on)) { pairAmbient = on }
    }

    public func setPairPomodoro(_ on: Bool) {
        if write("focus.pair_pomodoro", TomlList.encodeBool(on)) { pairPomodoro = on }
    }

    // MARK: Session

    public func startSession() {
        if let hooks {
            hooks.start(selectedCategoryID, defaultDuration)
        } else {
            var fields: [String: Any] = ["duration_min": defaultDuration]
            if let selectedCategoryID { fields["category_id"] = selectedCategoryID }
            command(FocusJSON.command("start", fields))
        }
        reload()
    }

    public func pauseOrResume() {
        if let hooks {
            hooks.pauseOrResume()
        } else {
            command(FocusJSON.command(session.status == .active ? "pause" : "resume"))
        }
        reload()
    }

    public func snooze(minutes: Int) {
        if let hooks {
            hooks.snooze(minutes)
        } else {
            command(FocusJSON.command("snooze", ["minutes": minutes]))
        }
        reload()
    }

    public func complete() {
        if let hooks {
            hooks.complete()
        } else {
            command(FocusJSON.command("complete"))
        }
        reload()
    }

    // MARK: Categories

    public func newCategory() {
        editing = FocusCategory(name: "", mode: defaultMode)
        appInput = ""
        urlInput = ""
    }

    public func edit(_ category: FocusCategory) {
        editing = category
        appInput = ""
        urlInput = ""
    }

    /// Adds the typed bundle id (or one the picker chose) to the open category.
    public func addApp(_ bundleID: String? = nil) {
        let id = (bundleID ?? appInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty, var draft = editing else { return }
        if !draft.apps.contains(where: { $0.caseInsensitiveCompare(id) == .orderedSame }) {
            draft.apps.append(id)
        }
        editing = draft
        appInput = ""
    }

    public func removeApp(_ id: String) {
        editing?.apps.removeAll { $0 == id }
    }

    public func addURL() {
        let url = urlInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !url.isEmpty, var draft = editing else { return }
        if !draft.urls.contains(url) { draft.urls.append(url) }
        editing = draft
        urlInput = ""
    }

    public func removeURL(_ url: String) {
        editing?.urls.removeAll { $0 == url }
    }

    public func saveEditing() {
        guard let draft = editing else { return }
        let json = FocusJSON.encode(["op": "category_save", "category": FocusJSON.categoryObject(draft)])
        guard command(json) != nil else { return }
        editing = nil
        reload()
    }

    public func cancelEditing() {
        editing = nil
    }

    public func delete(_ category: FocusCategory) {
        guard command(FocusJSON.command("category_delete", ["id": category.id])) != nil else { return }
        if editing?.id == category.id { editing = nil }
        reload()
    }

    /// The categories as the pretty JSON the core writes for sharing.
    public func exportJSON() -> String? {
        guard let reply = command(FocusJSON.command("categories_export")) else { return nil }
        return FocusJSON.string("json", in: reply)
    }

    /// Merges categories from an export (or a bare list); same ids are replaced.
    @discardableResult
    public func importJSON(_ json: String) -> Bool {
        guard command(FocusJSON.command("categories_import", ["json": json, "replace": false])) != nil else {
            return false
        }
        reload()
        noticeText = "Imported \(categories.count) categories"
        return true
    }

    // MARK: Core

    @discardableResult
    private func command(_ json: String) -> String? {
        do {
            let reply = try core.focusCommandJSON(json)
            errorText = nil
            return reply
        } catch {
            errorText = error.message
            return nil
        }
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

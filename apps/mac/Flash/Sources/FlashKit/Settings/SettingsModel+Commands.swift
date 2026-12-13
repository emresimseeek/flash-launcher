import FlashCore
import Foundation

extension SettingsModel {
    public func reloadFallbacks() {
        if isBatchReload {
            batchNeedsFallbacks = true
            return
        }
        fallbackEntries = (try? core.fallbackList()) ?? []
    }

    public var shownFallbacks: [FallbackEntry] { fallbackEntries.filter { !$0.hidden } }
    public var hiddenFallbacks: [FallbackEntry] { fallbackEntries.filter(\.hidden) }

    /// The drag in the Shown list: the entry at `source` (the list selects one at a time) to
    /// `destination`, the drag's insertion index in the list as it was. The core counts a move's
    /// place without the entry, so a drag downwards lands one lower than its insertion index.
    public func moveFallbacks(from source: IndexSet, to destination: Int) {
        guard source.count == 1, let from = source.first, shownFallbacks.indices.contains(from) else { return }
        let place = destination > from ? destination - 1 : destination
        editFallbacks(shownFallbacks[from].itemKey, .move(to: UInt32(max(place, 0))))
    }

    /// The keyboard and context-menu move of `key` (the page's selection, nil when none): one place
    /// up or down, then the new place is announced once the core took it.
    public func moveFallback(_ key: String?, up: Bool) {
        let keys = shownFallbacks.map(\.itemKey)
        guard let key, let index = keys.firstIndex(of: key) else { return }
        let target = up ? index - 1 : index + 1
        guard keys.indices.contains(target) else { return }
        let title = shownFallbacks[index].title
        editFallbacks(key, .move(to: UInt32(target)))
        if errors[.fallbacks] == nil {
            announcer?.announce("\(title), \(target + 1) of \(keys.count)")
        }
    }

    /// Remove: out of the shown entries and into the Removed list.
    public func removeFallback(_ key: String) {
        editFallbacks(key, .remove)
    }

    /// Add: back at its default place, where it can be dragged.
    public func addFallback(_ key: String) {
        editFallbacks(key, .add)
    }

    // The core holds the list rules (the shortest order, the cap, what Remove and Add change), so
    // both apps write the same lists for the same gesture.
    private func editFallbacks(_ key: String, _ edit: FallbackEdit) {
        write(.fallbacks) { () throws(FlashError) in try core.editFallback(key, edit) }
        reloadFallbacks()
    }

    public func reloadDangling() {
        guard let counts = try? core.danglingShortcuts() else { return }
        updateDangling(counts)
    }

    public func updateDangling(_ counts: DanglingShortcuts) {
        let total = Int(counts.aliases + counts.hotkeys)
        danglingText = total == 0 ? nil : "\(total) shortcuts point at items that are not installed"
    }

    /// The title of an item key from the command list, the app catalog or the quicklinks.
    public func title(of key: String) -> String? {
        if let command = commands.first(where: { $0.itemKey == key }) { return command.title }
        if let appID = ItemKey.appID(from: key) { return appTitle(appID) }
        if let id = ItemKey.quicklinkID(from: key) {
            return quicklinks.first { $0.id == id }?.name
        }
        if let pluginRest = key.suffix(afterPrefix: "plugins:") {
            let pluginId = String(pluginRest)
            if let match = cachedPluginList().first(where: { $0.id == pluginId }) {
                return match.name.isEmpty ? match.id : match.name
            }
            if let hash = pluginId.firstIndex(of: "#") {
                let folderId = String(pluginId[..<hash])
                if let entry = cachedPluginEntriesList(folderId).first(where: { $0.itemKey == key }) {
                    return entry.title
                }
            }
        }
        return nil
    }

    public func aliases(for key: String) -> [String] {
        ((try? core.aliases()) ?? []).filter { $0.itemKey == key }.map(\.alias)
    }

    public func hotkey(for key: String) -> String? {
        ((try? core.hotkeys()) ?? []).first { $0.itemKey == key }?.combo
    }

    public func pluginsChanged() {
        invalidatePluginTitleCache()
        plugins.reload()
        reloadCommands()
    }

    func reloadPins() {
        if isBatchReload {
            batchNeedsPins = true
            return
        }
        let keys = (try? core.pins()) ?? []
        let disabledKeys = Set(((try? core.disabledItems()) ?? []).map(\.itemKey))
        pins = keys.map { key in
            let title = self.title(of: key)
            return PinnedEntry(
                key: key, title: title ?? "Not installed", isMissing: title == nil,
                isDisabled: disabledKeys.contains(key))
        }
    }

    /// Re-reads the core's enabled command list and rebuilds the Settings > Commands table.
    public func reloadCommandList() {
        if isBatchReload {
            // `reloadAll` already read the command list once; the derived rows are
            // rebuilt once at the end of the batch.
            batchNeedsCommands = true
            return
        }
        commands = (try? core.commandList()) ?? commands
        reloadCommands()
        appActions?.refreshAll()
    }

    func reloadCommands() {
        if isBatchReload {
            batchNeedsCommands = true
            return
        }
        let aliases = (try? core.aliases()) ?? []
        let hotkeys = (try? core.hotkeys()) ?? []
        let problems = hotkeyProblems()
        var rows: [CommandsRow] = commands.map {
            CommandsRow(
                key: $0.itemKey, title: $0.title, symbol: CommandSymbols.symbol(forIconKey: $0.iconKey), aliases: [],
                hotkey: nil, problem: nil, isUnknown: false)
        }
        rows += quicklinks.map {
            CommandsRow(
                key: ItemKey.quicklink($0.id), title: $0.name, symbol: CommandSymbols.quicklinkSymbol, aliases: [],
                hotkey: nil, problem: nil, isUnknown: false)
        }
        var others = Set(aliases.map(\.itemKey)).union(hotkeys.map(\.itemKey))
        if let transientKey { others.insert(transientKey) }
        for key in others.sorted() where !rows.contains(where: { $0.key == key }) {
            let title = self.title(of: key)
            rows.append(
                CommandsRow(
                    key: key, title: title ?? key, symbol: nil, aliases: [], hotkey: nil, problem: nil,
                    isUnknown: title == nil))
        }
        for index in rows.indices {
            let key = rows[index].key
            rows[index].aliases = aliases.filter { $0.itemKey == key }.map(\.alias)
            rows[index].hotkey = hotkeys.first { $0.itemKey == key }?.combo
            rows[index].problem = problems[key]?.text
        }
        commandRows = rows
    }

    /// Moves a pin past its nearest neighbour that is still installed; nothing at an edge.
    public func movePin(_ key: String, up: Bool) {
        guard let index = pins.firstIndex(where: { $0.key == key }) else { return }
        let neighbours = up ? Array(pins[..<index].indices.reversed()) : Array(pins.indices.dropFirst(index + 1))
        guard let neighbour = neighbours.first(where: { !pins[$0].isMissing }) else { return }
        write(.pins) { () throws(FlashError) in try core.setPin(key, at: UInt32(neighbour)) }
        reloadPins()
        onHomeChanged?()
    }

    public func removePin(_ key: String) {
        write(.pins) { () throws(FlashError) in try core.removePin(key) }
        reloadPins()
        onHomeChanged?()
    }

    public func resetHidden() {
        write(.hidden) { () throws(FlashError) in try core.unhideAllSuggestions() }
        hasHidden = false
        onHomeChanged?()
    }

    /// After the question in the window: clearing what Flash learned is not one of the system
    /// commands that run without asking.
    public func clearHistory() {
        write(.history) { () throws(FlashError) in try core.clearLearnedHistory() }
        isAskingToClear = false
        onHomeChanged?()
    }

    public func addAlias(_ alias: String, for key: String) {
        write(.alias(key)) { () throws(FlashError) in try core.addAlias(alias, for: key) }
        reloadCommands()
    }

    public func removeAlias(_ alias: String, for key: String) {
        write(.alias(key)) { () throws(FlashError) in try core.removeAlias(alias) }
        reloadCommands()
    }
}

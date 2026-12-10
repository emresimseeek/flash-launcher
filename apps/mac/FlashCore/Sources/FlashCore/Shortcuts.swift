import CFlash

/// How many shortcuts in config.toml name items that do not exist now.
public struct DanglingShortcuts: Sendable, Equatable {
    /// Alias names, one per name in an item's list.
    public let aliases: UInt32
    /// Hotkey entries.
    public let hotkeys: UInt32

    public init(aliases: UInt32, hotkeys: UInt32) {
        self.aliases = aliases
        self.hotkeys = hotkeys
    }

    /// Copies the borrowed payload of `SHORTCUTS_DANGLING_CHANGED`.
    init(copying native: FlashShortcutsDangling) {
        self.init(aliases: native.aliases, hotkeys: native.hotkeys)
    }
}

/// Aliases and per-item hotkeys. Both live in config.toml under `[commands]`;
/// every change is followed by `.settingsChanged(section: "commands")`.
extension Core {
    /// Makes `alias` put the item `itemKey` (`plugin:stable-id`) first.
    public func addAlias(_ alias: String, for itemKey: String) throws(FlashError) {
        try twoStrings(itemKey, alias) { flash_alias_add(handle, $0, $1, $2, $3, $4) }
    }

    /// Removes an alias (compared folded); an unknown one throws `.notFound`.
    public func removeAlias(_ alias: String) throws(FlashError) {
        var alias = alias
        try alias.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_alias_remove(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Every alias as written, in folded order.
    public func aliases() throws(FlashError) -> [(alias: String, itemKey: String)] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_alias_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_ALIASES.rawValue, minimumRecordSize: MemoryLayout<FlashAliasRecord>.size
        ) { (list) throws(FlashError) in
            var out: [(alias: String, itemKey: String)] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashAliasRecord.self)
                out.append((alias: try list.text(raw.alias), itemKey: try list.text(raw.item_key)))
            }
            return out
        }
    }

    /// Binds `combo` (for example `cmd+shift+KeyS`) to the item `itemKey`; the app registers it.
    public func setHotkey(_ combo: String, for itemKey: String) throws(FlashError) {
        try twoStrings(itemKey, combo) { flash_hotkey_set(handle, $0, $1, $2, $3, $4) }
    }

    /// Removes the hotkey of `itemKey`; none throws `.notFound`.
    public func removeHotkey(for itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_hotkey_remove(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Every hotkey with its canonical combo, in item-key order. The launcher hotkey is not in it:
    /// read it with `setting("commands.launcher_hotkey")`.
    public func hotkeys() throws(FlashError) -> [(combo: String, itemKey: String)] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_hotkey_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_HOTKEYS.rawValue, minimumRecordSize: MemoryLayout<FlashHotkeyRecord>.size
        ) { (list) throws(FlashError) in
            var out: [(combo: String, itemKey: String)] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashHotkeyRecord.self)
                out.append((combo: try list.text(raw.combo), itemKey: try list.text(raw.item_key)))
            }
            return out
        }
    }

    /// The action for a pressed hotkey; the launcher combo and unknown combos throw `.notFound`.
    public func hotkeyFired(_ combo: String) throws(FlashError) -> FlashAction {
        var combo = combo
        var action = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try combo.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_hotkey_fired(handle, bytes.baseAddress, bytes.count, &action, $0) }
        }
        return try FlashAction(taking: action)
    }

    /// Counts the aliases and hotkeys whose item does not exist now. Ask when the settings UI
    /// opens and again on `.settingsChanged(section: "commands")`: apps arrive after start-up.
    public func danglingShortcuts() throws(FlashError) -> DanglingShortcuts {
        var aliases: UInt32 = 0
        var hotkeys: UInt32 = 0
        try check { flash_shortcuts_dangling(handle, &aliases, &hotkeys, $0) }
        return DanglingShortcuts(aliases: aliases, hotkeys: hotkeys)
    }

    func twoStrings<Status: BinaryInteger>(
        _ first: String, _ second: String,
        _ call: (
            UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int,
            UnsafeMutablePointer<UnsafeMutablePointer<CFlash.FlashError>?>
        ) -> Status
    ) throws(FlashError) {
        var first = first
        var second = second
        try first.withTypedUTF8 { (a) throws(FlashError) in
            try second.withTypedUTF8 { (b) throws(FlashError) in
                try check { call(a.baseAddress, a.count, b.baseAddress, b.count, $0) }
            }
        }
    }
}

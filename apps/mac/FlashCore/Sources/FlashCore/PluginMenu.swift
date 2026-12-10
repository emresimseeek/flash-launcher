import CFlash
import Foundation

/// Kind of one record in a plugin menu-bar menu; same numbers as `FlashPluginMenuItemKind`.
public enum PluginMenuItemKind: UInt32, Sendable, Equatable {
    /// Record 0 only: status title, tooltip, and optional template icon path.
    case head = 1
    /// Interactive or disabled menu item.
    case item = 2
    /// Non-interactive section header.
    case section = 3
    /// Visual separator line.
    case separator = 4
    /// Submenu item; its children follow with `depth == 1`.
    case submenu = 5
}

/// One record of a plugin menu-bar block returned by `Core.pluginMenu(plugin:)`.
public struct PluginMenuItem: Sendable, Equatable {
    public let kind: PluginMenuItemKind
    public let depth: UInt32
    public let isDisabled: Bool
    public let isChecked: Bool
    public let snapshot: UInt32
    public let title: String
    public let subtitle: String
    public let iconPath: String

    public init(
        kind: PluginMenuItemKind,
        depth: UInt32 = 0,
        isDisabled: Bool = false,
        isChecked: Bool = false,
        snapshot: UInt32 = 0,
        title: String = "",
        subtitle: String = "",
        iconPath: String = ""
    ) {
        self.kind = kind
        self.depth = depth
        self.isDisabled = isDisabled
        self.isChecked = isChecked
        self.snapshot = snapshot
        self.title = title
        self.subtitle = subtitle
        self.iconPath = iconPath
    }
}

/// Origin of a `.pluginAction` event.
public enum PluginActionOrigin: UInt32, Sendable, Equatable {
    case scope = 0
    case menu = 1
}

extension Core {
    /// Reads the current menu-bar block for `plugin` (empty when off or hidden).
    public func pluginMenu(plugin: String) throws(FlashError) -> [PluginMenuItem] {
        var id = plugin
        var block: UnsafeMutablePointer<FlashListHeader>?
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_menu(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_PLUGIN_MENU.rawValue,
            minimumRecordSize: MemoryLayout<FlashPluginMenuItemRecord>.size
        ) { (list) throws(FlashError) in
            var out: [PluginMenuItem] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashPluginMenuItemRecord.self)
                guard let kind = PluginMenuItemKind(rawValue: raw.kind) else { continue }
                out.append(
                    PluginMenuItem(
                        kind: kind,
                        depth: raw.depth,
                        isDisabled: raw.flags & UInt32(FLASH_PLUGIN_MENU_ITEM_FLAG_DISABLED) != 0,
                        isChecked: raw.flags & UInt32(FLASH_PLUGIN_MENU_ITEM_FLAG_CHECKED) != 0,
                        snapshot: raw.snapshot,
                        title: try list.text(raw.title),
                        subtitle: try list.text(raw.subtitle),
                        iconPath: try list.text(raw.icon_path)
                    )
                )
            }
            return out
        }
    }

    /// Activates record `index` of `plugin`'s menu `snapshot`.
    public func activatePluginMenuItem(
        plugin: String,
        snapshot: UInt32,
        index: UInt32
    ) throws(FlashError) -> FlashAction {
        var id = plugin
        var raw = CFlash.FlashAction(
            kind: FLASH_ACTION_KIND_NONE.rawValue, arg: FlashStr(ptr: nil, len: 0))
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_plugin_menu_activate(
                    handle, bytes.baseAddress, bytes.count, snapshot, index, &raw, $0)
            }
        }
        return try FlashAction(taking: raw)
    }

    /// Notes that the user opened `plugin`'s menu; triggers a background refresh at most once
    /// every 10 seconds. Never blocks.
    public func pluginMenuOpened(plugin: String) throws(FlashError) {
        var id = plugin
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_menu_opened(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Turns `plugin`'s menu-bar item on or off in `[plugins] menu_bar`. Never call on main.
    public func setPluginMenuEnabled(plugin: String, isEnabled: Bool) throws(FlashError) {
        var id = plugin
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_plugin_menu_set_enabled(
                    handle, bytes.baseAddress, bytes.count, isEnabled ? 1 : 0, $0)
            }
        }
    }

    /// Sets RAM-only invoke-time input for `plugin`. Never call on main for `.clipboardHistory`.
    public func setPluginInput(
        plugin: String,
        text: String,
        source: TextSource,
        flags: TextInputFlags = []
    ) throws(FlashError) {
        var id = plugin
        var txt = text
        try id.withTypedUTF8 { (idBytes) throws(FlashError) in
            try txt.withTypedUTF8 { (txtBytes) throws(FlashError) in
                try check {
                    flash_plugin_input_set(
                        handle,
                        idBytes.baseAddress,
                        idBytes.count,
                        txtBytes.baseAddress,
                        txtBytes.count,
                        source.rawValue,
                        flags.rawValue,
                        $0
                    )
                }
            }
        }
    }

    /// Grants or revokes `[plugins] input` for `plugin`. Never call on main.
    public func allowPluginInput(plugin: String, isAllowed: Bool) throws(FlashError) {
        var id = plugin
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_plugin_input_allow(
                    handle, bytes.baseAddress, bytes.count, isAllowed ? 1 : 0, $0)
            }
        }
    }

    /// Scaffolds, pins, approves, and marks a new dev plugin from `template` and `name`.
    /// Never call on main.
    public func createPlugin(template: String, name: String) throws(FlashError) -> FlashAction {
        var tmpl = template
        var nm = name
        var raw = CFlash.FlashAction(
            kind: FLASH_ACTION_KIND_NONE.rawValue, arg: FlashStr(ptr: nil, len: 0))
        try tmpl.withTypedUTF8 { (tmplBytes) throws(FlashError) in
            try nm.withTypedUTF8 { (nameBytes) throws(FlashError) in
                try check {
                    flash_plugin_create(
                        handle,
                        tmplBytes.baseAddress,
                        tmplBytes.count,
                        nameBytes.baseAddress,
                        nameBytes.count,
                        &raw,
                        $0
                    )
                }
            }
        }
        return try FlashAction(taking: raw)
    }
}

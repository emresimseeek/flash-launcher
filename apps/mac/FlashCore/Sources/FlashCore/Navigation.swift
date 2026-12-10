import CFlash
import Foundation

/// Flags describing an open window's state and supported actions (`FLASH_OPEN_WINDOW_FLAG_*`).
public struct OpenWindowFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let minimized = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_MINIMIZED))
    public static let appHidden = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_APP_HIDDEN))
    public static let canMinimize = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_CAN_MINIMIZE))
    public static let canClose = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_CAN_CLOSE))
    public static let canFullScreen = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_CAN_FULL_SCREEN))
    public static let canMaximize = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_CAN_MAXIMIZE))
    public static let canHideApp = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_CAN_HIDE_APP))
    public static let fullScreen = OpenWindowFlags(rawValue: UInt32(FLASH_OPEN_WINDOW_FLAG_FULL_SCREEN))
}

/// One open window passed to `Core.setOpenWindows(_:)`.
public struct OpenWindowRecord: Sendable, Equatable {
    public let token: String
    public let title: String
    public let appName: String
    public let iconKey: String
    public let flags: OpenWindowFlags

    public init(
        token: String,
        title: String,
        appName: String,
        iconKey: String = "",
        flags: OpenWindowFlags = []
    ) {
        self.token = token
        self.title = title
        self.appName = appName
        self.iconKey = iconKey
        self.flags = flags
    }
}

extension Core {
    /// Replaces the RAM-only open windows snapshot used by `.openWindows` searches.
    /// Passing an empty array clears the list.
    public func setOpenWindows(_ records: [OpenWindowRecord]) throws(FlashError) {
        if records.isEmpty {
            try check { flash_open_windows_set(handle, nil, 0, 0, $0) }
            return
        }
        var packer = TextPacker()
        var spans: [(TextPacker.Span, TextPacker.Span, TextPacker.Span, TextPacker.Span, UInt32)] = []
        spans.reserveCapacity(records.count)
        for rec in records {
            spans.append(
                (
                    packer.append(rec.token),
                    packer.append(rec.title),
                    packer.append(rec.appName),
                    packer.append(rec.iconKey),
                    rec.flags.rawValue,
                ))
        }
        try packer.withBytes { buf throws(FlashError) in
            var raw: [FlashOpenWindowRecord] = []
            raw.reserveCapacity(spans.count)
            for (token, title, appName, iconKey, flags) in spans {
                raw.append(
                    FlashOpenWindowRecord(
                        token: TextPacker.slice(token, in: buf),
                        title: TextPacker.slice(title, in: buf),
                        app_name: TextPacker.slice(appName, in: buf),
                        icon_key: TextPacker.slice(iconKey, in: buf),
                        flags: flags
                    )
                )
            }
            try raw.withUnsafeBufferPointer { recBuf throws(FlashError) in
                try check {
                    flash_open_windows_set(
                        handle, recBuf.baseAddress, recBuf.count, MemoryLayout<FlashOpenWindowRecord>.stride, $0
                    )
                }
            }
        }
    }

    /// Replaces the RAM-only menu items snapshot used by `.menuItems` searches.
    /// Passing an empty array clears the list.
    public func setMenuItems(iconKey: String, _ records: [MenuItemRecord]) throws(FlashError) {
        if records.isEmpty {
            try iconKey.withCString { cstr throws(FlashError) in
                let len = iconKey.utf8.count
                let ptr = len == 0 ? nil : UnsafeRawPointer(cstr).assumingMemoryBound(to: UInt8.self)
                try check { flash_menu_items_set(handle, ptr, len, nil, 0, 0, $0) }
            }
            return
        }
        var packer = TextPacker()
        let iconSpan = packer.append(iconKey)
        var spans: [(TextPacker.Span, TextPacker.Span, TextPacker.Span, UInt32, UInt32)] = []
        spans.reserveCapacity(records.count)
        for rec in records {
            spans.append(
                (
                    packer.append(rec.token),
                    packer.append(rec.title),
                    packer.append(rec.shortcut),
                    rec.parent ?? UInt32(FLASH_MENU_ITEM_NO_PARENT),
                    rec.flags.rawValue,
                ))
        }
        try packer.withBytes { buf throws(FlashError) in
            let iconSlice = TextPacker.slice(iconSpan, in: buf)
            var raw: [FlashMenuItemRecord] = []
            raw.reserveCapacity(spans.count)
            for (token, title, shortcut, parent, flags) in spans {
                raw.append(
                    FlashMenuItemRecord(
                        token: TextPacker.slice(token, in: buf),
                        title: TextPacker.slice(title, in: buf),
                        shortcut: TextPacker.slice(shortcut, in: buf),
                        parent: parent,
                        flags: flags
                    )
                )
            }
            try raw.withUnsafeBufferPointer { recBuf throws(FlashError) in
                try check {
                    flash_menu_items_set(
                        handle,
                        iconSlice.ptr,
                        iconSlice.len,
                        recBuf.baseAddress,
                        recBuf.count,
                        MemoryLayout<FlashMenuItemRecord>.stride,
                        $0
                    )
                }
            }
        }
    }
}

/// Flags describing a menu item node (`FLASH_MENU_ITEM_FLAG_*`).
public struct MenuItemFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let submenu = MenuItemFlags(rawValue: UInt32(FLASH_MENU_ITEM_FLAG_SUBMENU))
    public static let checked = MenuItemFlags(rawValue: UInt32(FLASH_MENU_ITEM_FLAG_CHECKED))
    public static let disabled = MenuItemFlags(rawValue: UInt32(FLASH_MENU_ITEM_FLAG_DISABLED))
}

/// One menu item or submenu node passed to `Core.setMenuItems(iconKey:_:)`.
public struct MenuItemRecord: Sendable, Equatable {
    public let token: String
    public let title: String
    public let shortcut: String
    public let parent: UInt32?
    public let flags: MenuItemFlags

    public init(
        token: String,
        title: String,
        shortcut: String = "",
        parent: UInt32? = nil,
        flags: MenuItemFlags = []
    ) {
        self.token = token
        self.title = title
        self.shortcut = shortcut
        self.parent = parent
        self.flags = flags
    }
}

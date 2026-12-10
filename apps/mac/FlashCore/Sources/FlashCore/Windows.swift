import CFlash

/// Maximum number of displays accepted in one placement or layout-save request.
public let flashWindowMaxScreens = Int(FLASH_WINDOW_MAX_SCREENS)
/// Number of distinct windows remembered by the placement memory and each app's token table.
public let flashWindowMemoryCap = Int(FLASH_WINDOW_MEMORY_CAP)
/// Maximum number of windows accepted in one layout save draft.
public let flashWindowLayoutMaxDraftWindows = Int(FLASH_WINDOW_LAYOUT_MAX_DRAFT_WINDOWS)

/// A rectangle in top-left-origin screen coordinates (y grows downward).
public struct WindowRect: Sendable, Equatable {
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double

    public init(x: Double, y: Double, width: Double, height: Double) {
        self.x = x
        self.y = y
        self.width = width
        self.height = height
    }

    init(native: FlashWindowRect) {
        self.init(x: native.x, y: native.y, width: native.width, height: native.height)
    }

    var native: FlashWindowRect {
        FlashWindowRect(x: x, y: y, width: width, height: height)
    }
}

/// One display's geometry in top-left-origin coordinates.
public struct WindowScreen: Sendable, Equatable {
    public var frame: WindowRect
    public var visible: WindowRect
    public var scale: Double

    public init(frame: WindowRect, visible: WindowRect, scale: Double = 1.0) {
        self.frame = frame
        self.visible = visible
        self.scale = scale
    }

    var native: FlashWindowScreen {
        FlashWindowScreen(frame: frame.native, visible: visible.native, scale: scale)
    }
}

/// Bitmask of `FLASH_WINDOW_PLACEMENT_FLAG_*` returned by `windowPlace`.
public struct WindowPlacementFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let unchanged = WindowPlacementFlags(rawValue: UInt32(FLASH_WINDOW_PLACEMENT_FLAG_UNCHANGED))
    public static let nothingToRestore = WindowPlacementFlags(
        rawValue: UInt32(FLASH_WINDOW_PLACEMENT_FLAG_NOTHING_TO_RESTORE)
    )
    public static let noOtherScreen = WindowPlacementFlags(
        rawValue: UInt32(FLASH_WINDOW_PLACEMENT_FLAG_NO_OTHER_SCREEN)
    )
}

/// Request passed to `Core.windowPlace`.
public struct WindowRequest: Sendable, Equatable {
    public var screens: [WindowScreen]
    public var window: WindowRect
    public var windowToken: UInt64
    public var command: String
    public var layoutID: Int64
    public var entry: UInt32

    public init(
        screens: [WindowScreen],
        window: WindowRect,
        windowToken: UInt64,
        command: String,
        layoutID: Int64 = 0,
        entry: UInt32 = 0
    ) {
        self.screens = screens
        self.window = window
        self.windowToken = windowToken
        self.command = command
        self.layoutID = layoutID
        self.entry = entry
    }
}

/// Placement result returned by `Core.windowPlace`.
public struct WindowPlacement: Sendable, Equatable {
    public var screen: UInt32
    public var frame: WindowRect
    public var flags: WindowPlacementFlags

    public init(screen: UInt32, frame: WindowRect, flags: WindowPlacementFlags) {
        self.screen = screen
        self.frame = frame
        self.flags = flags
    }
}

/// Anchor point of a custom window command on its target screen.
public enum WindowAnchor: UInt32, Sendable, Equatable, CaseIterable {
    case topLeft = 0
    case top = 1
    case topRight = 2
    case left = 3
    case center = 4
    case right = 5
    case bottomLeft = 6
    case bottom = 7
    case bottomRight = 8
}

/// Unit of a custom window command's size or offset.
public enum WindowUnit: UInt32, Sendable, Equatable {
    case percent = 0
    case points = 1
}

/// A scalar size or offset paired with its unit.
public struct WindowLength: Sendable, Equatable {
    public var value: Double
    public var unit: WindowUnit

    public init(value: Double, unit: WindowUnit) {
        self.value = value
        self.unit = unit
    }

    init(native: FlashWindowLength) {
        self.value = native.value
        self.unit = WindowUnit(rawValue: native.unit) ?? .percent
    }

    var native: FlashWindowLength {
        FlashWindowLength(value: value, unit: unit.rawValue, reserved: 0)
    }
}

/// Specification of a user-defined custom window command.
public struct WindowCommandSpec: Sendable, Equatable {
    public var name: String
    public var anchor: WindowAnchor
    public var width: WindowLength
    public var height: WindowLength
    public var offsetX: WindowLength
    public var offsetY: WindowLength

    public init(
        name: String,
        anchor: WindowAnchor,
        width: WindowLength,
        height: WindowLength,
        offsetX: WindowLength = WindowLength(value: 0, unit: .percent),
        offsetY: WindowLength = WindowLength(value: 0, unit: .percent)
    ) {
        self.name = name
        self.anchor = anchor
        self.width = width
        self.height = height
        self.offsetX = offsetX
        self.offsetY = offsetY
    }
}

/// One window command returned by `Core.windowCommands()`.
public struct WindowCommandEntry: Sendable, Equatable {
    public let itemKey: String
    public let title: String
    public let iconKey: String
    public let isCustom: Bool
    public let anchor: WindowAnchor
    public let width: WindowLength
    public let height: WindowLength
    public let offsetX: WindowLength
    public let offsetY: WindowLength

    public init(
        itemKey: String,
        title: String,
        iconKey: String,
        isCustom: Bool = false,
        anchor: WindowAnchor = .topLeft,
        width: WindowLength = WindowLength(value: 0, unit: .percent),
        height: WindowLength = WindowLength(value: 0, unit: .percent),
        offsetX: WindowLength = WindowLength(value: 0, unit: .percent),
        offsetY: WindowLength = WindowLength(value: 0, unit: .percent)
    ) {
        self.itemKey = itemKey
        self.title = title
        self.iconKey = iconKey
        self.isCustom = isCustom
        self.anchor = anchor
        self.width = width
        self.height = height
        self.offsetX = offsetX
        self.offsetY = offsetY
    }
}

/// What applying a window layout does to other windows on the screens it uses.
public enum WindowLayoutOthers: UInt32, Sendable, Equatable {
    case leave = 0
    case minimize = 1
}

/// One captured window in `WindowLayoutDraft`.
public struct WindowLayoutDraftWindow: Sendable, Equatable {
    public var app: String
    public var frame: WindowRect

    public init(app: String, frame: WindowRect) {
        self.app = app
        self.frame = frame
    }
}

/// Draft passed to `Core.saveWindowLayout`.
public struct WindowLayoutDraft: Sendable, Equatable {
    public var layoutID: Int64
    public var name: String
    public var others: WindowLayoutOthers
    public var screens: [WindowScreen]
    public var windows: [WindowLayoutDraftWindow]

    public init(
        layoutID: Int64 = 0,
        name: String,
        others: WindowLayoutOthers = .leave,
        screens: [WindowScreen],
        windows: [WindowLayoutDraftWindow]
    ) {
        self.layoutID = layoutID
        self.name = name
        self.others = others
        self.screens = screens
        self.windows = windows
    }
}

/// One entry of a saved window layout.
public struct WindowLayoutEntry: Sendable, Equatable {
    public let app: String
    public let display: UInt32
    public let opensApp: Bool

    public init(app: String, display: UInt32, opensApp: Bool = true) {
        self.app = app
        self.display = display
        self.opensApp = opensApp
    }
}

/// One saved window layout returned by `Core.windowLayouts()`.
public struct WindowLayout: Sendable, Equatable {
    public let id: Int64
    public let itemKey: String
    public let name: String
    public let others: WindowLayoutOthers
    public let entries: [WindowLayoutEntry]

    public init(
        id: Int64,
        itemKey: String,
        name: String,
        others: WindowLayoutOthers,
        entries: [WindowLayoutEntry]
    ) {
        self.id = id
        self.itemKey = itemKey
        self.name = name
        self.others = others
        self.entries = entries
    }
}

/// Result of `Core.saveWindowLayout`.
public struct SavedWindowLayout: Sendable, Equatable {
    public let id: Int64
    public let dropped: UInt32
}

extension Core {
    /// Computes the target screen and frame for a window command or layout entry.
    public func windowPlace(_ request: WindowRequest) throws(FlashError) -> WindowPlacement {
        let nativeScreens = request.screens.map(\.native)
        var command = request.command
        var out = FlashWindowPlacement(
            struct_size: 0,
            screen: 0,
            frame: FlashWindowRect(x: 0, y: 0, width: 0, height: 0),
            flags: 0,
            reserved: 0
        )
        try nativeScreens.withUnsafeBufferPointer { (screensBuf) throws(FlashError) in
            try command.withTypedUTF8 { (cmdBuf) throws(FlashError) in
                var nativeReq = FlashWindowRequest(
                    struct_size: UInt32(MemoryLayout<FlashWindowRequest>.size),
                    screen_count: UInt32(screensBuf.count),
                    screens: screensBuf.baseAddress,
                    window: request.window.native,
                    window_token: request.windowToken,
                    command: FlashStr(ptr: cmdBuf.baseAddress, len: cmdBuf.count),
                    layout_id: request.layoutID,
                    entry: request.entry,
                    reserved: 0
                )
                try check {
                    flash_window_place(
                        handle,
                        &nativeReq,
                        &out,
                        UInt32(MemoryLayout<FlashWindowPlacement>.size),
                        $0
                    )
                }
            }
        }
        return WindowPlacement(
            screen: out.screen,
            frame: WindowRect(native: out.frame),
            flags: WindowPlacementFlags(rawValue: out.flags)
        )
    }

    /// Returns every window command (built-ins in table order, then custom commands by id).
    public func windowCommands() throws(FlashError) -> [WindowCommandEntry] {
        var raw: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_window_command_list(handle, &raw, $0) }
        return try ListBlock.read(
            raw,
            kind: FLASH_LIST_KIND_WINDOW_COMMANDS.rawValue,
            minimumRecordSize: MemoryLayout<FlashWindowCommandRecord>.size
        ) { block throws(FlashError) in
            let hasV2 = Int(block.header.record_size) >= MemoryLayout<FlashWindowCommandRecordV2>.size
            var out: [WindowCommandEntry] = []
            out.reserveCapacity(block.count)
            for index in 0..<block.count {
                let v1 = block.record(index, as: FlashWindowCommandRecord.self)
                let isCustom = (v1.flags & UInt32(FLASH_WINDOW_COMMAND_FLAG_CUSTOM)) != 0
                if hasV2 {
                    let v2 = block.record(index, as: FlashWindowCommandRecordV2.self)
                    out.append(
                        WindowCommandEntry(
                            itemKey: try block.text(v1.item_key),
                            title: try block.text(v1.title),
                            iconKey: try block.text(v1.icon_key),
                            isCustom: isCustom,
                            anchor: WindowAnchor(rawValue: v2.anchor) ?? .topLeft,
                            width: WindowLength(native: v2.width),
                            height: WindowLength(native: v2.height),
                            offsetX: WindowLength(native: v2.offset_x),
                            offsetY: WindowLength(native: v2.offset_y)
                        )
                    )
                } else {
                    out.append(
                        WindowCommandEntry(
                            itemKey: try block.text(v1.item_key),
                            title: try block.text(v1.title),
                            iconKey: try block.text(v1.icon_key),
                            isCustom: isCustom
                        )
                    )
                }
            }
            return out
        }
    }

    /// Adds a custom window command and returns its id.
    public func addWindowCommand(_ spec: WindowCommandSpec) throws(FlashError) -> Int64 {
        var name = spec.name
        var outID: Int64 = 0
        try name.withTypedUTF8 { (nameBuf) throws(FlashError) in
            var native = FlashWindowCommandSpec(
                struct_size: UInt32(MemoryLayout<FlashWindowCommandSpec>.size),
                anchor: spec.anchor.rawValue,
                name: FlashStr(ptr: nameBuf.baseAddress, len: nameBuf.count),
                width: spec.width.native,
                height: spec.height.native,
                offset_x: spec.offsetX.native,
                offset_y: spec.offsetY.native
            )
            try check { flash_window_command_add(handle, &native, &outID, $0) }
        }
        return outID
    }

    /// Updates an existing custom window command.
    public func updateWindowCommand(_ id: Int64, _ spec: WindowCommandSpec) throws(FlashError) {
        var name = spec.name
        try name.withTypedUTF8 { (nameBuf) throws(FlashError) in
            var native = FlashWindowCommandSpec(
                struct_size: UInt32(MemoryLayout<FlashWindowCommandSpec>.size),
                anchor: spec.anchor.rawValue,
                name: FlashStr(ptr: nameBuf.baseAddress, len: nameBuf.count),
                width: spec.width.native,
                height: spec.height.native,
                offset_x: spec.offsetX.native,
                offset_y: spec.offsetY.native
            )
            try check { flash_window_command_update(handle, id, &native, $0) }
        }
    }

    /// Removes a custom window command and cleans its shortcuts.
    public func removeWindowCommand(_ id: Int64) throws(FlashError) {
        try check { flash_window_command_remove(handle, id, $0) }
    }

    /// Saves a new window layout (`layoutID == 0`) or replaces an existing layout's entries.
    public func saveWindowLayout(_ draft: WindowLayoutDraft) throws(FlashError) -> SavedWindowLayout {
        let nativeScreens = draft.screens.map(\.native)
        var packer = TextPacker()
        let appSpans = draft.windows.map { packer.append($0.app) }
        var name = draft.name
        var outID: Int64 = 0
        var outDropped: UInt32 = 0
        try packer.withBytes { (textBuf) throws(FlashError) in
            let nativeWindows: [FlashWindowLayoutDraftWindow] = zip(draft.windows, appSpans).map { win, span in
                FlashWindowLayoutDraftWindow(
                    app: TextPacker.slice(span, in: textBuf),
                    frame: win.frame.native
                )
            }
            try nativeScreens.withUnsafeBufferPointer { (screensBuf) throws(FlashError) in
                try nativeWindows.withUnsafeBufferPointer { (windowsBuf) throws(FlashError) in
                    try name.withTypedUTF8 { (nameBuf) throws(FlashError) in
                        var nativeDraft = FlashWindowLayoutDraft(
                            struct_size: UInt32(MemoryLayout<FlashWindowLayoutDraft>.size),
                            others: draft.others.rawValue,
                            layout_id: draft.layoutID,
                            name: FlashStr(ptr: nameBuf.baseAddress, len: nameBuf.count),
                            screen_count: UInt32(screensBuf.count),
                            window_count: UInt32(windowsBuf.count),
                            screens: screensBuf.baseAddress,
                            windows: windowsBuf.baseAddress
                        )
                        try check {
                            flash_window_layout_save(handle, &nativeDraft, &outID, &outDropped, $0)
                        }
                    }
                }
            }
        }
        return SavedWindowLayout(id: outID, dropped: outDropped)
    }

    /// Renames a saved window layout.
    public func renameWindowLayout(_ id: Int64, _ name: String) throws(FlashError) {
        var nameCopy = name
        try nameCopy.withTypedUTF8 { (buf) throws(FlashError) in
            try check { flash_window_layout_rename(handle, id, buf.baseAddress, buf.count, $0) }
        }
    }

    /// Removes a saved window layout and cleans its shortcuts.
    public func removeWindowLayout(_ id: Int64) throws(FlashError) {
        try check { flash_window_layout_remove(handle, id, $0) }
    }

    /// Returns every saved window layout in id order with its entries.
    public func windowLayouts() throws(FlashError) -> [WindowLayout] {
        var raw: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_window_layout_list(handle, &raw, $0) }
        guard let raw else {
            throw FlashError(kind: .internal, message: "flash_window_layout_list returned no list")
        }
        defer { flash_list_free(raw) }
        let header = raw.pointee
        guard header.layout_version == 1,
            header.list_kind == FLASH_LIST_KIND_WINDOW_LAYOUTS.rawValue,
            Int(header.record_size) >= MemoryLayout<FlashWindowLayoutRecord>.size
        else {
            throw FlashError(kind: .internal, message: "invalid window layout list block")
        }
        let base = UnsafeRawPointer(raw)
        let headerSize = MemoryLayout<FlashListHeader>.size
        let itemCount = Int(header.item_count)
        let recordSize = Int(header.record_size)
        let entriesStart = headerSize + itemCount * recordSize
        let textOffset = Int(header.text_offset)
        let totalLen = Int(header.total_len)
        guard entriesStart <= textOffset, textOffset <= totalLen else {
            throw FlashError(kind: .internal, message: "window layout list bounds out of range")
        }
        let entrySize = MemoryLayout<FlashWindowLayoutEntryRecord>.size
        let totalEntries = (textOffset - entriesStart) / entrySize
        func readText(_ ref: FlashTextRef) throws(FlashError) -> String {
            let start = textOffset + Int(ref.offset)
            let end = start + Int(ref.len)
            guard end <= totalLen else {
                throw FlashError(kind: .internal, message: "window layout text ref out of range")
            }
            let bytes = UnsafeBufferPointer(
                start: base.advanced(by: start).assumingMemoryBound(to: UInt8.self),
                count: Int(ref.len)
            )
            return String(decoding: bytes, as: UTF8.self)
        }
        var out: [WindowLayout] = []
        out.reserveCapacity(itemCount)
        for index in 0..<itemCount {
            let rec = base.advanced(by: headerSize + index * recordSize)
                .loadUnaligned(as: FlashWindowLayoutRecord.self)
            let first = Int(rec.first_entry)
            let count = Int(rec.entry_count)
            guard first + count <= totalEntries else {
                throw FlashError(kind: .internal, message: "window layout entry range out of bounds")
            }
            var entries: [WindowLayoutEntry] = []
            entries.reserveCapacity(count)
            for entryIdx in first..<(first + count) {
                let entryRec = base.advanced(by: entriesStart + entryIdx * entrySize)
                    .loadUnaligned(as: FlashWindowLayoutEntryRecord.self)
                entries.append(
                    WindowLayoutEntry(
                        app: try readText(entryRec.app),
                        display: entryRec.display,
                        opensApp: (entryRec.flags & UInt32(FLASH_WINDOW_LAYOUT_ENTRY_FLAG_OPENS_APP)) != 0
                    )
                )
            }
            out.append(
                WindowLayout(
                    id: rec.id,
                    itemKey: try readText(rec.item_key),
                    name: try readText(rec.name),
                    others: WindowLayoutOthers(rawValue: rec.others) ?? .leave,
                    entries: entries
                )
            )
        }
        return out
    }
}

import CFlash

/// One empty-window request.
public struct HomeRequest: Sendable, Equatable {
    /// Suggestions wanted, 1-12; 0 means the `ui.suggestion_count` setting.
    public var suggestionLimit: UInt32
    /// Put the release-notes row first.
    public var showsWhatsNew: Bool
    /// Add Flash's own commands after the suggestions until the block holds this many rows, at
    /// most 64; 0 keeps the three-part block.
    public var fillRows: UInt32
    /// Include up to 5 most recently launched apps/commands in a `Recent` section above `Suggested`.
    public var includeRecent: Bool

    public init(
        suggestionLimit: UInt32 = 0,
        showsWhatsNew: Bool = false,
        fillRows: UInt32 = 0,
        includeRecent: Bool = false
    ) {
        self.suggestionLimit = suggestionLimit
        self.showsWhatsNew = showsWhatsNew
        self.fillRows = fillRows
        self.includeRecent = includeRecent
    }
}

/// How many rows each part of a home block has, in row order.
public struct HomeSections: Sendable, Equatable {
    /// Rows `0..<flashRows`: Flash's own rows (the release notes; on a cold start the settings row).
    public let flashRows: Int
    /// The pinned rows that follow.
    public let pinned: Int
    /// The suggested rows that follow.
    public let suggested: Int
    /// Flash's own command rows after the suggested ones (`HomeRequest.fillRows`).
    public let commands: Int
    /// Store safety/staleness notices shown at the top of the home block.
    public let notices: Int
    /// Up Next calendar event rows right after `notices`.
    public let upcoming: Int
    /// Seconds until the Up Next section expires (`0` when no calendar boundary applies).
    public let upcomingValidSeconds: Int
    /// Most recently launched items shown right after `pinned` and before `suggested`.
    public let recent: Int

    public init(
        flashRows: Int,
        pinned: Int,
        suggested: Int,
        commands: Int = 0,
        notices: Int = 0,
        upcoming: Int = 0,
        upcomingValidSeconds: Int = 0,
        recent: Int = 0
    ) {
        self.flashRows = flashRows
        self.pinned = pinned
        self.suggested = suggested
        self.commands = commands
        self.notices = notices
        self.upcoming = upcoming
        self.upcomingValidSeconds = upcomingValidSeconds
        self.recent = recent
    }
}

/// The fixed plugin ids an app reads off a record.
public enum PluginID {
    /// The fallback rows that end a root list ("Use … with").
    public static let fallbacks = UInt16(FLASH_PLUGIN_FALLBACKS)
    /// Calendar events in Up Next and My Schedule.
    public static let calendar = UInt16(FLASH_PLUGIN_CALENDAR)
}

/// How the rows of one search block split into its parts, in row order.
public struct BlockSections: Sendable, Equatable {
    /// Rows `0..<results`.
    public let results: Int
    /// The file rows of a root block that follow.
    public let files: Int
    /// The fallback rows that end a root block.
    public let fallbacks: Int
    /// Of `results`, how many lead a clipboard block as pinned clips; 0 elsewhere.
    public let pinned: Int

    public init(results: Int, files: Int, fallbacks: Int, pinned: Int = 0) {
        self.results = results
        self.files = files
        self.fallbacks = fallbacks
        self.pinned = pinned
    }
}

/// The empty window: its block, the item key behind a shown row, pins and hidden suggestions.
/// Pins and hidden items live in config.toml `[home]`; every change is followed by
/// `.settingsChanged(section: "home")`.
extension Core {
    /// Builds the empty window's block now, on the caller's thread, from RAM only. It supersedes
    /// any running search and is the block `activate` and `rowItemKey` resolve until a newer
    /// search is delivered; no `.results` event comes for it.
    public func home(_ request: HomeRequest = HomeRequest()) throws(FlashError) -> (ResultBlock, HomeSections) {
        var flags: UInt32 = 0
        if request.showsWhatsNew {
            flags |= UInt32(FLASH_HOME_FLAG_WHATS_NEW)
        }
        if request.includeRecent {
            flags |= UInt32(FLASH_HOME_FLAG_RECENT)
        }
        var native = CFlash.FlashHomeRequest(
            struct_size: UInt32(MemoryLayout<CFlash.FlashHomeRequest>.size),
            suggestion_limit: request.suggestionLimit,
            flags: flags,
            fill_rows: request.fillRows
        )
        var block: UnsafeMutablePointer<FlashResultHeader>?
        var sections = FlashHomeSections()
        try check {
            flash_home(
                handle, &native, &block, &sections, UInt32(MemoryLayout<FlashHomeSections>.size), $0)
        }
        guard let block else {
            throw FlashError(kind: .internal, message: "flash_home returned no block")
        }
        guard sections.struct_size == UInt32(MemoryLayout<FlashHomeSections>.size) else {
            flash_results_free(block)
            throw FlashError(kind: .internal, message: "flash_home wrote \(sections.struct_size) section bytes")
        }
        let result = try ResultBlock(taking: block, offMainThread: false)
        return (
            result,
            HomeSections(
                flashRows: Int(sections.flash_rows), pinned: Int(sections.pinned),
                suggested: Int(sections.suggested), commands: Int(sections.commands),
                notices: Int(sections.notices), upcoming: Int(sections.upcoming),
                upcomingValidSeconds: Int(sections.upcoming_valid_s),
                recent: Int(sections.recent))
        )
    }

    /// How the rows of block `blockNo` of `queryNo` split into Results, Files and the fallback
    /// rows, resolved as `activate` resolves the block. A superseded block is `.notFound`, an
    /// empty-window block `.invalidArgument`. One short lock, no allocation in the core.
    public func blockSections(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> BlockSections {
        var out = CFlash.FlashBlockSections()
        try check {
            flash_block_sections(
                handle, queryNo, blockNo, &out, UInt32(MemoryLayout<CFlash.FlashBlockSections>.size), $0)
        }
        let pinned = out.struct_size >= UInt32(MemoryLayout<CFlash.FlashBlockSections>.size) ? Int(out.pinned) : 0
        return BlockSections(
            results: Int(out.results), files: Int(out.files), fallbacks: Int(out.fallbacks), pinned: pinned)
    }

    /// The item key (`plugin:stable-id`) of `row` of block `blockNo` of `queryNo`, resolved as
    /// `activate` resolves it; it records nothing. It may hold a file path: never log it.
    public func rowItemKey(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> String {
        var out = FlashStr(ptr: nil, len: 0)
        try check { flash_row_item_key(handle, queryNo, blockNo, row, &out, $0) }
        defer { flash_string_free(out) }
        return string(out)
    }

    /// Pins an app, command or quicklink at `position`: the index it gets in the list without
    /// itself, so one up is its index minus one. `.max` appends; a pinned item moves.
    public func setPin(_ itemKey: String, at position: UInt32 = .max) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_pin_set(handle, bytes.baseAddress, bytes.count, position, $0) }
        }
    }

    /// Unpins an item; one that is not pinned throws `.notFound`.
    public func removePin(_ itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_pin_remove(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// The pins in order, as config.toml lists them, missing items included.
    public func pins() throws(FlashError) -> [String] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_pin_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_PINS.rawValue, minimumRecordSize: MemoryLayout<FlashPinRecord>.size
        ) { (list) throws(FlashError) in
            var out: [String] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashPinRecord.self)
                out.append(try list.text(raw.item_key))
            }
            return out
        }
    }

    /// Never suggests this app or command again; typing still finds it.
    public func hideSuggestion(_ itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_suggestion_hide(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Lets every hidden item be suggested again.
    public func unhideAllSuggestions() throws(FlashError) {
        try check { flash_suggestion_unhide_all(handle, $0) }
    }

    /// Disables `itemKey` so root search and the empty window omit it.
    public func disableItem(_ itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_item_disable(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Enables a disabled `itemKey`; an unlisted key throws `.notFound`.
    public func enableItem(_ itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_item_enable(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Every entry of `[root] disabled` in config order, with its current title and missing flag.
    public func disabledItems() throws(FlashError) -> [DisabledItem] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_disabled_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_DISABLED.rawValue,
            minimumRecordSize: MemoryLayout<FlashDisabledRecord>.size
        ) { (list) throws(FlashError) in
            var out: [DisabledItem] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashDisabledRecord.self)
                out.append(
                    DisabledItem(
                        itemKey: try list.text(raw.item_key),
                        title: try list.text(raw.title),
                        kind: UInt16(truncatingIfNeeded: raw.kind),
                        isMissing: (raw.flags & UInt32(FLASH_DISABLED_FLAG_MISSING)) != 0
                    )
                )
            }
            return out
        }
    }

    /// Every toggleable root source in registry order, with its display title and off state.
    public func rootSources() throws(FlashError) -> [RootSource] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_root_sources(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_ROOT_SOURCES.rawValue,
            minimumRecordSize: MemoryLayout<FlashRootSourceRecord>.size
        ) { (list) throws(FlashError) in
            var out: [RootSource] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashRootSourceRecord.self)
                out.append(
                    RootSource(
                        name: try list.text(raw.name),
                        title: try list.text(raw.title),
                        isOff: (raw.flags & UInt32(FLASH_ROOT_SOURCE_FLAG_OFF)) != 0
                    )
                )
            }
            return out
        }
    }
}

/// One disabled item as `Core.disabledItems()` returns it.
public struct DisabledItem: Sendable, Equatable, Identifiable {
    public let itemKey: String
    public let title: String
    public let kind: UInt16
    public let isMissing: Bool

    public var id: String { itemKey }

    public init(itemKey: String, title: String, kind: UInt16, isMissing: Bool) {
        self.itemKey = itemKey
        self.title = title
        self.kind = kind
        self.isMissing = isMissing
    }
}

/// One toggleable root source as `Core.rootSources()` returns it.
public struct RootSource: Sendable, Equatable, Identifiable {
    public let name: String
    public let title: String
    public let isOff: Bool

    public var id: String { name }

    public init(name: String, title: String, isOff: Bool) {
        self.name = name
        self.title = title
        self.isOff = isOff
    }
}

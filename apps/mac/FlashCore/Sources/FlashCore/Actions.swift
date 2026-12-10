import CFlash

/// What one entry of a row's action list does; same numbers as `FlashRowActionKind`.
public enum RowActionKind: UInt32, Sendable {
    case activate = 1
    case pin = 2
    case unpin = 3
    case hideSuggestion = 4
    case moveUp = 5
    case moveDown = 6
    case addAlias = 7
    case setHotkey = 8
    case editQuicklink = 9
    case copyName = 10
    case deleteClip = 11
    case dismissWhatsNew = 12
    /// Shows the system's preview of the row's file; nothing reaches the core.
    case quickLook = 13
    /// Copies the row's icon key, its absolute path.
    case copyPath = 14
    case quitApp = 15
    case forceQuitApp = 16
    case hideApp = 17
    case restartApp = 18
    case copyAppPath = 19
    case copyAppId = 20
    case showPackageContents = 21
    case runAsAdmin = 22
    case uninstallApp = 23
    case openWith = 24
    case moveToTrash = 25
    case openInTerminal = 26
    case duplicate = 27
    case share = 28
    case excludeFromIndex = 29
    case pinClip = 30
    case unpinClip = 31
    case stopProgram = 32
    case disableItem = 33
    case resetRanking = 34
    case minimizeWindow = 35
    case fullScreenWindow = 36
    case maximizeWindow = 37
    case closeWindow = 38
    case copyLink = 39
    case deleteCalcEntry = 40
    case showCalcHistory = 41
    case saveAsQuicklink = 42
    case renameClip = 43
    case editClip = 44
    case saveAsSnippet = 45
    case deleteRecentClips = 46
    case copyQrText = 47
    case pasteAs = 48
    case showQrCode = 49
    case configurePlugin = 50
    case showInfo = 51
    /// Toggles the plugin's menu-bar item on or off.
    case toggleMenuBar = 52
    case addToReadingList = 53
    case nextTrack = 54
    case previousTrack = 55
    case favoriteTrack = 56
    case showTrackInApp = 57
    /// Copies the row's icon key URL, or the open web panel's current address, as plain text.
    case copyUrl = 58
    case webBack = 59
    case webForward = 60
    case webReload = 61
    case openInBrowser = 62
    case deleteWebPage = 63
    case calendarEditEvent = 64
    case calendarEditAll = 65
    case calendarDeleteEvent = 66
    case calendarDeleteAll = 67
    case calendarRespondAccept = 68
    case calendarRespondTentative = 69
    case calendarRespondDecline = 70
}

/// The key of a shortcut.
public enum ShortcutKey: Sendable, Equatable {
    case enter, backspace, arrowUp, arrowDown, arrowLeft, arrowRight, bracketLeft, bracketRight, tab, space
    /// A letter key, upper case.
    case letter(Character)
    /// A digit key `0`..`9`.
    case digit(UInt8)
    /// A function key `1`..`12` (`F1`..`F12`).
    case function(UInt8)

    /// The key for a record's `key` number; nil for none or a number this app does not know.
    init?(code: UInt32) {
        switch code {
        case FLASH_SHORTCUT_KEY_ENTER.rawValue: self = .enter
        case FLASH_SHORTCUT_KEY_BACKSPACE.rawValue: self = .backspace
        case FLASH_SHORTCUT_KEY_ARROW_UP.rawValue: self = .arrowUp
        case FLASH_SHORTCUT_KEY_ARROW_DOWN.rawValue: self = .arrowDown
        case FLASH_SHORTCUT_KEY_ARROW_LEFT.rawValue: self = .arrowLeft
        case FLASH_SHORTCUT_KEY_ARROW_RIGHT.rawValue: self = .arrowRight
        case FLASH_SHORTCUT_KEY_BRACKET_LEFT.rawValue: self = .bracketLeft
        case FLASH_SHORTCUT_KEY_BRACKET_RIGHT.rawValue: self = .bracketRight
        case FLASH_SHORTCUT_KEY_TAB.rawValue: self = .tab
        case FLASH_SHORTCUT_KEY_SPACE.rawValue: self = .space
        case UInt32(UInt8(ascii: "A"))...UInt32(UInt8(ascii: "Z")):
            guard let scalar = Unicode.Scalar(code) else { return nil }
            self = .letter(Character(scalar))
        case UInt32(UInt8(ascii: "0"))...UInt32(UInt8(ascii: "9")):
            self = .digit(UInt8(code - UInt32(UInt8(ascii: "0"))))
        case UInt32(FLASH_SHORTCUT_KEY_F1)...(UInt32(FLASH_SHORTCUT_KEY_F1) + 11):
            self = .function(UInt8(code - UInt32(FLASH_SHORTCUT_KEY_F1) + 1))
        default: return nil
        }
    }
}

/// A key with its modifiers. `hasPrimary` is the platform's command key (Command on macOS).
public struct Shortcut: Sendable, Equatable {
    public let key: ShortcutKey
    public let hasPrimary: Bool
    public let hasShift: Bool
    public let hasAlt: Bool
    public let hasControl: Bool

    public init(
        _ key: ShortcutKey, hasPrimary: Bool = false, hasShift: Bool = false, hasAlt: Bool = false,
        hasControl: Bool = false
    ) {
        self.key = key
        self.hasPrimary = hasPrimary
        self.hasShift = hasShift
        self.hasAlt = hasAlt
        self.hasControl = hasControl
    }

    init?(code: UInt32, modifiers: UInt32) {
        guard let key = ShortcutKey(code: code) else { return nil }
        self.init(
            key,
            hasPrimary: modifiers & UInt32(FLASH_SHORTCUT_MOD_PRIMARY) != 0,
            hasShift: modifiers & UInt32(FLASH_SHORTCUT_MOD_SHIFT) != 0,
            hasAlt: modifiers & UInt32(FLASH_SHORTCUT_MOD_ALT) != 0,
            hasControl: modifiers & UInt32(FLASH_SHORTCUT_MOD_CONTROL) != 0
        )
    }
}

/// One entry of a row's action list, as the core lists it.
public struct RowAction: Sendable, Equatable {
    public let kind: RowActionKind
    /// The pick an `.activate` entry activates with; `.primary` for every other kind.
    public let pick: Pick
    public let shortcut: Shortcut?
    /// The list's name for it.
    public let title: String
    /// The footer's words for it; empty when the footer does not name it.
    public let footer: String
    /// The app may put the front app's name into the title and the footer.
    public let namesFrontApp: Bool
    /// The entry removes data that cannot be brought back; drawn in the danger colour.
    public let isDestructive: Bool
    /// Show the entry and answer its shortcut only while the row's app runs.
    public let whileRunning: Bool
    /// Option-Return runs this entry; at most one entry per list carries it.
    public let isTertiary: Bool
    /// Belongs inside the preceding sub-list parent (e.g. `.pasteAs`), not at the top level.
    public let isInSublist: Bool
    /// With `namesFrontApp`: the title with `{app}` once where the name goes; empty otherwise.
    public let titleWithApp: String
    /// The same for the footer; empty when the footer names nothing.
    public let footerWithApp: String
    /// Optional 0-based plugin action index (`FlashRowActionRecordV3`, supports all 20 actions).
    public let actionIndex: UInt32?
    /// Optional action menu section header (`FlashRowActionRecordV3`).
    public let section: String
    /// Optional semantic token icon name (`FlashRowActionRecordV3`).
    public let icon: String
    /// Optional confirmation dialog heading (`FlashRowActionRecordV3`).
    public let confirmTitle: String
    /// Optional confirmation dialog body (`FlashRowActionRecordV3`).
    public let confirmMessage: String
    /// Optional confirmation primary button label (`FlashRowActionRecordV3`).
    public let confirmPrimary: String

    public init(
        kind: RowActionKind, pick: Pick = .primary, shortcut: Shortcut? = nil, title: String, footer: String = "",
        namesFrontApp: Bool = false, isDestructive: Bool = false, whileRunning: Bool = false,
        isTertiary: Bool = false, isInSublist: Bool = false,
        titleWithApp: String = "", footerWithApp: String = "",
        actionIndex: UInt32? = nil, section: String = "", icon: String = "",
        confirmTitle: String = "", confirmMessage: String = "", confirmPrimary: String = ""
    ) {
        self.kind = kind
        self.pick = pick
        self.shortcut = shortcut
        self.title = title
        self.footer = footer
        self.namesFrontApp = namesFrontApp
        self.isDestructive = isDestructive
        self.whileRunning = whileRunning
        self.isTertiary = isTertiary
        self.isInSublist = isInSublist
        self.titleWithApp = titleWithApp
        self.footerWithApp = footerWithApp
        self.actionIndex = actionIndex
        self.section = section
        self.icon = icon
        self.confirmTitle = confirmTitle
        self.confirmMessage = confirmMessage
        self.confirmPrimary = confirmPrimary
    }

    /// The title to show over `frontApp`: the core's template with the name put in, or the plain
    /// title when there is no name or no template.
    public func title(frontApp: String?) -> String {
        Self.fill(titleWithApp, or: title, frontApp: frontApp, names: namesFrontApp)
    }

    /// The footer words to show over `frontApp`, under the rule of `title(frontApp:)`.
    public func footer(frontApp: String?) -> String {
        Self.fill(footerWithApp, or: footer, frontApp: frontApp, names: namesFrontApp)
    }

    /// The one `{app}` replaced by the name, verbatim and once, so a name that itself holds
    /// `{app}` is never expanded again.
    private static func fill(_ template: String, or plain: String, frontApp: String?, names: Bool) -> String {
        guard names, let frontApp, let mark = template.range(of: frontAppPlaceholder) else { return plain }
        var text = template
        text.replaceSubrange(mark, with: frontApp)
        return text
    }
}

/// Where a template names the front app.
public let frontAppPlaceholder = "{app}"

/// One shortcut the row-action lists use, with the combo text the hotkey store would keep for it.
public struct RowShortcut: Sendable, Equatable {
    public let shortcut: Shortcut
    /// The canonical combo ("shift+cmd+KeyP"), byte-equal to a saved hotkey on the same keys.
    public let combo: String

    public init(shortcut: Shortcut, combo: String) {
        self.shortcut = shortcut
        self.combo = combo
    }
}

/// One built-in command as a list of commands shows it.
public struct CommandEntry: Sendable, Equatable {
    /// `commands:<stable id>`.
    public let itemKey: String
    public let title: String
    /// The stable id, as on the command's result row.
    public let iconKey: String
    /// The right-side hint; may be empty.
    public let accessory: String

    public init(itemKey: String, title: String, iconKey: String, accessory: String) {
        self.itemKey = itemKey
        self.title = title
        self.iconKey = iconKey
        self.accessory = accessory
    }
}

/// One entry of the fallback list (`[fallbacks]`): the target, what its row shows and whether
/// `[fallbacks] hidden` keeps it out of the rows.
public struct FallbackEntry: Sendable, Equatable {
    /// `commands:files.search`, `commands:clipboard.history` or `quicklinks:<id>`.
    public let itemKey: String
    public let title: String
    /// A `FlashRecordKind` value (`COMMAND` or `QUICKLINK`), as on a result row.
    public let kind: UInt16
    public let hidden: Bool

    public init(itemKey: String, title: String, kind: UInt16, hidden: Bool) {
        self.itemKey = itemKey
        self.title = title
        self.kind = kind
        self.hidden = hidden
    }
}

/// What `editFallback` does to one fallback entry; the same numbers as `FlashFallbackEdit`.
public enum FallbackEdit: Sendable, Equatable {
    /// To this index of the shown list, counted without the entry itself (one up is its index
    /// minus one); `.max` or any index past the end appends.
    case move(to: UInt32)
    /// Out of `[fallbacks] order` and into `hidden`.
    case remove
    /// Out of `hidden`, back at its default place.
    case add

    var native: (edit: UInt32, position: UInt32) {
        switch self {
        case .move(let position): (FLASH_FALLBACK_EDIT_MOVE.rawValue, position)
        case .remove: (FLASH_FALLBACK_EDIT_REMOVE.rawValue, 0)
        case .add: (FLASH_FALLBACK_EDIT_ADD.rawValue, 0)
        }
    }
}

/// The lists the app reads instead of keeping its own tables: which commands exist and what a row
/// offers.
extension Core {
    /// Every built-in command in the core's table order. It changes no search state.
    public func commandList() throws(FlashError) -> [CommandEntry] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_command_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_COMMANDS.rawValue, minimumRecordSize: MemoryLayout<FlashCommandRecord>.size
        ) { (list) throws(FlashError) in
            var out: [CommandEntry] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashCommandRecord.self)
                out.append(
                    CommandEntry(
                        itemKey: try list.text(raw.item_key), title: try list.text(raw.title),
                        iconKey: try list.text(raw.icon_key), accessory: try list.text(raw.accessory)))
            }
            return out
        }
    }

    /// Moves, removes or adds back the fallback entry `itemKey`. The core keeps `[fallbacks] order`
    /// the shortest list that shows the result and writes both lists in one edit; an edit that
    /// changes nothing writes nothing. A key no entry has throws `.notFound`, as does a move of an
    /// entry that is not shown.
    public func editFallback(_ itemKey: String, _ edit: FallbackEdit) throws(FlashError) {
        let native = edit.native
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_fallback_edit(handle, bytes.baseAddress, bytes.count, native.edit, native.position, $0)
            }
        }
    }

    /// Every eligible fallback entry once: the shown ones in shown order, then the hidden ones. It
    /// works whether or not the core makes fallback rows, and it holds every quicklink edit that
    /// has returned.
    public func fallbackList() throws(FlashError) -> [FallbackEntry] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_fallback_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_FALLBACKS.rawValue,
            minimumRecordSize: MemoryLayout<FlashFallbackRecord>.size
        ) { (list) throws(FlashError) in
            var out: [FallbackEntry] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashFallbackRecord.self)
                out.append(
                    FallbackEntry(
                        itemKey: try list.text(raw.item_key), title: try list.text(raw.title),
                        kind: UInt16(truncatingIfNeeded: raw.kind),
                        hidden: raw.flags & UInt32(FLASH_FALLBACK_FLAG_HIDDEN) != 0))
            }
            return out
        }
    }

    /// The action list of `row` of block `blockNo` of `queryNo`, in display order, resolved as
    /// `activate` resolves it; it records nothing. Entries of a kind or pick this app does not know
    /// are left out, and a key it does not know gives no shortcut, so a newer core never breaks it.
    public func rowActions(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [RowAction] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_row_actions(handle, queryNo, blockNo, row, &block, $0) }
        return try Self.decodeRowActions(block)
    }

    static func decodeRowActions(_ block: UnsafeMutablePointer<FlashListHeader>?) throws(FlashError) -> [RowAction] {
        try ListBlock.read(
            block, kind: FLASH_LIST_KIND_ROW_ACTIONS.rawValue,
            minimumRecordSize: MemoryLayout<FlashRowActionRecord>.size
        ) { (list) throws(FlashError) in
            var out: [RowAction] = []
            out.reserveCapacity(list.count)
            // An older core writes 36-byte records without the templates; V3 adds 96-byte rich metadata.
            let templates = Int(list.header.record_size) >= MemoryLayout<FlashRowActionRecordV2>.size
            let hasV3 = Int(list.header.record_size) >= MemoryLayout<FlashRowActionRecordV3>.size
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashRowActionRecord.self)
                var titleWithApp = ""
                var footerWithApp = ""
                var actionIndex: UInt32?
                var section = ""
                var icon = ""
                var confirmTitle = ""
                var confirmMessage = ""
                var confirmPrimary = ""
                if templates {
                    let v2 = list.record(index, as: FlashRowActionRecordV2.self)
                    titleWithApp = try list.text(v2.title_with_app)
                    footerWithApp = try list.text(v2.footer_with_app)
                }
                if hasV3 {
                    let v3 = list.record(index, as: FlashRowActionRecordV3.self)
                    if v3.action_index != UInt32.max {
                        actionIndex = v3.action_index
                    }
                    section = try list.text(v3.section)
                    icon = try list.text(v3.icon)
                    confirmTitle = try list.text(v3.confirm_title)
                    confirmMessage = try list.text(v3.confirm_message)
                    confirmPrimary = try list.text(v3.confirm_primary)
                }
                guard let kind = RowActionKind(rawValue: raw.kind) else { continue }
                let pick: Pick
                if kind == .activate {
                    guard let known = Pick(rawValue: raw.pick) else { continue }
                    pick = known
                } else {
                    pick = .primary
                }
                let shortcut = Shortcut(code: raw.key, modifiers: raw.modifiers)
                out.append(
                    RowAction(
                        kind: kind, pick: pick, shortcut: shortcut, title: try list.text(raw.title),
                        footer: try list.text(raw.footer),
                        namesFrontApp: raw.flags & UInt32(FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP) != 0,
                        isDestructive: raw.flags & UInt32(FLASH_ROW_ACTION_FLAG_DESTRUCTIVE) != 0,
                        whileRunning: raw.flags & UInt32(FLASH_ROW_ACTION_FLAG_WHILE_RUNNING) != 0,
                        isTertiary: raw.flags & UInt32(FLASH_ROW_ACTION_FLAG_TERTIARY) != 0,
                        isInSublist: raw.flags & UInt32(FLASH_ROW_ACTION_FLAG_IN_SUBLIST) != 0,
                        titleWithApp: titleWithApp, footerWithApp: footerWithApp,
                        actionIndex: actionIndex, section: section, icon: icon,
                        confirmTitle: confirmTitle, confirmMessage: confirmMessage,
                        confirmPrimary: confirmPrimary))
            }
            return out
        }
    }

    /// Every shortcut the row-action lists use that carries a modifier, once each, sorted by combo:
    /// the hotkey recorders refuse these. The lists are fixed, so it works before any search and
    /// records nothing. A key this app does not know is left out.
    public func rowActionShortcuts() throws(FlashError) -> [RowShortcut] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_row_action_shortcuts(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_SHORTCUTS.rawValue, minimumRecordSize: MemoryLayout<FlashShortcutRecord>.size
        ) { (list) throws(FlashError) in
            var out: [RowShortcut] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashShortcutRecord.self)
                guard let shortcut = Shortcut(code: raw.key, modifiers: raw.modifiers) else { continue }
                out.append(RowShortcut(shortcut: shortcut, combo: try list.text(raw.combo)))
            }
            return out
        }
    }
}

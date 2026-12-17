import CFlash
import Darwin
import Dispatch
import Foundation

/// Something the core finished later than the call that caused it.
public enum FlashEvent: Sendable {
    /// A result block; the app owns it, and it is freed when the last reference goes away.
    case results(ResultBlock)
    /// The data under the last search changed; run it again.
    case resultsStale
    /// The settings of `section` changed, by a hand edit of config.toml or `setSetting`.
    case settingsChanged(section: String)
    /// A background error no call returned: a damaged database moved aside, a broken config.toml,
    /// a write that failed.
    case backgroundError(FlashError)
    /// The file index's state or scan counts changed: after start, while a scan runs, at its
    /// end and when the index goes stale.
    case indexProgress(IndexStatus)
    /// The dangling-shortcut counts changed; the first apps sync always sends one.
    case shortcutsDanglingChanged(DanglingShortcuts)
    /// A plugin's run action asked for a follow-up: `.openURL`, `.openFile`, `.revealFile`,
    /// `.copyText`, `.pasteText` or `.setQuery`. Perform it only while the panel shows that
    /// plugin's scope, and drop it otherwise.
    case pluginAction(plugin: String, action: FlashAction, origin: PluginActionOrigin = .scope)
    /// The installed plugins or their states changed: read `plugins()` again.
    case pluginsChanged
    /// A core-managed program run ended.
    case programDone(ProgramDone)
    /// A fetched password or one-time code is ready to copy or failed.
    case secretReady(SecretReady)
    /// Bitwarden's vault lock state or idle deadline changed.
    case vaultState(VaultState)
    /// The Flash account state or record changed; re-read `Core.account()`.
    case accountChanged(notices: AccountNotices)
    /// A plugin declaring secret settings is about to start; answer with `providePluginSecret`.
    case pluginSecretsWanted(plugin: String)
    /// The account sync state, counts, or conflict list changed; re-read `Core.sync()`.
    case syncChanged
    /// Store rows, catalog, or notices changed.
    case storeChanged
    /// One or more installed store plugins were revoked; post one local notification.
    case storeNotice(StoreNoticeEvent)
    /// A form page's errors, suggestions, or submitting state changed; re-read `pageState`.
    case pageState(plugin: String, pageNo: UInt32)
    /// A fetched plugin image finished loading or failed; re-call `pluginImageOpen`.
    case pluginImage(plugin: String, imageRef: String)
    /// A plugin's menu-bar item changed or was toggled; re-read `Core.pluginMenu(plugin:)`.
    case pluginMenuChanged(plugin: String)
    /// A plugin's OAuth state changed; re-read `Core.pluginOAuth(plugin:)`.
    case oauthChanged(plugin: String)
    /// The core wants OCR text read from an image file and returned via `imageTextRecognized`.
    case imageTextWanted(ImageTextRequest)
    /// Calendar accounts, calendars, or cached events changed.
    case calendarChanged(notices: CalendarNotices)
    /// First-party local Markdown notes or Flash tasks changed.
    case notesChanged
    /// A plugin system capability requested an asynchronous OS RPC call.
    case pluginHostCall(PluginHostCallRequest)
    /// A plugin emitted a non-blocking toast or floating HUD notification.
    case pluginToast(PluginToastEvent)
    /// Flash Focus session or category state changed.
    case focusChanged
    /// Offline Dictation history changed.
    case dictationChanged
    /// Flash AI stream, chats, commands, models, or memories changed.
    case aiChanged
    /// Flash MCP Hub gateway, servers, clients, ACL, or live watch changed.
    case mcpChanged
    /// Flash Browser Extension bridge status, connected browsers, or Focus rules changed.
    case browserBridgeChanged
    /// Theme Studio, Root Search Widgets, Encrypted Backups, BYO-Folder Sync, or Cloud E2EE changed.
    case studioChanged
    /// Flash Sparks (Agents) state, runs, stream events, approvals, or automations changed.
    case agentsChanged
}

/// Visual style for a plugin toast notification.
public enum PluginToastStyle: UInt32, Sendable, Equatable {
    case success = 0
    case failure = 1
    case animated = 2
}

/// Payload for `.pluginToast` (`FLASH_EVENT_KIND_PLUGIN_TOAST`).
public struct PluginToastEvent: Sendable, Equatable {
    public let plugin: String
    public let id: String
    public let style: PluginToastStyle
    public let isHud: Bool
    public let title: String
    public let message: String
    public let icon: String

    public init(
        plugin: String, id: String = "", style: PluginToastStyle = .success, isHud: Bool = false,
        title: String, message: String = "", icon: String = ""
    ) {
        self.plugin = plugin
        self.id = id
        self.style = style
        self.isHud = isHud
        self.title = title
        self.message = message
        self.icon = icon
    }
}

// Internal, not private, so the tests can drive the callback with a kind no build sends.
final class HandlerBox: Sendable {
    let handler: @MainActor @Sendable (FlashEvent) -> Void

    init(_ handler: @escaping @MainActor @Sendable (FlashEvent) -> Void) {
        self.handler = handler
    }
}

let eventCallback: @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafeRawPointer?) -> Void = {
    context, kind, payload in
    guard let context else { return }
    // The box stays retained until after flash_core_free, and no callback runs after free returns.
    let handler = Unmanaged<HandlerBox>.fromOpaque(context).takeUnretainedValue().handler
    guard let event = decodeEvent(kind: kind, payload: payload) else { return }
    // One hop to the UI thread. The closure holds the handler and the event, not the box,
    // so a hop still queued after the core is freed touches nothing that was released.
    DispatchQueue.main.async {
        MainActor.assumeIsolated { handler(event) }
    }
}

/// Decodes a C callback payload on the core's thread before hopping to the main actor.
/// Borrowed payloads are copied here and never freed; unknown kinds are ignored without freeing
/// because ownership of future kinds is unknown to this build.
private func decodeEvent(kind: UInt32, payload: UnsafeRawPointer?) -> FlashEvent? {
    switch kind {
    case FLASH_EVENT_KIND_RESULTS_STALE.rawValue:
        return .resultsStale
    case FLASH_EVENT_KIND_PLUGINS_CHANGED.rawValue:
        return .pluginsChanged
    case FLASH_EVENT_KIND_PROGRAM_DONE.rawValue:
        guard let payload else { return nil }
        return .programDone(ProgramDone(copying: payload.assumingMemoryBound(to: FlashProgramDone.self).pointee))
    case FLASH_EVENT_KIND_SECRET_READY.rawValue:
        guard let payload else { return nil }
        return .secretReady(SecretReady(copying: payload.assumingMemoryBound(to: FlashSecretReady.self).pointee))
    case FLASH_EVENT_KIND_VAULT_STATE.rawValue:
        guard let payload else { return nil }
        return .vaultState(VaultState(copying: payload.assumingMemoryBound(to: FlashVaultState.self).pointee))
    case FLASH_EVENT_KIND_ACCOUNT_CHANGED.rawValue:
        guard let payload else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashAccountChange.self).pointee
        return .accountChanged(notices: AccountNotices(rawValue: raw.notices))
    case FLASH_EVENT_KIND_CALENDAR_CHANGED.rawValue:
        guard let payload else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashCalendarChange.self).pointee
        return .calendarChanged(notices: CalendarNotices(rawValue: raw.notices))
    case FLASH_EVENT_KIND_NOTES_CHANGED.rawValue:
        return .notesChanged
    case FLASH_EVENT_KIND_FOCUS_CHANGED.rawValue:
        return .focusChanged
    case FLASH_EVENT_KIND_DICTATION_CHANGED.rawValue:
        return .dictationChanged
    case FLASH_EVENT_KIND_AI_CHANGED.rawValue:
        return .aiChanged
    case FLASH_EVENT_KIND_MCP_CHANGED.rawValue:
        return .mcpChanged
    case FLASH_EVENT_KIND_BROWSER_BRIDGE_CHANGED.rawValue:
        return .browserBridgeChanged
    case FLASH_EVENT_KIND_STUDIO_CHANGED.rawValue:
        return .studioChanged
    case FLASH_EVENT_KIND_AGENTS_CHANGED.rawValue:
        return .agentsChanged
    case FLASH_EVENT_KIND_PLUGIN_HOST_CALL.rawValue:
        guard let payload else { return nil }
        let structSize = payload.load(as: UInt32.self)
        guard structSize >= UInt32(MemoryLayout<FlashPluginHostCallEvent>.size) else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashPluginHostCallEvent.self).pointee
        guard let op = PluginHostOp(rawValue: raw.op_kind) else { return nil }
        return .pluginHostCall(
            PluginHostCallRequest(
                reqID: raw.req_id,
                op: op,
                pluginID: string(raw.plugin_id),
                payload: string(raw.payload)
            )
        )
    case FLASH_EVENT_KIND_PLUGIN_TOAST.rawValue:
        guard let payload else { return nil }
        let structSize = payload.load(as: UInt32.self)
        guard structSize >= UInt32(MemoryLayout<FlashPluginToastEvent>.size) else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashPluginToastEvent.self).pointee
        let style = PluginToastStyle(rawValue: raw.style) ?? .success
        return .pluginToast(
            PluginToastEvent(
                plugin: string(raw.plugin),
                id: string(raw.id),
                style: style,
                isHud: raw.is_hud != 0,
                title: string(raw.title),
                message: string(raw.message),
                icon: string(raw.icon)
            )
        )
    case FLASH_EVENT_KIND_SYNC_CHANGED.rawValue:
        return .syncChanged
    case FLASH_EVENT_KIND_SETTINGS_CHANGED.rawValue:
        guard let payload else { return nil }
        return .settingsChanged(section: string(payload.assumingMemoryBound(to: FlashStr.self).pointee))
    case FLASH_EVENT_KIND_PLUGIN_SECRETS_WANTED.rawValue:
        guard let payload else { return nil }
        return .pluginSecretsWanted(plugin: string(payload.assumingMemoryBound(to: FlashStr.self).pointee))
    case FLASH_EVENT_KIND_STORE_CHANGED.rawValue:
        return .storeChanged
    case FLASH_EVENT_KIND_STORE_NOTICE.rawValue:
        guard let payload else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashStoreNoticeEvent.self).pointee
        return .storeNotice(StoreNoticeEvent(copying: raw))
    case FLASH_EVENT_KIND_PAGE_STATE.rawValue:
        guard let payload else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashPageEvent.self).pointee
        return .pageState(plugin: string(raw.plugin), pageNo: raw.page_no)
    case FLASH_EVENT_KIND_PLUGIN_IMAGE.rawValue:
        guard let payload else { return nil }
        let raw = payload.assumingMemoryBound(to: FlashImageEvent.self).pointee
        return .pluginImage(plugin: string(raw.plugin), imageRef: string(raw.image_ref))
    case FLASH_EVENT_KIND_PLUGIN_MENU_CHANGED.rawValue:
        guard let payload else { return nil }
        return .pluginMenuChanged(plugin: string(payload.assumingMemoryBound(to: FlashStr.self).pointee))
    case FLASH_EVENT_KIND_OAUTH_CHANGED.rawValue:
        guard let payload else { return nil }
        return .oauthChanged(plugin: string(payload.assumingMemoryBound(to: FlashStr.self).pointee))
    case FLASH_EVENT_KIND_IMAGE_TEXT_WANTED.rawValue:
        guard let payload else { return nil }
        let structSize = payload.load(as: UInt32.self)
        let purposeOff = MemoryLayout<FlashImageTextRequest>.offset(of: \.purpose)!
        let idOff = MemoryLayout<FlashImageTextRequest>.offset(of: \.request_id)!
        let pathOff = MemoryLayout<FlashImageTextRequest>.offset(of: \.path)!
        let levelOff = MemoryLayout<FlashImageTextRequest>.offset(of: \.level)!
        guard structSize >= UInt32(levelOff) else { return nil }
        guard let purpose = ImageTextPurpose(rawValue: payload.load(fromByteOffset: purposeOff, as: UInt32.self)) else {
            return nil
        }
        let requestID = payload.load(fromByteOffset: idOff, as: UInt64.self)
        let rawPath = payload.load(fromByteOffset: pathOff, as: FlashStr.self)
        let level: ImageTextLevel =
            structSize >= UInt32(MemoryLayout<FlashImageTextRequest>.size)
            ? (ImageTextLevel(rawValue: payload.load(fromByteOffset: levelOff, as: UInt32.self)) ?? .accurate)
            : .accurate
        return .imageTextWanted(
            ImageTextRequest(purpose: purpose, requestID: requestID, path: string(rawPath), level: level))
    case FLASH_EVENT_KIND_INDEX_PROGRESS.rawValue:
        guard let payload else { return nil }
        return .indexProgress(IndexStatus(copying: payload.assumingMemoryBound(to: FlashIndexStatus.self).pointee))
    case FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED.rawValue:
        guard let payload else { return nil }
        let counts = DanglingShortcuts(copying: payload.assumingMemoryBound(to: FlashShortcutsDangling.self).pointee)
        return .shortcutsDanglingChanged(counts)
    case FLASH_EVENT_KIND_PLUGIN_ACTION.rawValue:
        guard let payload else { return nil }
        let structSize = payload.load(as: UInt32.self)
        let pluginOff = MemoryLayout<FlashPluginActionEvent>.offset(of: \.plugin)!
        let actionOff = MemoryLayout<FlashPluginActionEvent>.offset(of: \.action)!
        let originOff = MemoryLayout<FlashPluginActionEvent>.offset(of: \.origin)!
        guard structSize >= UInt32(originOff) else { return nil }
        let rawPlugin = payload.load(fromByteOffset: pluginOff, as: FlashStr.self)
        let rawAction = payload.load(fromByteOffset: actionOff, as: CFlash.FlashAction.self)
        // An action kind this build does not know is dropped like an unknown event.
        guard let action = try? FlashAction(copying: rawAction) else { return nil }
        let origin: PluginActionOrigin =
            structSize >= UInt32(MemoryLayout<FlashPluginActionEvent>.size)
            ? (PluginActionOrigin(rawValue: payload.load(fromByteOffset: originOff, as: UInt32.self)) ?? .scope)
            : .scope
        return .pluginAction(plugin: string(rawPlugin), action: action, origin: origin)
    case FLASH_EVENT_KIND_ERROR.rawValue:
        guard let payload else { return nil }
        return .backgroundError(FlashError(copying: payload.assumingMemoryBound(to: CFlash.FlashError.self)))
    case FLASH_EVENT_KIND_RESULTS.rawValue:
        guard let payload else { return nil }
        let native = UnsafeMutablePointer(mutating: payload.assumingMemoryBound(to: FlashResultHeader.self))
        guard let block = try? ResultBlock(taking: native, offMainThread: pthread_main_np() == 0) else { return nil }
        return .results(block)
    default:
        return nil
    }
}

/// The decimal separator the calculator uses. The core never reads the OS locale itself.
public enum DecimalSeparator: Sendable {
    case dot
    case comma

    /// `.comma` when the current locale writes decimals with a comma, else `.dot`.
    public static var current: DecimalSeparator {
        Locale.current.decimalSeparator == "," ? .comma : .dot
    }

    var native: UInt32 {
        switch self {
        case .dot: return UInt32(UInt8(ascii: "."))
        case .comma: return UInt32(UInt8(ascii: ","))
        }
    }
}

/// The core handle.
///
/// `@unchecked Sendable` is sound because every bridge function is thread-safe on one handle;
/// the only exception, `flash_core_free`, runs in `deinit`, when no other reference exists.
public final class Core: @unchecked Sendable {
    /// Opt-in core features enabled at start-up (`FLASH_CONFIG_FLAG_*` and `FLASH_CONFIG_FLAG2_*` bits).
    public struct Features: OptionSet, Sendable, Equatable {
        /// Primary 64-bit feature flags written to `FlashConfig.flags`.
        public let rawValue: UInt64
        /// Extension 64-bit feature flags written to `FlashConfig.flags2`.
        public let flags2: UInt64

        public init() {
            rawValue = 0
            flags2 = 0
        }

        public init(rawValue: UInt64) {
            self.rawValue = rawValue
            flags2 = 0
        }

        public init(flags: UInt64 = 0, flags2: UInt64 = 0) {
            rawValue = flags
            self.flags2 = flags2
        }

        public var isEmpty: Bool { rawValue == 0 && flags2 == 0 }

        public static func == (lhs: Features, rhs: Features) -> Bool {
            lhs.rawValue == rhs.rawValue && lhs.flags2 == rhs.flags2
        }

        public func contains(_ member: Features) -> Bool {
            (rawValue & member.rawValue) == member.rawValue
                && (flags2 & member.flags2) == member.flags2
        }

        public func union(_ other: Features) -> Features {
            Features(flags: rawValue | other.rawValue, flags2: flags2 | other.flags2)
        }

        public func intersection(_ other: Features) -> Features {
            Features(flags: rawValue & other.rawValue, flags2: flags2 & other.flags2)
        }

        public func symmetricDifference(_ other: Features) -> Features {
            Features(flags: rawValue ^ other.rawValue, flags2: flags2 ^ other.flags2)
        }

        public mutating func formUnion(_ other: Features) { self = union(other) }
        public mutating func formIntersection(_ other: Features) { self = intersection(other) }
        public mutating func formSymmetricDifference(_ other: Features) {
            self = symmetricDifference(other)
        }

        @discardableResult
        public mutating func insert(_ newMember: Features) -> (
            inserted: Bool, memberAfterInsert: Features
        ) {
            let old = self
            formUnion(newMember)
            return (old != self, newMember)
        }

        @discardableResult
        public mutating func remove(_ member: Features) -> Features? {
            let removed = intersection(member)
            guard !removed.isEmpty else { return nil }
            self = Features(flags: rawValue & ~member.rawValue, flags2: flags2 & ~member.flags2)
            return removed
        }

        @discardableResult
        public mutating func update(with newMember: Features) -> Features? {
            let previous = intersection(newMember)
            formUnion(newMember)
            return previous.isEmpty ? nil : previous
        }

        public static let fallbacks = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_FALLBACKS))
        public static let seedWebSearches = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES))
        public static let appActions = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_APP_ACTIONS))
        public static let fileActions = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_FILE_ACTIONS))
        public static let clipActions = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CLIP_ACTIONS))
        public static let mediaCommands = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_MEDIA_COMMANDS))
        public static let appCommands = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_APP_COMMANDS))
        public static let hiddenFilesCommand = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND))
        public static let settingsPanes = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SETTINGS_PANES))
        public static let appleShortcuts = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_APPLE_SHORTCUTS))
        public static let processes = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_PROCESSES))
        public static let audioDevices = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_AUDIO_DEVICES))
        public static let timers = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_TIMERS))
        public static let selectedText = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SELECTED_TEXT))
        public static let windows = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_WINDOWS))
        public static let windowLayouts = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_WINDOW_LAYOUTS))
        public static let rowControls = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_ROW_CONTROLS))
        public static let devTools = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_DEV_TOOLS))
        public static let colorPicker = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_COLOR_PICKER))
        public static let openWindows = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_OPEN_WINDOWS))
        public static let tertiaryKey = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_TERTIARY_KEY))
        public static let snippetTemplates = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES))
        public static let menuItems = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_MENU_ITEMS))
        public static let linkEntries = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_LINK_ENTRIES))
        public static let lookups = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_LOOKUPS))
        public static let calculatorHistory = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CALC_HISTORY))
        public static let integrations = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_INTEGRATIONS))
        public static let shell = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SHELL))
        public static let terminals = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_TERMINALS))
        public static let packages = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_PACKAGES))
        public static let onePassword = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_ONEPASSWORD))
        public static let bitwarden = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_BITWARDEN))
        public static let textRecords = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_TEXT_RECORDS))
        public static let snippetExpansionModes = Features(
            rawValue: UInt64(FLASH_CONFIG_FLAG_SNIPPET_EXPANSION_MODES))
        public static let arguments = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_ARGUMENTS))
        public static let clipTools = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CLIP_TOOLS))
        public static let qrDecode = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_QR_DECODE))
        public static let qrCodes = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_QR_CODES))
        public static let monitor = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_MONITOR))
        public static let ipAddresses = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_IP_ADDRESSES))
        public static let speedTest = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SPEED_TEST))
        public static let bluetooth = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_BLUETOOTH))
        public static let wifi = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_WIFI))
        public static let darkModeCommand = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_DARK_MODE_COMMAND))
        public static let pluginSecrets = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_PLUGIN_SECRETS))
        public static let sync = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SYNC))
        public static let store = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_STORE))
        public static let pluginViews = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_PLUGIN_VIEWS))
        public static let fileSelection = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_FILE_SELECTION))
        public static let rates = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_RATES))
        /// Plugin menu-bar items, persistence, and activation.
        public static let pluginMenuBar = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_PLUGIN_MENU_BAR))
        /// Create Plugin command and templates scope in developer mode.
        public static let createPlugin = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CREATE_PLUGIN))
        public static let frontTab = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_FRONT_TAB))
        public static let nowPlaying = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_NOW_PLAYING))
        /// Search Browser History and Search Bookmarks scopes and commands.
        public static let browsers = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_BROWSERS))
        /// Search Tabs command, BrowserTabs scope, and tab feed.
        public static let browserTabs = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_BROWSER_TABS))
        public static let webPanel = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_WEB_PANEL))
        /// Plugin OAuth sign-in (`pluginOAuth`, `signInPlugin`, `signOutPlugin`, `.oauthChanged`).
        public static let pluginOAuth = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_PLUGIN_OAUTH))
        /// Screenshots scope and Paste/Copy Latest Screenshot commands.
        public static let screenshots = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_SCREENSHOTS))
        /// Screen Capture commands (`capture.*`), `capture:*` runs, and image text requests (macOS).
        public static let capture = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CAPTURE))
        public static let textInImages = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_TEXT_IN_IMAGES))
        /// Native Calendar accounts, Up Next, My Schedule, and event cache.
        public static let calendar = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CALENDAR))
        /// Search Contacts command, Contacts scope, and contact value rows (macOS).
        public static let contacts = Features(rawValue: UInt64(FLASH_CONFIG_FLAG_CONTACTS))
        /// Search Reminders and Add Reminder commands, Reminders scopes, and reminder rows (macOS).
        public static let reminders = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_REMINDERS))
        /// Search Apple Notes / Search OneNote command and `.appNotes` scope.
        public static let appNotes = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_APP_NOTES))
        /// Create Apple Note / Create Note command, `.appNoteCreate` scope, create tail row, and
        /// `commands:app_notes.create` fallback; requires `.appNotes`.
        public static let appNoteCreate = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_APP_NOTE_CREATE))
        /// Search Emoji command and `.emoji` scope.
        public static let emoji = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_EMOJI))
        /// Built-in `!bang` shortcuts, Downloads/Recent Files scopes, and Clean Keyboard command.
        public static let smallWins = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_SMALL_WINS))
        /// First-party floating Markdown Notes and Flash Tasks (`Scope::FlashNotes`,
        /// `Scope::FlashTasks`, `flash_notes_*`, `flash_tasks_*`).
        public static let notes = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_NOTES))
        /// Folder Drill-Down, Large & Old Files, Git Repos, SSH Hosts, and Cron & Regex Tester.
        public static let pack16A = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_A))
        /// Core & OS system capability bridges for plugins (`api >= 1.9`, `permissions.system`).
        public static let pluginCoreCaps = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PLUGIN_CORE_CAPS))
        /// Multi-command plugins (`api >= 1.11`, `commands[]`, inline args, intervals, fallbacks).
        public static let pluginCommands = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PLUGIN_COMMANDS))
        /// Rich plugin UI surfaces (`api >= 1.12`: split view, sections, dropdown, pagination, toast/HUD, V3 actions).
        public static let pluginRichUI = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PLUGIN_RICH_UI))
        /// API 1.14 composable native visual primitives (gauges, ranges, compass, contrast, Bento placement).
        public static let pluginVisuals = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PLUGIN_VISUALS))
        /// Pack-16B File Buffer and Batch Rename (`Scope::FileBuffer`, `Scope::BatchRename`).
        public static let pack16B = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_B))
        /// Local Docker Control and RAM-only Paste Stack (`FLASH_CONFIG_FLAG2_PACK16_C`).
        public static let pack16C = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_C))
        /// Pack-16D Workspaces scene launcher (`Scope::Workspaces`).
        public static let pack16D = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_D))
        /// Pack-16E App Shortcut Cheatsheet and offline 2FA / OTP (`Scope::ShortcutCheatsheet`, `Scope::Otp`).
        public static let pack16E = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_E))
        /// Floating Web Docs and Hyper Key (`FLASH_CONFIG_FLAG2_PACK16_F`).
        public static let pack16F = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_F))
        /// Pack-16G Fast Image Tools (`Scope::ImageTools`, `FLASH_CONFIG_FLAG2_PACK16_G`).
        public static let pack16G = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK16_G))
        /// Disk Space Map & Dev Cache Hunter and File Integrity & Hash Verifier (`FLASH_CONFIG_FLAG2_PACK36_A`).
        public static let pack36A = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK36_A))
        /// Rule-based Folder Automation and LAN Drop (`FLASH_CONFIG_FLAG2_PACK36_B`).
        public static let pack36B = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK36_B))
        /// Hosts & Local DNS Profiles and Env & PATH Inspector (`FLASH_CONFIG_FLAG2_PACK36_C`).
        public static let pack36C = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK36_C))
        /// Duplicate File Finder and One-Click Desktop Tidy (`FLASH_CONFIG_FLAG2_PACK30_A`).
        public static let pack30A = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK30_A))
        /// Startup & Background Services Inspector and Universal Archive Inspector (`FLASH_CONFIG_FLAG2_PACK36_D`).
        public static let pack36D = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK36_D))
        /// App Leftover Inspector and Local X.509 Certificate Inspector (`FLASH_CONFIG_FLAG2_PACK36_E`).
        public static let pack36E = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK36_E))
        /// Project Folder Template Scaffolder and Offline Password Entropy Auditor (`FLASH_CONFIG_FLAG2_PACK30_B`).
        public static let pack30B = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK30_B))
        /// Folder Diff & BLAKE3 Content Compare and Composable Offline .gitignore Generator (`FLASH_CONFIG_FLAG2_PACK36_F`).
        public static let pack36F = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK36_F))
        /// Offline Markdown Table/TOC/Links Formatter and IPv4/IPv6 CIDR Subnet Calculator (`FLASH_CONFIG_FLAG2_PACK30_C`).
        public static let pack30C = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK30_C))
        /// Offline .env Diff Validator and Offline HTTP/cURL Inspector (`FLASH_CONFIG_FLAG2_PACK30_D`).
        public static let pack30D = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_PACK30_D))
        /// Searchable launcher commands for native host overlay & utility tools (`FLASH_CONFIG_FLAG2_HOST_TOOLS`).
        public static let hostTools = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_HOST_TOOLS))
        /// Flash Sparks autonomous multi-agent coding workspace (`FLASH_CONFIG_FLAG2_AGENTS`).
        public static let agents = Features(flags2: UInt64(FLASH_CONFIG_FLAG2_AGENTS))
    }

    let handle: OpaquePointer
    private let box: Unmanaged<HandlerBox>
    private let hostBox: Unmanaged<HostServicesBox>?

    /// Creates a core that keeps its data in `dataDirectory` and delivers events on the main actor.
    /// `decimalSeparator` is what the calculator reads and writes; it defaults to the user's locale.
    /// `features` turns on opt-in core capabilities that this app can perform.
    public init(
        dataDirectory: URL, decimalSeparator: DecimalSeparator = .current,
        fallbacks: Bool = false, seedWebSearches: Bool = false,
        features: Features = [],
        boxHelper: URL? = nil,
        randomKey: [UInt8] = [],
        hostServices: CoreHostServices? = nil,
        onEvent: @escaping @MainActor @Sendable (FlashEvent) -> Void
    ) throws(FlashError) {
        if !randomKey.isEmpty && randomKey.count != 32 {
            throw FlashError(kind: .invalidArgument, message: "randomKey must be 32 bytes")
        }
        let box = Unmanaged.passRetained(HandlerBox(onEvent))
        let hostBox = hostServices.map { Unmanaged.passRetained(HostServicesBox($0)) }
        var path = dataDirectory.path(percentEncoded: false)
        var helperPath = boxHelper?.path(percentEncoded: false) ?? ""
        var created: OpaquePointer?
        let flags =
            features.rawValue
            | (fallbacks ? UInt64(FLASH_CONFIG_FLAG_FALLBACKS) : 0)
            | (seedWebSearches ? UInt64(FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES) : 0)
        do {
            try path.withTypedUTF8 { (dir) throws(FlashError) in
                try helperPath.withTypedUTF8 { (helper) throws(FlashError) in
                    var config = FlashConfig()
                    config.struct_size = UInt32(MemoryLayout<FlashConfig>.size)
                    config.data_dir = FlashStr(ptr: dir.baseAddress, len: dir.count)
                    config.callback = eventCallback
                    config.ctx = box.toOpaque()
                    config.decimal_separator = decimalSeparator.native
                    config.flags = flags
                    config.flags2 = features.flags2
                    config.box_helper = FlashStr(ptr: helper.baseAddress, len: helper.count)
                    if randomKey.count == 32 {
                        withUnsafeMutableBytes(of: &config.random_key) { dst in
                            randomKey.withUnsafeBytes { src in dst.copyMemory(from: src) }
                        }
                    }
                    if let hostBox {
                        var table = hostBox.takeUnretainedValue().makeNativeTable(pointer: hostBox.toOpaque())
                        try withUnsafePointer(to: &table) { (tablePtr) throws(FlashError) in
                            config.host_services = tablePtr
                            try check { flash_core_new(&config, &created, $0) }
                        }
                    } else {
                        try check { flash_core_new(&config, &created, $0) }
                    }
                }
            }
        } catch {
            box.release()
            hostBox?.release()
            throw error
        }
        guard let created else {
            box.release()
            hostBox?.release()
            throw FlashError(kind: .internal, message: "flash_core_new returned no handle")
        }
        self.handle = created
        self.box = box
        self.hostBox = hostBox
    }

    deinit {
        // Free first: it joins the core threads and drains in-flight host calls, so neither
        // callback can touch either box afterwards.
        flash_core_free(handle)
        box.release()
        hostBox?.release()
    }

    func testDummyResults() throws(FlashError) -> ResultBlock {
        var block: UnsafeMutablePointer<FlashResultHeader>?
        try check { flash_test_dummy_results(handle, &block, $0) }
        guard let block else {
            throw FlashError(kind: .internal, message: "flash_test_dummy_results returned no block")
        }
        return try ResultBlock(taking: block, offMainThread: false)
    }

    func testFireEvent() throws(FlashError) {
        try check { flash_test_fire_event(handle, $0) }
    }
}

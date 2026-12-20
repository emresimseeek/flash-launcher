import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// Records every call; scripted failures and activation answers.
final class FakeCore: CoreClient {
    struct State {
        var searches: [String] = []
        var syncs: [[AppRecord]] = []
        var changes: [(added: [AppRecord], removed: [String])] = []
        var failNextApps = 0
        var nextQueryNo: UInt64 = 0
        var activations: [(queryNo: UInt64, blockNo: UInt64, row: UInt32)] = []
        /// The pick of each activation, in the same order.
        var picks: [Pick] = []
        var answers: [Result<FlashAction, FlashError>] = []
        var settings: [String: String] = ["commands.launcher_hotkey": "\"alt+Space\""]
        var held: [String: AppRecord] = [:]
        /// The ids as the real core keeps them: matched exactly, never case-folded (apps.rs `changed`).
        var exact: Set<String> = []
        var homeCalls = 0
        /// Empty-window blocks number from here, so the search numbers the older tests deliver
        /// against stay 1, 2, 3 whatever shows came first. Only equality and order within one
        /// kind matter to the session.
        var nextHomeNo: UInt64 = 1_000_000
        var homeRows: [ResultRow] = [ResultRow(title: "Flash Settings", iconKey: "flash.settings", kind: 2)]
        var homeSections = HomeSections(flashRows: 1, pinned: 0, suggested: 0)
        /// The parts each search block reports, by block number. A block not listed reports
        /// results -1, which the session refuses as parts that do not add up, so it takes the path
        /// of a block without parts (its rows under one Results label).
        var blockSections: [UInt64: BlockSections] = [:]
        /// Block numbers whose parts the core no longer has (a superseded block).
        var goneBlocks: Set<UInt64> = []
        var blockSectionCalls = 0
        var fallbackEntries: [FallbackEntry] = [
            FallbackEntry(itemKey: "commands:files.search", title: "Search Files", kind: 2, hidden: false),
            FallbackEntry(itemKey: "commands:clipboard.history", title: "Clipboard History", kind: 2, hidden: false),
        ]
        var homeRequests: [HomeRequest] = []
        var homeFailures: [FlashError] = []
        var clipPayloads: [String: ClipPayload] = [:]
        var clipPayloadOnMainThread: Bool?
        /// Rows of the next home builds, one entry per build; `homeRows` once it runs out.
        var nextHomeRows: [[ResultRow]] = []
        var itemKeys: [String] = []
        /// Per-block item keys; when present for `blockNo`, takes precedence over `itemKeys`.
        var keysByBlock: [UInt64: [String]] = [:]
        /// Block numbers whose `rowItemKey` throws `.notFound` (expired or replaced block).
        var unresolvedBlocks: Set<UInt64> = []
        var rowKeyCalls = 0
        var rowKeyFailure: FlashError?
        var clipboardSearches: [String] = []
        var clipboardKindFilters: [ClipKinds] = []
        var clipboardTagFilters: [String] = []
        var pinnedClipCalls: [(id: String, pinned: Bool)] = []
        var clearClipModes: [ClipClear] = []
        var setSettings: [(String, String)] = []
        var pluginSettingsById: [String: [PluginSetting]] = [:]
        var storeDetailsByKey: [String: [StoreDetailLine]] = [:]
        var ratesStatusValue = RatesStatus(flags: [.online, .hostServices], fiatDate: 0)
        var savedRatesKeys: [(key: String?, offMainThread: Bool)] = []
        var ratesStatusCallsOffMain = 0
        var pluginEntriesById: [String: [PluginEntry]] = [:]
        var pluginReviewItems: [PluginReviewItem] = []
        var pluginGitFetchResult = ""
        var pluginGitFetchHook: (@Sendable (String) throws(FlashError) -> String)?
        var pluginSettingWrites: [(id: String, key: String, value: String)] = []
        var pluginSecretsProvided: [(id: String, key: String, value: String)] = []
        var pluginApprovals: [(folder: String, hash: String)] = []
        /// Every `editFallback` call that was not refused, in order.
        var fallbackEdits: [(String, FallbackEdit)] = []
        var pins: [String] = []
        var hidden: [String] = []
        var disabledItems: [DisabledItem] = []
        var rootSources: [RootSource] = []
        var disabledCalls: [String] = []
        var enabledCalls: [String] = []
        var forgottenKeys: [String] = []
        var queryHistoryEntries: [String] = []
        var queryHistoryCalls = 0
        var localeCalls: [(timeZone: String?, hourCycle: HourCycle)] = []
        var scopeLeftCalls: [SearchScope] = []
        var projectsSupplyCalls: [(ProjectSource, [String])] = []
        var bookmarksSupplyCalls: [(BookmarkSource, [BookmarkRecord])] = []
        var bookmarksSupplyOnMainThread: [Bool] = []
        var browserTabsCalls: [([BrowserTabRecord], [BrowserStateRecord])] = []
        var screenshotFeeds: [[ScreenshotRecord]] = []
        var screenshotFeedsOnMainThread: [Bool] = []
        var onSetScreenshots: (@Sendable ([ScreenshotRecord]) -> Void)?
        var contactFeeds: [[ContactRecord]] = []
        var onSetContacts: (@Sendable ([ContactRecord]) -> Void)?
        var reminderFeeds: [ReminderFeed] = []
        var onSetReminders: (@Sendable (ReminderFeed) -> Void)?
        var appNoteFeeds: [AppNoteFeed] = []
        var onSetAppNotes: (@Sendable (AppNoteFeed) -> Void)?
        var screenshotLatestCalls: [(records: [ScreenshotRecord], arg: String)] = []
        var screenshotLatestAnswer: Result<FlashAction, FlashError> = .failure(
            FlashError(kind: .notFound, message: "no screenshots found"))
        var pinCalls: [(String, UInt32)] = []
        var hotkeyList: [(combo: String, itemKey: String)] = []
        var aliasList: [(alias: String, itemKey: String)] = []
        var quicklinkList: [Quicklink] = []
        var firedAnswers: [Result<FlashAction, FlashError>] = []
        var cleared = 0
        var failNextWrite: FlashError?
        var calls: [String] = []
        var keys: [KeyEvent] = []
        /// The thread of every key call, to prove there is only one.
        var keyThreads: Set<String> = []
        var keyAnswers: [String: KeyDecision] = [:]
        var copies: [(content: ClipContent, sourceApp: String?)] = []
        var deletedClips: [String] = []
        var clearedClips = 0
        var deletedCalcHistoryKeys: [String] = []
        var clearedCalcHistory = 0
        var clearCalcHistoryResult: UInt64 = 0
        var snippetEntries: [Snippet] = []
        var descriptors: [SettingDescriptor] = [
            SettingDescriptor(key: "commands.launcher_hotkey", kind: .string, defaultValue: "\"alt+Space\""),
            SettingDescriptor(key: "ui.appearance", kind: .string, defaultValue: "\"system\""),
            SettingDescriptor(key: "ui.window_mode", kind: .string, defaultValue: "\"expanded\""),
            SettingDescriptor(key: "ui.theme", kind: .string, defaultValue: "\"default\""),
            SettingDescriptor(key: "ui.accent", kind: .string, defaultValue: "\"default\""),
            SettingDescriptor(key: "ui.window_size", kind: .string, defaultValue: "\"default\""),
            SettingDescriptor(key: "emoji.skin_tone", kind: .string, defaultValue: "\"default\""),
            SettingDescriptor(key: "ui.suggestions", kind: .bool, defaultValue: "true"),
            SettingDescriptor(key: "ui.suggestion_count", kind: .integer, defaultValue: "6"),
            SettingDescriptor(key: "core.learning", kind: .bool, defaultValue: "true"),
            SettingDescriptor(key: "core.developer_mode", kind: .bool, defaultValue: "false"),
            SettingDescriptor(key: "calculator.decimal_separator", kind: .string, defaultValue: "\"auto\""),
            SettingDescriptor(key: "launcher.navigation_keys", kind: .string, defaultValue: "\"standard\""),
        ]
        var nextSnippetID: Int64 = 1
        var snippetRefusal: FlashError?
        /// Scripted action lists by item key, never a copy of the core's table:
        /// `scriptedListsMatchTheCore` holds each `Scripted` list to the real core.
        var rowActions: [String: [RowAction]] = [:]
        var rowActionCalls = 0
        /// The block and row of every `rowActions` call, in order.
        var rowActionRefs: [(queryNo: UInt64, blockNo: UInt64, row: UInt32)] = []
        var commands: [CommandEntry] = Scripted.commands
        var parsedLinks: [String: Result<FlashLink, FlashError>] = [:]
        var linkItems: [String: Result<ResultRow, FlashError>] = [:]
        var formattedLinks: [String: Result<String, FlashError>] = [:]
        var lookupAnswers: [LookupAnswer] = []
        var clearLookupsCount = 0
        var refuseLookupAnswers = 0
        var scopesShown: [SearchScope] = []
        var shellHistoryClearCount = 0
        var accountRecord: AccountRecord = AccountRecord()
        var signInCount = 0
        var signOutCount = 0
        var refreshAccountCount = 0
        var syncRecord: SyncRecord = SyncRecord()
        var syncConflictList: [SyncConflictRecord] = []
        var syncRequests: [SyncRequest] = []
        var pluginOAuthRecord = OAuthGrantRecord()
        var pluginHostReplies: [(reqID: UInt64, status: PluginHostReplyStatus, payload: String)] = []
        var pluginEnvCalls: [PluginEnv] = []
        var pluginSignInCalls: [String] = []
        var pluginSignOutCalls: [String] = []
        var resolvedSyncConflicts: [(id: Int64, action: SyncConflictAction)] = []
        var terminalOpenActionAnswer: FlashAction = .openTerminal(
            terminalID: "terminal", kind: "window", folder: "/tmp", profile: "", command: "")
        var shellFakes: [(Data, Int32)] = []
        var packagesFakes: [Data] = []
        var captureFakes: [Data] = []
        var imageTextAnswers: [(requestID: UInt64, status: ImageTextStatus, text: String)] = []
        var imageTextResult: Result<FlashAction, FlashError> = .success(.none)
        var onImageTextRecognized: (@Sendable () -> Void)?
        var captureRunCalls: [String] = []
        /// Every Focus and dictation command JSON, in order.
        var focusCommands: [String] = []
        var dictationCommands: [String] = []
        /// The reply to `focusStateJSON` and, by `op`, to `focusCommandJSON`; a missing op answers `{}`.
        var focusState = "{\"status\":\"idle\"}"
        var focusReplies: [String: String] = [:]
        var focusFailures: [String: FlashError] = [:]
        var dictationReplies: [String: String] = [:]
        var dictationFormatHandler: (@Sendable (String) -> String)?
        /// Every Flash AI command JSON, in order; replies are scripted per `op` like Focus.
        var aiCommands: [String] = []
        var aiState: String?
        var aiReplies: [String: String] = [:]
        var aiFailures: [String: FlashError] = [:]
        /// Every Flash MCP Hub command JSON, in order; replies are scripted per `op`.
        var mcpCommands: [String] = []
        var mcpState: String?
        var mcpReplies: [String: String] = [:]
        var mcpFailures: [String: FlashError] = [:]
        /// Every Flash Browser Extension command JSON, in order; replies are scripted per `op`.
        var browserCommands: [String] = []
        var browserState: String?
        var browserReplies: [String: String] = [:]
        var browserFailures: [String: FlashError] = [:]
        /// Every M7 Studio command JSON, in order; replies are scripted per `op`.
        var studioCommands: [String] = []
        var studioState: String?
        var studioReplies: [String: String] = [:]
        var studioFailures: [String: FlashError] = [:]
        /// Every M8 Migrator command JSON, in order; replies are scripted per `op`.
        var migratorCommands: [String] = []
        var migratorReplies: [String: String] = [:]
        var migratorFailures: [String: FlashError] = [:]
        /// Scripted `renderQuicklink` results keyed by quicklink id.
        var renderedQuicklinks: [Int64: RenderedQuicklink] = [:]
    }

    let state = Mutex(State())
    let pluginCalls = Mutex(PluginCalls())
    /// Runs inside `activate`, before the answer, on the calling (main) thread.
    let onActivate = Mutex<(@Sendable () -> Void)?>(nil)
    let freed: (@Sendable () -> Void)?

    init(freed: (@Sendable () -> Void)? = nil) {
        self.freed = freed
    }

    deinit {
        freed?()
    }

    func setSetting(_ key: String, _ value: String) throws(FlashError) {
        let failure = state.withLock { state -> FlashError? in
            state.calls.append("setSetting")
            if let failure = state.failNextWrite {
                state.failNextWrite = nil
                return failure
            }
            state.setSettings.append((key, value))
            state.settings[key] = value
            return nil
        }
        if let failure { throw failure }
    }

    func search(_ text: String, scope: SearchScope) throws(FlashError) -> UInt64 {
        try search(text, scope: scope, clipKinds: [])
    }

    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds, tag: String) throws(FlashError) -> UInt64 {
        if scope == .clipboard { state.withLock { $0.clipboardTagFilters.append(tag) } }
        return try search(text, scope: scope, clipKinds: clipKinds)
    }

    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds) throws(FlashError) -> UInt64 {
        state.withLock { state in
            if scope == .clipboard {
                state.clipboardSearches.append(text)
                state.clipboardKindFilters.append(clipKinds)
            } else {
                state.searches.append(text)
            }
            state.nextQueryNo += 1
            return state.nextQueryNo
        }
    }

    func blockSections(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> BlockSections {
        let found = state.withLock { state -> BlockSections? in
            state.blockSectionCalls += 1
            if state.goneBlocks.contains(blockNo) { return nil }
            return state.blockSections[blockNo] ?? BlockSections(results: -1, files: 0, fallbacks: 0)
        }
        guard let found else { throw FlashError(kind: .notFound, message: "block") }
        return found
    }

    func fallbackList() throws(FlashError) -> [FallbackEntry] {
        state.withLock { $0.fallbackEntries }
    }

    func editFallback(_ itemKey: String, _ edit: FallbackEdit) throws(FlashError) {
        let failure = state.withLock { state -> FlashError? in
            state.calls.append("editFallback")
            if let failure = state.failNextWrite {
                state.failNextWrite = nil
                return failure
            }
            state.fallbackEdits.append((itemKey, edit))
            return nil
        }
        if let failure { throw failure }
    }

    @MainActor
    func homeBlock(_ request: HomeRequest) throws(FlashError) -> (any RowBlock, HomeSections) {
        let result = state.withLock { state -> Result<(UInt64, [ResultRow], HomeSections), FlashError> in
            state.homeCalls += 1
            state.homeRequests.append(request)
            state.calls.append("home")
            if !state.homeFailures.isEmpty { return .failure(state.homeFailures.removeFirst()) }
            state.nextHomeNo += 1
            let rows = state.nextHomeRows.isEmpty ? state.homeRows : state.nextHomeRows.removeFirst()
            return .success((state.nextHomeNo, rows, state.homeSections))
        }
        let (queryNo, rows, sections) = try result.get()
        return (FakeBlock(queryNo: queryNo, blockNo: queryNo, rows: rows), sections)
    }

    func rowItemKey(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> String {
        state.withLock { $0.rowKeyCalls += 1 }
        return try itemKey(blockNo: blockNo, row: row)
    }

    private func itemKey(blockNo: UInt64, row: UInt32) throws(FlashError) -> String {
        let result = state.withLock { state -> Result<String, FlashError> in
            if let failure = state.rowKeyFailure { return .failure(failure) }
            if state.unresolvedBlocks.contains(blockNo) {
                return .failure(FlashError(kind: .notFound, message: "row"))
            }
            if let blockKeys = state.keysByBlock[blockNo] {
                return Int(row) < blockKeys.count
                    ? .success(blockKeys[Int(row)]) : .failure(FlashError(kind: .notFound, message: "row"))
            }
            let keys = state.itemKeys
            return Int(row) < keys.count ? .success(keys[Int(row)]) : .success("apps:row\(row)")
        }
        return try result.get()
    }

    func hotkeyFired(_ combo: String) throws(FlashError) -> FlashAction {
        let answer = state.withLock { state -> Result<FlashAction, FlashError> in
            state.calls.append("hotkeyFired")
            return state.firedAnswers.isEmpty ? .success(.none) : state.firedAnswers.removeFirst()
        }
        return try answer.get()
    }

    func setFrontApp(_ id: String) throws(FlashError) {
        state.withLock { $0.calls.append("setFrontApp:\(id)") }
    }

    func setFrontTab(_ tab: TabRecord?) throws(FlashError) {
        state.withLock { $0.calls.append(tab == nil ? "setFrontTab:nil" : "setFrontTab:some") }
    }

    func setNowPlaying(_ records: [TrackRecord]) throws(FlashError) {
        state.withLock { $0.calls.append("setNowPlaying:\(records.count)") }
    }

    func hotkeys() throws(FlashError) -> [(combo: String, itemKey: String)] { state.withLock { $0.hotkeyList } }

    func setHotkey(_ combo: String, for itemKey: String) throws(FlashError) {
        try write("setHotkey") { $0.hotkeyList.append((combo, itemKey)) }
    }

    func removeHotkey(for itemKey: String) throws(FlashError) {
        try write("removeHotkey") { $0.hotkeyList.removeAll { $0.itemKey == itemKey } }
    }

    func aliases() throws(FlashError) -> [(alias: String, itemKey: String)] { state.withLock { $0.aliasList } }

    func addAlias(_ alias: String, for itemKey: String) throws(FlashError) {
        try write("addAlias") { $0.aliasList.append((alias, itemKey)) }
    }

    func removeAlias(_ alias: String) throws(FlashError) {
        try write("removeAlias") { $0.aliasList.removeAll { $0.alias == alias } }
    }

    func quicklinks() throws(FlashError) -> [Quicklink] { state.withLock { $0.quicklinkList } }

    func queryHistory() throws(FlashError) -> [String] {
        state.withLock { state in
            state.queryHistoryCalls += 1
            return state.queryHistoryEntries
        }
    }

    func parseLink(_ url: String) throws(FlashError) -> FlashLink {
        let result = state.withLock { state -> Result<FlashLink, FlashError> in
            state.calls.append("parseLink")
            if let configured = state.parsedLinks[url] { return configured }
            return .failure(FlashError(kind: .invalidArgument, message: "not a Flash link", details: ""))
        }
        return try result.get()
    }

    @MainActor func linkItemRowBlock(itemKey: String, text: String) throws(FlashError) -> any RowBlock {
        let (queryNo, blockNo, result) = state.withLock { state -> (UInt64, UInt64, Result<ResultRow, FlashError>) in
            state.calls.append("linkItemRowBlock")
            state.nextQueryNo += 1
            let q = state.nextQueryNo
            let b = q * 10
            if let configured = state.linkItems[itemKey] {
                return (q, b, configured)
            }
            return (q, b, .failure(FlashError(kind: .notFound, message: "item not found", details: "")))
        }
        let row = try result.get()
        return FakeBlock(queryNo: queryNo, blockNo: blockNo, rows: [row])
    }

    func link(for itemKey: String) throws(FlashError) -> String {
        let result = state.withLock { state -> Result<String, FlashError> in
            state.calls.append("linkFor")
            if let configured = state.formattedLinks[itemKey] { return configured }
            return .success("flash://item/\(itemKey.replacingOccurrences(of: ":", with: "%3A"))")
        }
        return try result.get()
    }

    func addQuicklink(name: String, urlTemplate: String) throws(FlashError) -> Int64 {
        var id: Int64 = 0
        try write("addQuicklink") { state in
            id = Int64(state.quicklinkList.count + 1)
            state.quicklinkList.append(Quicklink(id: id, name: name, urlTemplate: urlTemplate))
        }
        return id
    }

    func updateQuicklink(id: Int64, name: String, urlTemplate: String) throws(FlashError) {
        try write("updateQuicklink") { state in
            if let index = state.quicklinkList.firstIndex(where: { $0.id == id }) {
                state.quicklinkList[index] = Quicklink(id: id, name: name, urlTemplate: urlTemplate)
            }
        }
    }

    func putQuicklink(_ input: QuicklinkInput) throws(FlashError) -> Int64 {
        if input.id == 0 {
            var id: Int64 = 0
            try write("addQuicklink") { state in
                id = Int64(state.quicklinkList.count + 1)
                state.quicklinkList.append(
                    Quicklink(
                        id: id, name: input.name, urlTemplate: input.link, openWith: input.openWith,
                        tags: input.tags, opensInFlash: input.opensInFlash,
                        preferExistingTab: input.preferExistingTab))
            }
            return id
        }
        try write("updateQuicklink") { state in
            if let index = state.quicklinkList.firstIndex(where: { $0.id == input.id }) {
                state.quicklinkList[index] = Quicklink(
                    id: input.id, name: input.name, urlTemplate: input.link, openWith: input.openWith,
                    tags: input.tags, opensInFlash: input.opensInFlash,
                    preferExistingTab: input.preferExistingTab)
            }
        }
        return input.id
    }

    func renderQuicklink(id: Int64, request: SnippetRenderRequest) throws(FlashError) -> RenderedQuicklink {
        let scripted = state.withLock { $0.renderedQuicklinks[id] }
        if let scripted { return scripted }
        throw FlashError(kind: .notFound, message: "quicklink render unavailable")
    }

    func removeQuicklink(id: Int64) throws(FlashError) {
        try write("removeQuicklink") { $0.quicklinkList.removeAll { $0.id == id } }
    }

    func danglingShortcuts() throws(FlashError) -> DanglingShortcuts { DanglingShortcuts(aliases: 0, hotkeys: 0) }

    func clearLearnedHistory() throws(FlashError) {
        try write("clearLearnedHistory") { $0.cleared += 1 }
    }

    func setPin(_ itemKey: String, at position: UInt32) throws(FlashError) {
        try write("setPin") { state in
            state.pinCalls.append((itemKey, position))
            state.pins.removeAll { $0 == itemKey }
            state.pins.insert(itemKey, at: min(Int(position), state.pins.count))
        }
    }

    func removePin(_ itemKey: String) throws(FlashError) {
        try write("removePin") { $0.pins.removeAll { $0 == itemKey } }
    }

    func pins() throws(FlashError) -> [String] { state.withLock { $0.pins } }

    func hideSuggestion(_ itemKey: String) throws(FlashError) {
        try write("hideSuggestion") { $0.hidden.append(itemKey) }
    }

    func unhideAllSuggestions() throws(FlashError) {
        try write("unhideAllSuggestions") { $0.hidden.removeAll() }
    }

    /// Records the key and the thread; answers from `keyAnswers` by the keyword typed so far (the
    /// characters since the last non-character), so a test scripts an expansion by its keyword.
    func keyTyped(_ key: KeyEvent) throws(FlashError) -> KeyDecision {
        let thread = Thread.isMainThread ? "main" : (Thread.current.name ?? "\(ObjectIdentifier(Thread.current))")
        return state.withLock { state in
            state.keys.append(key)
            state.keyThreads.insert(thread)
            var word = ""
            for typed in state.keys.reversed() {
                guard case .character(let scalar) = typed else { break }
                word = String(scalar) + word
            }
            for (keyword, answer) in state.keyAnswers where word.hasSuffix(keyword) {
                if case .character = key { return answer }
            }
            return .none
        }
    }

    func clipboardChanged(_ content: ClipContent, sourceApp: String?) throws(FlashError) {
        state.withLock { $0.copies.append((content, sourceApp)) }
    }

    func settingDescriptors() throws(FlashError) -> [SettingDescriptor] {
        state.withLock { $0.descriptors }
    }

    func clipPayload(id: String) throws(FlashError) -> ClipPayload {
        let onMain = Thread.isMainThread
        let payload = state.withLock {
            $0.clipPayloadOnMainThread = onMain
            return $0.clipPayloads[id]
        }
        guard let payload else {
            throw FlashError(kind: .notFound, message: "clip")
        }
        return payload
    }

    func deleteClip(id: String) throws(FlashError) {
        try write("deleteClip") { $0.deletedClips.append(id) }
    }

    func setClipPinned(id: String, pinned: Bool) throws(FlashError) {
        try write("setClipPinned") { $0.pinnedClipCalls.append((id: id, pinned: pinned)) }
    }

    func clearClips(_ mode: ClipClear) throws(FlashError) -> UInt64 {
        try write("clearClips") {
            $0.clearedClips += 1
            $0.clearClipModes.append(mode)
        }
        return 3
    }

    func deleteCalcHistoryEntry(itemKey: String) throws(FlashError) {
        try write("deleteCalcHistoryEntry") { $0.deletedCalcHistoryKeys.append(itemKey) }
    }

    @discardableResult
    func clearCalcHistory() throws(FlashError) -> UInt64 {
        try write("clearCalcHistory") { $0.clearedCalcHistory += 1 }
        return state.withLock { $0.clearCalcHistoryResult }
    }

    func snippetList() throws(FlashError) -> [Snippet] {
        state.withLock { $0.snippetEntries }
    }

    func addSnippet(name: String, keyword: String, text: String) throws(FlashError) -> Int64 {
        if let refusal = state.withLock({ state -> FlashError? in
            defer { state.snippetRefusal = nil }
            return state.snippetRefusal
        }) {
            throw refusal
        }
        return state.withLock { state in
            let id = state.nextSnippetID
            state.nextSnippetID += 1
            state.snippetEntries.append(Snippet(id: id, name: name, keyword: keyword, text: text))
            state.calls.append("addSnippet")
            return id
        }
    }

    func updateSnippet(id: Int64, name: String, keyword: String, text: String) throws(FlashError) {
        try write("updateSnippet") { state in
            if let index = state.snippetEntries.firstIndex(where: { $0.id == id }) {
                state.snippetEntries[index] = Snippet(id: id, name: name, keyword: keyword, text: text)
            }
        }
    }

    func removeSnippet(id: Int64) throws(FlashError) {
        try write("removeSnippet") { $0.snippetEntries.removeAll { $0.id == id } }
    }

    func commandList() throws(FlashError) -> [CommandEntry] { state.withLock { $0.commands } }

    func rowActionShortcuts() throws(FlashError) -> [RowShortcut] { Scripted.shortcuts }

    /// The scripted list of the row's item key (resolved as `rowItemKey` resolves it); none when
    /// the test scripted none.
    func rowActions(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [RowAction] {
        state.withLock { $0.rowActionRefs.append((queryNo, blockNo, row)) }
        let key = try itemKey(blockNo: blockNo, row: row)
        return state.withLock { state in
            state.rowActionCalls += 1
            return state.rowActions[key] ?? []
        }
    }

    /// What the file calls saw, in order, with the thread each ran on.
    struct FileCalls: Sendable {
        var scans = 0
        var batches: [(changes: [FileChange], cursor: UInt64, onMain: Bool)] = []
        var blocked: [[String]] = []
        var priorities: [IndexPriority] = []
        var order: [String] = []
        var status = IndexStatus(state: .empty)
        /// Every blocked list is refused, as the core refuses one it cannot take.
        var refusesBlocked = false
        /// What `indexRoots()` answers; nil lists the configured roots, each READ.
        var roots: [IndexRoot]?
        var rootCalls = 0
    }

    let files = Mutex(FileCalls())

    func scanFiles() throws(FlashError) {
        files.withLock {
            $0.scans += 1
            $0.order.append("scan")
        }
    }

    func filesChanged(_ changes: [FileChange], cursor: UInt64) throws(FlashError) -> Int {
        let onMain = Thread.isMainThread
        files.withLock {
            $0.batches.append((changes, cursor, onMain))
            $0.order.append("batch")
        }
        return 0
    }

    func indexStatus() throws(FlashError) -> IndexStatus {
        files.withLock { $0.status }
    }

    func indexRoots() throws(FlashError) -> [IndexRoot] {
        let configured = state.withLock { $0.settings["files.roots"] }.flatMap(TomlList.decode) ?? []
        return files.withLock { calls in
            calls.rootCalls += 1
            return calls.roots ?? configured.map { IndexRoot(path: $0, state: .read) }
        }
    }

    func setBlockedPaths(_ paths: [String]) throws(FlashError) {
        let refused = files.withLock { calls -> Bool in
            guard !calls.refusesBlocked else {
                calls.order.append("blocked refused")
                return true
            }
            calls.blocked.append(paths)
            calls.order.append("blocked")
            return false
        }
        if refused { throw FlashError(kind: .invalidArgument, message: "paths.path") }
    }

    func setIndexPriority(_ priority: IndexPriority) throws(FlashError) {
        files.withLock {
            $0.priorities.append(priority)
            $0.order.append("priority")
        }
    }

    private func write(_ name: String, _ change: (inout State) -> Void) throws(FlashError) {
        let failure = state.withLock { state -> FlashError? in
            state.calls.append(name)
            if let failure = state.failNextWrite {
                state.failNextWrite = nil
                return failure
            }
            change(&state)
            return nil
        }
        if let failure { throw failure }
    }

    var homeCalls: Int { state.withLock { $0.homeCalls } }
    var calls: [String] { state.withLock { $0.calls } }

    func setting(_ key: String) throws(FlashError) -> String {
        guard let value = state.withLock({ $0.settings[key] }) else {
            throw FlashError(kind: .notFound, message: "no setting")
        }
        return value
    }

    func appsSync(_ apps: [AppRecord]) throws(FlashError) {
        let fail = state.withLock { state -> Bool in
            if state.failNextApps > 0 {
                state.failNextApps -= 1
                return true
            }
            state.syncs.append(apps)
            state.held = Dictionary(
                apps.map { ($0.stableID.lowercased(), $0) }, uniquingKeysWith: { first, _ in first })
            state.exact = Set(apps.map(\.stableID))
            return false
        }
        if fail { throw FlashError(kind: .databaseBusy, message: "scripted") }
    }

    func appsChanged(added: [AppRecord], removed: [String]) throws(FlashError) {
        let fail = state.withLock { state -> Bool in
            if state.failNextApps > 0 {
                state.failNextApps -= 1
                return true
            }
            state.changes.append((added, removed))
            for id in removed { state.held[id.lowercased()] = nil }
            for record in added { state.held[record.stableID.lowercased()] = record }
            state.exact.subtract(removed)
            state.exact.formUnion(added.map(\.stableID))
            return false
        }
        if fail { throw FlashError(kind: .databaseBusy, message: "scripted") }
    }

    func rootSearch(_ text: String) throws(FlashError) -> UInt64 {
        state.withLock { state in
            state.searches.append(text)
            state.nextQueryNo += 1
            return state.nextQueryNo
        }
    }

    func activate(queryNo: UInt64, blockNo: UInt64, row: UInt32, pick: Pick) throws(FlashError) -> FlashAction {
        onActivate.withLock { $0 }?()
        let answer = state.withLock { state -> Result<FlashAction, FlashError> in
            state.activations.append((queryNo, blockNo, row))
            state.picks.append(pick)
            return state.answers.isEmpty ? .success(.none) : state.answers.removeFirst()
        }
        return try answer.get()
    }

    var searches: [String] { state.withLock { $0.searches } }
    var syncs: [[AppRecord]] { state.withLock { $0.syncs } }
    var changes: [(added: [AppRecord], removed: [String])] { state.withLock { $0.changes } }
    var held: [String: AppRecord] { state.withLock { $0.held } }
    var exactIDs: Set<String> { state.withLock { $0.exact } }

    func disableItem(_ itemKey: String) throws(FlashError) {
        if let err = state.withLock({ state -> FlashError? in
            let e = state.failNextWrite
            state.failNextWrite = nil
            if e == nil {
                state.disabledCalls.append(itemKey)
                if !state.disabledItems.contains(where: { $0.itemKey == itemKey }) {
                    state.disabledItems.append(
                        DisabledItem(itemKey: itemKey, title: itemKey, kind: 0, isMissing: false))
                }
            }
            return e
        }) {
            throw err
        }
    }

    func enableItem(_ itemKey: String) throws(FlashError) {
        if let err = state.withLock({ state -> FlashError? in
            let e = state.failNextWrite
            state.failNextWrite = nil
            if e == nil {
                state.enabledCalls.append(itemKey)
                state.disabledItems.removeAll { $0.itemKey == itemKey }
            }
            return e
        }) {
            throw err
        }
    }

    func disabledItems() throws(FlashError) -> [DisabledItem] {
        state.withLock { $0.disabledItems }
    }

    func rootSources() throws(FlashError) -> [RootSource] {
        state.withLock { state in
            let off = Set((state.settings["root.sources_off"]).flatMap(TomlList.decode) ?? [])
            return state.rootSources.map {
                RootSource(name: $0.name, title: $0.title, isOff: off.contains($0.name) || $0.isOff)
            }
        }
    }

    func forgetRanking(_ itemKey: String) throws(FlashError) {
        if let err = state.withLock({ state -> FlashError? in
            let e = state.failNextWrite
            state.failNextWrite = nil
            if e == nil {
                state.forgottenKeys.append(itemKey)
            }
            return e
        }) {
            throw err
        }
    }
    var localeCalls: [(timeZone: String?, hourCycle: HourCycle)] {
        state.withLock { $0.localeCalls }
    }

    func setLocale(timeZone: String?, hourCycle: HourCycle, currency: String?) throws(FlashError) {
        state.withLock { $0.localeCalls.append((timeZone, hourCycle)) }
    }

    var pluginHostReplies: [(reqID: UInt64, status: PluginHostReplyStatus, payload: String)] {
        state.withLock { $0.pluginHostReplies }
    }

    var pluginEnvCalls: [PluginEnv] {
        state.withLock { $0.pluginEnvCalls }
    }

    func replyPluginHostCall(reqID: UInt64, status: PluginHostReplyStatus, payload: String) throws(FlashError) {
        state.withLock { $0.pluginHostReplies.append((reqID, status, payload)) }
    }

    func setPluginEnv(_ env: PluginEnv) throws(FlashError) {
        state.withLock { $0.pluginEnvCalls.append(env) }
    }

    var ratesStatusValue: RatesStatus {
        get { state.withLock { $0.ratesStatusValue } }
        set { state.withLock { $0.ratesStatusValue = newValue } }
    }
    var savedRatesKeys: [(key: String?, offMainThread: Bool)] {
        state.withLock { $0.savedRatesKeys }
    }
    var ratesStatusCallsOffMain: Int {
        state.withLock { $0.ratesStatusCallsOffMain }
    }

    func ratesStatus() throws(FlashError) -> RatesStatus {
        let offMain = !Thread.isMainThread
        return state.withLock { state in
            if offMain { state.ratesStatusCallsOffMain += 1 }
            return state.ratesStatusValue
        }
    }

    func setRatesKey(_ key: String?) throws(FlashError) {
        let offMain = !Thread.isMainThread
        state.withLock { state in
            state.savedRatesKeys.append((key, offMain))
            if key != nil {
                state.ratesStatusValue = RatesStatus(flags: [.online, .hostServices, .keyStored], fiatDate: 0)
            } else {
                state.ratesStatusValue = RatesStatus(flags: [.online, .hostServices], fiatDate: 0)
            }
        }
    }

    func lookupAnswer(_ answer: LookupAnswer) throws(FlashError) {
        let refused = state.withLock { state -> Bool in
            if state.refuseLookupAnswers > 0 {
                state.refuseLookupAnswers -= 1
                return true
            }
            state.lookupAnswers.append(answer)
            return false
        }
        if refused {
            throw FlashError(kind: .invalidArgument, message: "refused")
        }
    }

    func clearLookups() throws(FlashError) {
        state.withLock { $0.clearLookupsCount += 1 }
    }
    var scopeLeftCalls: [SearchScope] {
        state.withLock { $0.scopeLeftCalls }
    }

    var projectsSupplyCalls: [(ProjectSource, [String])] {
        state.withLock { $0.projectsSupplyCalls }
    }

    var bookmarksSupplyCalls: [(BookmarkSource, [BookmarkRecord])] {
        state.withLock { $0.bookmarksSupplyCalls }
    }

    var bookmarksSupplyOnMainThread: [Bool] {
        state.withLock { $0.bookmarksSupplyOnMainThread }
    }

    var browserTabsCalls: [([BrowserTabRecord], [BrowserStateRecord])] {
        state.withLock { $0.browserTabsCalls }
    }

    func scopeLeft(_ scope: SearchScope) throws(FlashError) {
        state.withLock { $0.scopeLeftCalls.append(scope) }
    }

    func projectsSupply(source: ProjectSource, paths: [String]) throws(FlashError) {
        state.withLock { $0.projectsSupplyCalls.append((source, paths)) }
    }

    func bookmarksSupply(source: BookmarkSource, records: [BookmarkRecord]) throws(FlashError) {
        let onMain = Thread.isMainThread
        state.withLock {
            $0.bookmarksSupplyCalls.append((source, records))
            $0.bookmarksSupplyOnMainThread.append(onMain)
        }
    }

    func setBrowserTabs(tabs: [BrowserTabRecord], states: [BrowserStateRecord]) throws(FlashError) {
        state.withLock { $0.browserTabsCalls.append((tabs, states)) }
    }

    func scopeShown(_ scope: SearchScope) throws(FlashError) {
        state.withLock { $0.scopesShown.append(scope) }
    }

    func clearShellHistory() throws(FlashError) {
        state.withLock { $0.shellHistoryClearCount += 1 }
    }

    func terminalOpenAction(folder: String) throws(FlashError) -> FlashAction {
        state.withLock { $0.terminalOpenActionAnswer }
    }

    func testSetShellFake(_ output: Data, exitCode: Int32) throws(FlashError) {
        state.withLock { $0.shellFakes.append((output, exitCode)) }
    }

    func testSetPackagesFake(_ payload: Data) throws(FlashError) {
        state.withLock { $0.packagesFakes.append(payload) }
    }

    func testSetCaptureFake(_ png: Data) throws(FlashError) {
        state.withLock {
            $0.calls.append("testSetCaptureFake")
            $0.captureFakes.append(png)
        }
    }

    func imageTextRecognized(
        requestID: UInt64,
        status: ImageTextStatus,
        text: String
    ) throws(FlashError) -> FlashAction {
        let (res, hook) = state.withLock { state -> (Result<FlashAction, FlashError>, (@Sendable () -> Void)?) in
            state.calls.append("imageTextRecognized")
            state.imageTextAnswers.append((requestID, status, text))
            return (state.imageTextResult, state.onImageTextRecognized)
        }
        hook?()
        return try res.get()
    }

    func account() throws(FlashError) -> AccountRecord {
        state.withLock { $0.accountRecord }
    }

    func signIn() throws(FlashError) {
        state.withLock { $0.signInCount += 1 }
    }

    func signOut() throws(FlashError) {
        state.withLock { $0.signOutCount += 1 }
    }

    func refreshAccount() throws(FlashError) {
        state.withLock { $0.refreshAccountCount += 1 }
    }

    func sync() throws(FlashError) -> SyncRecord {
        state.withLock { $0.syncRecord }
    }

    func syncConflicts() throws(FlashError) -> [SyncConflictRecord] {
        state.withLock { $0.syncConflictList }
    }

    func requestSync(_ request: SyncRequest) throws(FlashError) {
        state.withLock { $0.syncRequests.append(request) }
    }

    func resolveSyncConflict(id: Int64, action: SyncConflictAction) throws(FlashError) {
        state.withLock { $0.resolvedSyncConflicts.append((id, action)) }
    }

    func testHostServicesRoundtrip() throws(FlashError) {}

    func reviewPlugin(folderPath: String) throws(FlashError) -> [PluginReviewItem] {
        state.withLock { $0.pluginReviewItems }
    }

    func approvePlugin(folderPath: String, hash: String) throws(FlashError) {
        state.withLock { $0.pluginApprovals.append((folderPath, hash)) }
    }

    func gitFetchPlugin(url: String) throws(FlashError) -> String {
        if let hook = state.withLock({ $0.pluginGitFetchHook }) {
            return try hook(url)
        }
        return state.withLock { $0.pluginGitFetchResult }
    }

    func pluginSettings(_ id: String) throws(FlashError) -> [PluginSetting] {
        state.withLock { $0.pluginSettingsById[id] ?? [] }
    }

    func setPluginSetting(_ id: String, key: String, value: String) throws(FlashError) {
        state.withLock { $0.pluginSettingWrites.append((id, key, value)) }
    }

    func providePluginSecret(_ id: String, key: String, value: String) throws(FlashError) {
        state.withLock { $0.pluginSecretsProvided.append((id, key, value)) }
    }

    func pluginEntries(_ id: String) throws(FlashError) -> [PluginEntry] {
        state.withLock { $0.pluginEntriesById[id] ?? [] }
    }

    func webCheck(_ url: String) throws(FlashError) -> WebCheck {
        let host = URL(string: url)?.host() ?? ""
        return WebCheck(
            target: url.hasPrefix("https://") ? .panel : .refused,
            flags: [],
            host: host,
            keepMs: 120_000
        )
    }

    func webActions(state: WebState) throws(FlashError) -> [RowAction] {
        []
    }

    func webVisit(url: String, title: String, flags: WebVisitFlags) throws(FlashError) {}

    func webHistoryDelete(id: Int64) throws(FlashError) {}

    @discardableResult
    func webHistoryClear() throws(FlashError) -> UInt64 { 0 }

    func pluginOAuth(plugin: String) throws(FlashError) -> OAuthGrantRecord {
        state.withLock { $0.pluginOAuthRecord }
    }

    func signInPlugin(_ plugin: String) throws(FlashError) {
        state.withLock { $0.pluginSignInCalls.append(plugin) }
    }

    func signOutPlugin(_ plugin: String) throws(FlashError) {
        state.withLock { $0.pluginSignOutCalls.append(plugin) }
    }

    func setScreenshots(_ records: [ScreenshotRecord]) throws(FlashError) {
        let onMain = Thread.isMainThread
        let hook = state.withLock {
            $0.screenshotFeeds.append(records)
            $0.screenshotFeedsOnMainThread.append(onMain)
            return $0.onSetScreenshots
        }
        hook?(records)
    }

    func setContacts(_ records: [ContactRecord]) throws(FlashError) {
        let hook = state.withLock {
            $0.contactFeeds.append(records)
            return $0.onSetContacts
        }
        hook?(records)
    }

    func setReminders(_ feed: ReminderFeed) throws(FlashError) {
        let hook = state.withLock {
            $0.reminderFeeds.append(feed)
            return $0.onSetReminders
        }
        hook?(feed)
    }

    func setAppNotes(_ feed: AppNoteFeed) throws(FlashError) {
        let hook = state.withLock {
            $0.appNoteFeeds.append(feed)
            return $0.onSetAppNotes
        }
        hook?(feed)
    }

    func screenshotsLatest(_ records: [ScreenshotRecord], arg: String) throws(FlashError) -> FlashAction {
        let answer = state.withLock {
            $0.screenshotLatestCalls.append((records, arg))
            return $0.screenshotLatestAnswer
        }
        return try answer.get()
    }

    func runProgram(_ itemKey: String) throws(FlashError) -> UInt64 {
        state.withLock {
            $0.calls.append("runProgram:\(itemKey)")
            $0.captureRunCalls.append(itemKey)
            return UInt64($0.captureRunCalls.count)
        }
    }
}

extension FakeCore {
    /// The `op` of one command JSON, so replies can be scripted per op.
    static func op(of json: String) -> String {
        guard let data = json.data(using: .utf8),
            let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return "" }
        return object["op"] as? String ?? ""
    }

    func focusStateJSON() throws(FlashError) -> String {
        state.withLock { $0.focusState }
    }

    func focusCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        let answer: Result<String, FlashError> = state.withLock {
            $0.focusCommands.append(commandJSON)
            if let failure = $0.focusFailures[op] { return .failure(failure) }
            return .success($0.focusReplies[op] ?? "{}")
        }
        return try answer.get()
    }

    func dictationCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        return state.withLock {
            $0.dictationCommands.append(commandJSON)
            if op == "format_text", let handler = $0.dictationFormatHandler {
                return handler(commandJSON)
            }
            return $0.dictationReplies[op] ?? "{}"
        }
    }

    func aiStateJSON() throws(FlashError) -> String {
        let scripted = state.withLock { $0.aiState }
        guard let scripted else { throw FlashError(kind: .notFound, message: "no ai state scripted") }
        return scripted
    }

    func aiCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        let answer: Result<String, FlashError> = state.withLock {
            $0.aiCommands.append(commandJSON)
            if let failure = $0.aiFailures[op] { return .failure(failure) }
            return .success($0.aiReplies[op] ?? "{}")
        }
        return try answer.get()
    }

    /// The AI commands sent with `op`, in order.
    func aiCommands(op: String) -> [String] {
        state.withLock { $0.aiCommands.filter { Self.op(of: $0) == op } }
    }

    /// The commands sent with `op`, in order.
    func focusCommands(op: String) -> [String] {
        state.withLock { $0.focusCommands.filter { Self.op(of: $0) == op } }
    }

    func mcpStateJSON() throws(FlashError) -> String {
        let scripted = state.withLock { $0.mcpState }
        guard let scripted else { throw FlashError(kind: .notFound, message: "no mcp state scripted") }
        return scripted
    }

    func mcpCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        let answer: Result<String, FlashError> = state.withLock {
            $0.mcpCommands.append(commandJSON)
            if let failure = $0.mcpFailures[op] { return .failure(failure) }
            return .success($0.mcpReplies[op] ?? "{}")
        }
        return try answer.get()
    }

    /// The MCP Hub commands sent with `op`, in order.
    func mcpCommands(op: String) -> [String] {
        state.withLock { $0.mcpCommands.filter { Self.op(of: $0) == op } }
    }

    func browserStateJSON() throws(FlashError) -> String {
        let scripted = state.withLock { $0.browserState }
        guard let scripted else { throw FlashError(kind: .notFound, message: "no browser state scripted") }
        return scripted
    }

    func browserCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        let answer: Result<String, FlashError> = state.withLock {
            $0.browserCommands.append(commandJSON)
            if let failure = $0.browserFailures[op] { return .failure(failure) }
            return .success($0.browserReplies[op] ?? "{}")
        }
        return try answer.get()
    }

    /// The Browser Extension commands sent with `op`, in order.
    func browserCommands(op: String) -> [String] {
        state.withLock { $0.browserCommands.filter { Self.op(of: $0) == op } }
    }

    func studioStateJSON() throws(FlashError) -> String {
        let scripted = state.withLock { $0.studioState }
        guard let scripted else { throw FlashError(kind: .notFound, message: "no studio state scripted") }
        return scripted
    }

    func studioCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        let answer: Result<String, FlashError> = state.withLock {
            $0.studioCommands.append(commandJSON)
            if let failure = $0.studioFailures[op] { return .failure(failure) }
            return .success($0.studioReplies[op] ?? "{}")
        }
        return try answer.get()
    }

    /// The M7 Studio commands sent with `op`, in order.
    func studioCommands(op: String) -> [String] {
        state.withLock { $0.studioCommands.filter { Self.op(of: $0) == op } }
    }

    func migratorCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        let op = Self.op(of: commandJSON)
        let answer: Result<String, FlashError> = state.withLock {
            $0.migratorCommands.append(commandJSON)
            if let failure = $0.migratorFailures[op] { return .failure(failure) }
            return .success($0.migratorReplies[op] ?? "{}")
        }
        return try answer.get()
    }

    var itemKeys: [String] {
        get { state.withLock { $0.itemKeys } }
        set { state.withLock { $0.itemKeys = newValue } }
    }

    var storeDetailsByKey: [String: [StoreDetailLine]] {
        get { state.withLock { $0.storeDetailsByKey } }
        set { state.withLock { $0.storeDetailsByKey = newValue } }
    }

    func storeDetail(itemKey: String) throws(FlashError) -> [StoreDetailLine] {
        state.withLock { $0.storeDetailsByKey[itemKey] ?? [] }
    }

    /// The M8 Migrator commands sent with `op`, in order.
    func migratorCommands(op: String) -> [String] {
        state.withLock { $0.migratorCommands.filter { Self.op(of: $0) == op } }
    }
}

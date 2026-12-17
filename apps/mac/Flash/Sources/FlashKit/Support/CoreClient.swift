import FlashCore
import Foundation

/// Converts between comma-separated UI tag text and LF-delimited core tag storage.
public enum TagText {
    public static func toCore(_ commaSeparated: String) -> String {
        commaSeparated
            .split(whereSeparator: { $0 == "," || $0 == "\n" })
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
    }

    public static func toDisplay(_ coreTags: String) -> String {
        coreTags
            .split(whereSeparator: { $0 == "\n" || $0 == "," })
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: ", ")
    }
}

/// The core calls the app makes. Production uses `Core`; logic tests use a real core in a
/// scratch folder, or a fake for ordering and error paths. Sendable because the app catalog calls
/// it from its own actor.
public protocol CoreClient: AnyObject, Sendable, PluginMenuCore {
    func setting(_ key: String) throws(FlashError) -> String
    func setSetting(_ key: String, _ value: String) throws(FlashError)
    func settingDescriptors() throws(FlashError) -> [SettingDescriptor]
    func appsSync(_ apps: [AppRecord]) throws(FlashError)
    func appsChanged(added: [AppRecord], removed: [String]) throws(FlashError)
    /// Queues a root search and returns its query number at once.
    func rootSearch(_ text: String) throws(FlashError) -> UInt64
    /// Queues a search in `scope` and returns its query number at once.
    func search(_ text: String, scope: SearchScope) throws(FlashError) -> UInt64
    /// Queues a search in `scope` narrowed by `clipKinds` (ignored outside `.clipboard`).
    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds) throws(FlashError) -> UInt64
    /// Queues a search in `scope` narrowed by `tag` (`.snippets`, `.quicklinks`, `.emoji`; `.clipboard`
    /// goes through the overload that also carries the kind filter).
    func search(_ text: String, scope: SearchScope, tag: String) throws(FlashError) -> UInt64
    /// Queues a `.clipboard` search narrowed by both `clipKinds` and one auto-tag; either may be empty.
    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds, tag: String) throws(FlashError) -> UInt64
    /// Queues a search in `scope` targeting `plugin` (used by `.storeSource`).
    func search(_ text: String, scope: SearchScope, plugin: String) throws(FlashError) -> UInt64
    /// Queues a plugin or plugin-page search with optional header `filter` and pagination `cursor`.
    func search(
        _ text: String, scope: SearchScope, plugin: String, filter: String, cursor: String
    ) throws(FlashError) -> UInt64
    /// Reads block layout metadata and records for `(queryNo, blockNo)`.
    func blockLayout(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> (BlockLayoutInfo, [LayoutRecord])
    /// Lists page-level actions for `(plugin, pageNo)`.
    func pageActions(plugin: String, pageNo: UInt32) throws(FlashError) -> [RowAction]
    /// Activates page action `pick` on `(plugin, pageNo)`.
    func pageActivate(plugin: String, pageNo: UInt32, pick: UInt32) throws(FlashError) -> FlashAction
    /// Compiles and returns the split-view detail document for row `row` of `(queryNo, blockNo)`.
    func pluginRowDetail(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [DocRun]
    /// Activates plugin row action `actionIndex` (0-based, up to 20 actions).
    func activatePluginAction(
        queryNo: UInt64, blockNo: UInt64, row: UInt32, actionIndex: UInt32
    ) throws(FlashError) -> FlashAction
    func activate(queryNo: UInt64, blockNo: UInt64, row: UInt32, pick: Pick) throws(FlashError) -> FlashAction
    /// The empty window's block, built now. Only `SearchSession` may call it: it supersedes the
    /// block the panel holds.
    @MainActor func homeBlock(_ request: HomeRequest) throws(FlashError) -> (any RowBlock, HomeSections)
    /// How a delivered root block splits into Results, Files and the fallback rows.
    func blockSections(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> BlockSections
    /// Every eligible fallback entry, the shown ones first.
    func fallbackList() throws(FlashError) -> [FallbackEntry]
    /// Moves, removes or adds back one fallback entry under the core's list rules.
    func editFallback(_ itemKey: String, _ edit: FallbackEdit) throws(FlashError)
    func rowItemKey(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> String
    func hotkeyFired(_ combo: String) throws(FlashError) -> FlashAction
    func hotkeys() throws(FlashError) -> [(combo: String, itemKey: String)]
    func setHotkey(_ combo: String, for itemKey: String) throws(FlashError)
    func removeHotkey(for itemKey: String) throws(FlashError)
    func aliases() throws(FlashError) -> [(alias: String, itemKey: String)]
    func addAlias(_ alias: String, for itemKey: String) throws(FlashError)
    func removeAlias(_ alias: String) throws(FlashError)
    func quicklinks() throws(FlashError) -> [Quicklink]
    @discardableResult
    func addQuicklink(name: String, urlTemplate: String) throws(FlashError) -> Int64
    func updateQuicklink(id: Int64, name: String, urlTemplate: String) throws(FlashError)
    func removeQuicklink(id: Int64) throws(FlashError)
    func danglingShortcuts() throws(FlashError) -> DanglingShortcuts
    func clearLearnedHistory() throws(FlashError)
    func setPin(_ itemKey: String, at position: UInt32) throws(FlashError)
    func removePin(_ itemKey: String) throws(FlashError)
    func pins() throws(FlashError) -> [String]
    func hideSuggestion(_ itemKey: String) throws(FlashError)
    func unhideAllSuggestions() throws(FlashError)
    /// One key the user typed; from the one key thread only.
    func keyTyped(_ key: KeyEvent) throws(FlashError) -> KeyDecision
    /// A copy the watcher saw; off the main thread, because it may wait for the disk queue.
    func clipboardChanged(_ content: ClipContent, sourceApp: String?) throws(FlashError)
    func clipPayload(id: String) throws(FlashError) -> ClipPayload
    func deleteClip(id: String) throws(FlashError)
    func setClipPinned(id: String, pinned: Bool) throws(FlashError)
    func clearClips(_ mode: ClipClear) throws(FlashError) -> UInt64
    func deleteCalcHistoryEntry(itemKey: String) throws(FlashError)
    @discardableResult
    func clearCalcHistory() throws(FlashError) -> UInt64
    func snippetList() throws(FlashError) -> [Snippet]
    @discardableResult
    func addSnippet(name: String, keyword: String, text: String) throws(FlashError) -> Int64
    func updateSnippet(id: Int64, name: String, keyword: String, text: String) throws(FlashError)
    func removeSnippet(id: Int64) throws(FlashError)
    /// Renders a snippet template off the key thread using the OS facts in `request`.
    func renderSnippet(_ text: String, request: SnippetRenderRequest) throws(FlashError) -> RenderedSnippet
    /// Every built-in command in the core's table order.
    func commandList() throws(FlashError) -> [CommandEntry]
    /// Every shortcut the row-action lists use that carries a modifier, sorted by combo.
    func rowActionShortcuts() throws(FlashError) -> [RowShortcut]
    /// The action list of one row of a delivered block, resolved as `activate` resolves it.
    func rowActions(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [RowAction]
    /// Starts a walk of the `[files]` roots on the core's indexer thread and returns at once.
    func scanFiles() throws(FlashError)
    /// One batch of file changes; from the file feed's queue, never main. Returns the skipped count.
    @discardableResult
    func filesChanged(_ changes: [FileChange], cursor: UInt64) throws(FlashError) -> Int
    func indexStatus() throws(FlashError) -> IndexStatus
    /// The roots the core expands from `[files] roots`, in its spelling, each with its state; RAM only.
    func indexRoots() throws(FlashError) -> [IndexRoot]
    /// The folders the core must never read; set after every start and every change.
    func setBlockedPaths(_ paths: [String]) throws(FlashError)
    func setIndexPriority(_ priority: IndexPriority) throws(FlashError)
    /// Queues a search of the installed plugin `plugin`'s rows and returns its query number at once.
    func pluginSearch(_ text: String, plugin: String) throws(FlashError) -> UInt64
    /// Every installed plugin in config order, with its state; it reads the core's memory only.
    func plugins() throws(FlashError) -> [InstalledPlugin]
    /// Installs a plugin folder and approves its contents. It hashes the whole folder, so it never
    /// runs on the main thread.
    func installPlugin(folder: URL) throws(FlashError)
    /// Installs a sandboxed box plugin folder and approves its contents off the main thread.
    func installBoxPlugin(folder: URL) throws(FlashError)
    /// Installs a folder of script commands and approves its contents off the main thread.
    func installScripts(folder: URL) throws(FlashError)
    func removePlugin(_ id: String) throws(FlashError)
    func setPluginEnabled(_ id: String, _ isEnabled: Bool) throws(FlashError)
    func reviewPlugin(folderPath: String) throws(FlashError) -> [PluginReviewItem]
    func approvePlugin(folderPath: String, hash: String) throws(FlashError)
    func gitFetchPlugin(url: String) throws(FlashError) -> String
    func pluginSettings(_ id: String) throws(FlashError) -> [PluginSetting]
    func setPluginSetting(_ id: String, key: String, value: String) throws(FlashError)
    func providePluginSecret(_ id: String, key: String, value: String) throws(FlashError)
    func pluginEntries(_ id: String) throws(FlashError) -> [PluginEntry]
    func storeDetail(itemKey: String) throws(FlashError) -> [StoreDetailLine]
    func storePublishPrepare(folder: URL) throws(FlashError)
    func pluginHelp(_ id: String) throws(FlashError) -> [DocRun]
    func setPluginMenuEnabled(plugin: String, isEnabled: Bool) throws(FlashError)
    func allowPluginInput(plugin: String, isAllowed: Bool) throws(FlashError)
    func setPluginInput(plugin: String, text: String, source: TextSource, flags: TextInputFlags) throws(FlashError)
    func createPlugin(template: String, name: String) throws(FlashError) -> FlashAction
    func pluginOAuth(plugin: String) throws(FlashError) -> OAuthGrantRecord
    func signInPlugin(_ plugin: String) throws(FlashError)
    func signOutPlugin(_ plugin: String) throws(FlashError)
    func testSetOAuthSource(_ base: String) throws(FlashError)
    func refreshAppleShortcuts() throws(FlashError)
    @discardableResult
    func runProgram(_ itemKey: String) throws(FlashError) -> UInt64
    func cancelProgram(_ itemKey: String) throws(FlashError)
    func scopeShown(_ scope: SearchScope) throws(FlashError)
    func clearShellHistory() throws(FlashError)
    func terminalOpenAction(folder: String) throws(FlashError) -> FlashAction
    func testSetAppleShortcutsFake(_ list: Data) throws(FlashError)
    func testSetShellFake(_ output: Data, exitCode: Int32) throws(FlashError)
    func testSetPackagesFake(_ payload: Data) throws(FlashError)
    func testSetSpeedTestFake(_ output: Data, exitCode: Int32) throws(FlashError)
    func setMonitorSample(_ sample: MonitorSample) throws(FlashError)
    func clearMonitor() throws(FlashError)
    func setIpAddresses(_ records: [IpAddressRecord]) throws(FlashError)
    func setBluetoothDevices(_ status: RadioStatus, _ records: [BluetoothDeviceRecord]) throws(FlashError)
    func setWifiNetworks(_ status: RadioStatus, _ records: [WifiNetworkRecord]) throws(FlashError)
    func setProcesses(_ records: [ProcessRecord]) throws(FlashError)
    func setOpenWindows(_ records: [OpenWindowRecord]) throws(FlashError)
    func setMenuItems(iconKey: String, _ records: [MenuItemRecord]) throws(FlashError)
    func setFrontApp(_ id: String) throws(FlashError)
    func setFileSelection(_ records: [FileSelectionRecord]) throws(FlashError)
    func setFrontTab(_ tab: TabRecord?) throws(FlashError)
    func setNowPlaying(_ records: [TrackRecord]) throws(FlashError)
    func lookupAnswer(_ answer: LookupAnswer) throws(FlashError)
    func clearLookups() throws(FlashError)
    func projectsSupply(source: ProjectSource, paths: [String]) throws(FlashError)
    func bookmarksSupply(source: BookmarkSource, records: [BookmarkRecord]) throws(FlashError)
    func setBrowserTabs(tabs: [BrowserTabRecord], states: [BrowserStateRecord]) throws(FlashError)
    func scopeLeft(_ scope: SearchScope) throws(FlashError)
    func setAudioDevices(_ records: [AudioDeviceRecord]) throws(FlashError)
    func timerList() throws(FlashError) -> [TimerRecord]
    func editTimer(id: UInt64, edit: TimerEdit) throws(FlashError)
    /// Sets the RAM-only text input for the text scope.
    func setTextInput(_ text: String, source: TextSource, flags: TextInputFlags) throws(FlashError)
    /// Clears the held text input immediately.
    func clearTextInput() throws(FlashError)
    /// Computes the target placement for a window command or layout entry.
    func windowPlace(_ request: WindowRequest) throws(FlashError) -> WindowPlacement
    /// Returns every window command (built-in and custom).
    func windowCommands() throws(FlashError) -> [WindowCommandEntry]
    /// Adds a custom window command and returns its id.
    func addWindowCommand(_ spec: WindowCommandSpec) throws(FlashError) -> Int64
    /// Updates an existing custom window command.
    func updateWindowCommand(_ id: Int64, _ spec: WindowCommandSpec) throws(FlashError)
    /// Removes a custom window command.
    func removeWindowCommand(_ id: Int64) throws(FlashError)
    /// Returns every saved window layout and its entries.
    func windowLayouts() throws(FlashError) -> [WindowLayout]
    /// Saves or replaces a window layout.
    func saveWindowLayout(_ draft: WindowLayoutDraft) throws(FlashError) -> SavedWindowLayout
    /// Renames a saved window layout.
    func renameWindowLayout(_ id: Int64, _ name: String) throws(FlashError)
    /// Formats a picked sRGB colour (`0xRRGGBBAA`) into a `.copyText` action.
    func colorPicked(rgba: UInt32) throws(FlashError) -> FlashAction
    /// Removes a saved window layout.
    func removeWindowLayout(_ id: Int64) throws(FlashError)
    /// Disables `itemKey` so root search and the empty window omit it.
    func disableItem(_ itemKey: String) throws(FlashError)
    /// Enables a disabled `itemKey`.
    func enableItem(_ itemKey: String) throws(FlashError)
    /// Every disabled item in config order.
    func disabledItems() throws(FlashError) -> [DisabledItem]
    /// Every toggleable root source in registry order.
    func rootSources() throws(FlashError) -> [RootSource]
    /// Drops the learned frecency stamp and query picks of `itemKey`.
    func forgetRanking(_ itemKey: String) throws(FlashError)
    /// Recent root search queries that ended in an activation, newest first.
    func queryHistory() throws(FlashError) -> [String]
    /// Updates the local IANA time zone, clock hour cycle, and optional ISO 4217 regional currency.
    func setLocale(timeZone: String?, hourCycle: HourCycle, currency: String?) throws(FlashError)
    /// Reads currency rates status (blocking; call off the main thread).
    func ratesStatus() throws(FlashError) -> RatesStatus
    /// Stores or clears (`nil`) the CoinGecko Demo API key (blocking; call off the main thread).
    func setRatesKey(_ key: String?) throws(FlashError)
    /// Classifies `url` for Flash's web panel (pure, RAM-only, lock-free).
    func webCheck(_ url: String) throws(FlashError) -> WebCheck
    /// Returns the web panel's ⌘K actions for `state`.
    func webActions(state: WebState) throws(FlashError) -> [RowAction]
    /// Records a web panel visit (or title-only update).
    func webVisit(url: String, title: String, flags: WebVisitFlags) throws(FlashError)
    /// Deletes one web history entry by `id`.
    func webHistoryDelete(id: Int64) throws(FlashError)
    /// Clears every web history entry and returns how many rows went.
    @discardableResult func webHistoryClear() throws(FlashError) -> UInt64
    /// Replaces the RAM-only screenshots feed searched by `SearchScope.screenshots`.
    func setScreenshots(_ records: [ScreenshotRecord]) throws(FlashError)
    /// Replaces the RAM-only contacts feed searched by `SearchScope.contacts`.
    func setContacts(_ records: [ContactRecord]) throws(FlashError)
    /// Replaces the RAM-only reminders feed searched by `SearchScope.reminders` and `.reminderAdd`.
    func setReminders(_ feed: ReminderFeed) throws(FlashError)
    /// Replaces the RAM-only notes feed searched by `SearchScope.appNotes` and `.appNoteCreate`.
    func setAppNotes(_ feed: AppNoteFeed) throws(FlashError)
    /// Picks the newest valid image among `records` (`"paste"` or `"copy"`) without changing the
    /// screenshots scope feed.
    func screenshotsLatest(_ records: [ScreenshotRecord], arg: String) throws(FlashError) -> FlashAction
    /// Answers an `imageTextWanted` request with recognized text and returns the follow-up action.
    func imageTextRecognized(requestID: UInt64, status: ImageTextStatus, text: String) throws(FlashError) -> FlashAction
    /// Test hook: replaces the capture plugin runner with a canned PNG byte buffer.
    func testSetCaptureFake(_ png: Data) throws(FlashError)
    /// Notifies the core that the launcher panel finished drawing its first frame.
    func panelShown() throws(FlashError)
    /// Reads connected calendar accounts from RAM.
    func calendarAccounts() throws(FlashError) -> [CalendarAccountRecord]
    /// Reads calendars for `accountID` (`0` = all accounts) from RAM.
    func calendarList(accountID: UInt64) throws(FlashError) -> [CalendarRecord]
    /// Reads cached events across shown calendars from RAM.
    func calendarEvents() throws(FlashError) -> [CalendarEventRecord]
    /// Starts connecting a calendar account (`user`/`password` empty for OAuth, required for iCloud).
    func calendarAccountAdd(provider: CalendarProvider, user: String, password: String) throws(FlashError)
    /// Removes a connected calendar account, clearing its cached events and stored credentials.
    func calendarAccountRemove(accountID: UInt64) throws(FlashError)
    /// Updates visibility flags (`CalendarFlags.shown`) for one calendar.
    func calendarSet(accountID: UInt64, calendarID: UInt64, flags: CalendarFlags) throws(FlashError)
    /// Triggers a calendar sync (or loads account rows when disabled).
    func calendarRefresh() throws(FlashError)
    /// Runs a calendar event write action (`create`, `edit`, `edit-all`, `delete`, `delete-all`,
    /// `delete-confirmed`, `delete-all-confirmed`, `accept`, `tentative`, `decline`).
    func calendarEventAction(itemKey: String, op: String) throws(FlashError)
    /// Reads `(PageInfo, PagePayload)` for a pushed plugin or native calendar page.
    func pageGet(plugin: String, pageNo: UInt32) throws(FlashError) -> (PageInfo, PagePayload)
    /// Closes `pageNo` and every page above it (`0` closes all), returning the new top page number.
    @discardableResult
    func pageClose(plugin: String, pageNo: UInt32) throws(FlashError) -> UInt32
    /// Reads the `PageStateRecord` list for a pushed form page.
    func pageState(plugin: String, pageNo: UInt32) throws(FlashError) -> [PageStateRecord]
    /// Submits a form page's values.
    func formSubmit(plugin: String, pageNo: UInt32, values: [String: String]) throws(FlashError)
    /// Requests recipient suggestions for a form field.
    func formSuggest(plugin: String, pageNo: UInt32, fieldNo: UInt32, text: String) throws(FlashError)
    /// Parses and validates a `flash://` link without checking whether the item exists now.
    func parseLink(_ url: String) throws(FlashError) -> FlashLink
    /// Builds a single-row confirmation result block for `itemKey` with optional `text` argument.
    @MainActor func linkItemRowBlock(itemKey: String, text: String) throws(FlashError) -> any RowBlock
    /// Formats an ASCII `flash://item/<encoded key>` link for a linkable item.
    func link(for itemKey: String) throws(FlashError) -> String
    /// Queues a secret fetch for the request id in `arg` and returns its run id.
    func fetchSecret(arg: String) throws(FlashError) -> UInt64
    /// Starts unlocking Bitwarden with `masterPassword` and returns its run id.
    func unlockPasswords(_ masterPassword: SecretBuffer) throws(FlashError) -> UInt64
    /// Locks Bitwarden immediately in RAM and queues `bw lock`.
    func lockPasswords() throws(FlashError)
    /// Checks Bitwarden's idle lock deadline.
    func expirePasswords() throws(FlashError)
    /// Overrides the executable path for a password provider in tests.
    func testSetProgram(purpose: String, path: String) throws(FlashError)
    @discardableResult
    func putSnippet(_ input: SnippetInput) throws(FlashError) -> Int64
    @discardableResult
    func putQuicklink(_ input: QuicklinkInput) throws(FlashError) -> Int64
    func linkTarget(_ link: String) throws(FlashError) -> LinkTarget
    func itemArguments(itemKey: String) throws(FlashError) -> [ArgumentSpec]
    func runPluginCommand(pluginID: String, commandID: String, arguments: [String]) throws(FlashError) -> FlashAction
    func renderQuicklink(id: Int64, request: SnippetRenderRequest) throws(FlashError) -> RenderedQuicklink
    func setClipTitle(id: String, title: String) throws(FlashError)
    func clipRecentWindows() throws(FlashError) -> [ClipRecentWindow]
    @discardableResult
    func deleteRecentClips(withinMs: Int64) throws(FlashError) -> UInt64
    func previewImport(source: ImportSource, files: [ImportFile]) throws(FlashError) -> ImportPreview
    func applyImport(source: ImportSource, files: [ImportFile]) throws(FlashError) -> ImportPreview
    func export(_ kind: ExportKind) throws(FlashError) -> ExportedFile
    func restoreBackup(_ json: Data) throws(FlashError) -> ImportCounts
    func account() throws(FlashError) -> AccountRecord
    func signIn() throws(FlashError)
    func signOut() throws(FlashError)
    func refreshAccount() throws(FlashError)
    func testHostServicesRoundtrip() throws(FlashError)
    func sync() throws(FlashError) -> SyncRecord
    func syncConflicts() throws(FlashError) -> [SyncConflictRecord]
    func requestSync(_ request: SyncRequest) throws(FlashError)
    func resolveSyncConflict(id: Int64, action: SyncConflictAction) throws(FlashError)
    func notesList() throws(FlashError) -> [FlashNoteItem]
    @discardableResult
    func notesSave(id: String, title: String, body: String, pinned: Bool) throws(FlashError) -> String
    func notesDelete(id: String) throws(FlashError)
    func notesExportMarkdown(id: String) throws(FlashError) -> String
    func tasksList(includeCompleted: Bool) throws(FlashError) -> [FlashTaskItem]
    @discardableResult
    func tasksSave(
        id: String,
        title: String,
        notes: String,
        priority: FlashTaskPriorityLevel,
        dueDate: String,
        completed: Bool
    ) throws(FlashError) -> String
    @discardableResult
    func tasksToggle(id: String) throws(FlashError) -> Bool
    func tasksDelete(id: String) throws(FlashError)
    /// Answers an asynchronous `FlashEvent.pluginHostCall` request.
    func replyPluginHostCall(reqID: UInt64, status: PluginHostReplyStatus, payload: String) throws(FlashError)
    /// Updates the host environment snapshot delivered to plugins in `start.env` and `envChanged`.
    func setPluginEnv(_ env: PluginEnv) throws(FlashError)
    /// The Flash Focus session as the core's camelCase JSON state payload.
    func focusStateJSON() throws(FlashError) -> String
    /// One `{"op": ...}` Flash Focus command; the reply shape depends on the op.
    func focusCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// One `{"op": ...}` dictation command (formatting, history, vocabulary).
    func dictationCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// Flash AI state (settings, providers, models, stream, counts); never carries an API key.
    func aiStateJSON() throws(FlashError) -> String
    /// One `{"op": ...}` Flash AI command; the reply shape depends on the op.
    func aiCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// Flash MCP Hub state snapshot (gateway mode, servers, clients, counts); never carries secrets.
    func mcpStateJSON() throws(FlashError) -> String
    /// One `{"op": ...}` Flash MCP Hub command; the reply shape depends on the op.
    func mcpCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// Flash Browser Extension bridge state snapshot (redacted; never carries tokens or tab URLs).
    func browserStateJSON() throws(FlashError) -> String
    /// One `{"op": ...}` Flash Browser Extension command; the reply shape depends on the op.
    func browserCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// M7 Studio state snapshot (`themes`, `widgets`, `backup`, `byo_sync`, `cloud_e2ee`).
    func studioStateJSON() throws(FlashError) -> String
    /// One `{"op": ...}` M7 Studio command; the reply shape depends on the op.
    func studioCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// One `{"op": ...}` M8 30-Second Full Migrator command (`formats`, `preview`, or `apply`).
    func migratorCommandJSON(_ commandJSON: String) throws(FlashError) -> String
    /// Redacted Flash Sparks (Agents) workspace, inbox, and ambient presence state JSON.
    func agentsStateJSON() throws(FlashError) -> String
    /// One `{"op": ...}` Flash Sparks (Agents) command; reply shape depends on the op.
    func agentsCommandJSON(_ commandJSON: String) throws(FlashError) -> String
}

/// One clip as a paste or copy writes it back.
public struct ClipPayload: Sendable, Equatable {
    public var kind: ClipKind
    public var text: String
    public var filePaths: [String]
    public var imagePath: String?
    public var htmlPath: String?
    public var rtfPath: String?
    public var sourceApp: String?
    public var copiedAt: Date?

    public init(
        kind: ClipKind, text: String = "", filePaths: [String] = [], imagePath: String? = nil, htmlPath: String? = nil,
        rtfPath: String? = nil, sourceApp: String? = nil, copiedAt: Date? = nil
    ) {
        self.kind = kind
        self.text = text
        self.filePaths = filePaths
        self.imagePath = imagePath
        self.htmlPath = htmlPath
        self.rtfPath = rtfPath
        self.sourceApp = sourceApp
        self.copiedAt = copiedAt
    }
}

extension CoreClient {
    public func renderSnippet(_ text: String, request: SnippetRenderRequest) throws(FlashError) -> RenderedSnippet {
        throw FlashError(kind: .invalidArgument, message: "snippet templates unavailable")
    }
    public func setProcesses(_ records: [ProcessRecord]) throws(FlashError) {}
    public func setOpenWindows(_ records: [OpenWindowRecord]) throws(FlashError) {}
    public func setMenuItems(iconKey: String, _ records: [MenuItemRecord]) throws(FlashError) {}
    public func setFrontApp(_ id: String) throws(FlashError) {}
    public func setFileSelection(_ records: [FileSelectionRecord]) throws(FlashError) {}
    public func setFrontTab(_ tab: TabRecord?) throws(FlashError) {}
    public func setNowPlaying(_ records: [TrackRecord]) throws(FlashError) {}
    public func lookupAnswer(_ answer: LookupAnswer) throws(FlashError) {}
    public func clearLookups() throws(FlashError) {}
    public func projectsSupply(source: ProjectSource, paths: [String]) throws(FlashError) {}
    public func bookmarksSupply(source: BookmarkSource, records: [BookmarkRecord]) throws(FlashError) {}
    public func setBrowserTabs(tabs: [BrowserTabRecord], states: [BrowserStateRecord]) throws(FlashError) {}
    public func scopeLeft(_ scope: SearchScope) throws(FlashError) {}
    public func setAudioDevices(_ records: [AudioDeviceRecord]) throws(FlashError) {}
    public func timerList() throws(FlashError) -> [TimerRecord] { [] }
    public func editTimer(id: UInt64, edit: TimerEdit) throws(FlashError) {}
    public func setTextInput(_ text: String, source: TextSource, flags: TextInputFlags) throws(FlashError) {}
    public func clearTextInput() throws(FlashError) {}
    public func setLocale(timeZone: String?, hourCycle: HourCycle, currency: String?) throws(FlashError) {}
    public func replyPluginHostCall(
        reqID: UInt64,
        status: PluginHostReplyStatus,
        payload: String
    ) throws(FlashError) {}
    public func setPluginEnv(_ env: PluginEnv) throws(FlashError) {}
    public func focusStateJSON() throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "focus is not available on this core")
    }
    public func focusCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "focus is not available on this core")
    }
    public func dictationCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "dictation is not available on this core")
    }
    public func aiStateJSON() throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash AI is not available on this core")
    }
    public func aiCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash AI is not available on this core")
    }
    public func ratesStatus() throws(FlashError) -> RatesStatus {
        RatesStatus(flags: [], fiatDate: 0)
    }
    public func setRatesKey(_ key: String?) throws(FlashError) {}
    public func webCheck(_ url: String) throws(FlashError) -> WebCheck {
        WebCheck(target: .refused, flags: [], host: "", keepMs: 0)
    }
    public func webActions(state: WebState) throws(FlashError) -> [RowAction] { [] }
    public func webVisit(url: String, title: String, flags: WebVisitFlags) throws(FlashError) {}
    public func webHistoryDelete(id: Int64) throws(FlashError) {}
    @discardableResult
    public func webHistoryClear() throws(FlashError) -> UInt64 { 0 }
    public func setScreenshots(_ records: [ScreenshotRecord]) throws(FlashError) {}
    public func setContacts(_ records: [ContactRecord]) throws(FlashError) {}
    public func setReminders(_ feed: ReminderFeed) throws(FlashError) {}
    public func setAppNotes(_ feed: AppNoteFeed) throws(FlashError) {}
    public func screenshotsLatest(
        _ records: [ScreenshotRecord],
        arg: String
    ) throws(FlashError) -> FlashAction { .none }
    public func imageTextRecognized(
        requestID: UInt64,
        status: ImageTextStatus,
        text: String
    ) throws(FlashError) -> FlashAction { .none }
    public func testSetCaptureFake(_ png: Data) throws(FlashError) {}
    public func panelShown() throws(FlashError) {}
    public func calendarAccounts() throws(FlashError) -> [CalendarAccountRecord] { [] }
    public func calendarList(accountID: UInt64) throws(FlashError) -> [CalendarRecord] { [] }
    public func calendarEvents() throws(FlashError) -> [CalendarEventRecord] { [] }
    public func calendarAccountAdd(provider: CalendarProvider, user: String, password: String) throws(FlashError) {}
    public func calendarAccountRemove(accountID: UInt64) throws(FlashError) {}
    public func calendarSet(accountID: UInt64, calendarID: UInt64, flags: CalendarFlags) throws(FlashError) {}
    public func calendarRefresh() throws(FlashError) {}
    public func calendarEventAction(itemKey: String, op: String) throws(FlashError) {}
    public func notesList() throws(FlashError) -> [FlashNoteItem] { [] }
    @discardableResult
    public func notesSave(id: String, title: String, body: String, pinned: Bool) throws(FlashError) -> String { id }
    public func notesDelete(id: String) throws(FlashError) {}
    public func notesExportMarkdown(id: String) throws(FlashError) -> String { "" }
    public func tasksList(includeCompleted: Bool) throws(FlashError) -> [FlashTaskItem] { [] }
    @discardableResult
    public func tasksSave(
        id: String,
        title: String,
        notes: String,
        priority: FlashTaskPriorityLevel,
        dueDate: String,
        completed: Bool
    ) throws(FlashError) -> String { id }
    @discardableResult
    public func tasksToggle(id: String) throws(FlashError) -> Bool { false }
    public func tasksDelete(id: String) throws(FlashError) {}
    public func pageGet(plugin: String, pageNo: UInt32) throws(FlashError) -> (PageInfo, PagePayload) {
        throw FlashError(kind: .notFound, message: "pages are not available on this core")
    }
    @discardableResult
    public func pageClose(plugin: String, pageNo: UInt32) throws(FlashError) -> UInt32 { 0 }
    public func pageState(plugin: String, pageNo: UInt32) throws(FlashError) -> [PageStateRecord] { [] }
    public func formSubmit(plugin: String, pageNo: UInt32, values: [String: String]) throws(FlashError) {}
    public func formSuggest(plugin: String, pageNo: UInt32, fieldNo: UInt32, text: String) throws(FlashError) {}
    public func account() throws(FlashError) -> AccountRecord {
        throw FlashError(kind: .notFound, message: "this app has no host services")
    }
    public func signIn() throws(FlashError) {
        throw FlashError(kind: .notFound, message: "this app has no host services")
    }
    public func signOut() throws(FlashError) {}
    public func refreshAccount() throws(FlashError) {}
    public func testHostServicesRoundtrip() throws(FlashError) {
        throw FlashError(kind: .notFound, message: "this app has no host services")
    }
    public func sync() throws(FlashError) -> SyncRecord {
        throw FlashError(kind: .notFound, message: "sync is not enabled on this core")
    }
    public func syncConflicts() throws(FlashError) -> [SyncConflictRecord] {
        throw FlashError(kind: .notFound, message: "sync is not enabled on this core")
    }
    public func requestSync(_ request: SyncRequest) throws(FlashError) {}
    public func resolveSyncConflict(id: Int64, action: SyncConflictAction) throws(FlashError) {}

    public func boolSetting(_ key: String) -> Bool? {
        guard let raw = try? setting(key) else { return nil }
        return TomlList.decodeBool(raw)
    }

    public func intSetting(_ key: String) -> Int? {
        guard let raw = try? setting(key) else { return nil }
        return TomlList.decodeInt(raw)
    }

    public func stringSetting(_ key: String) -> String? {
        guard let raw = try? setting(key) else { return nil }
        return TomlList.decodeString(raw)
    }

    /// Whether snippet expansion is enabled; missing or malformed values default to true.
    public func expandSetting() -> Bool {
        boolSetting("snippets.expand") ?? true
    }

    public func refreshAppleShortcuts() throws(FlashError) {}
    public func reviewPlugin(folderPath: String) throws(FlashError) -> [PluginReviewItem] { [] }
    public func approvePlugin(folderPath: String, hash: String) throws(FlashError) {}
    public func gitFetchPlugin(url: String) throws(FlashError) -> String { "" }
    public func pluginSettings(_ id: String) throws(FlashError) -> [PluginSetting] { [] }
    public func setPluginSetting(_ id: String, key: String, value: String) throws(FlashError) {}
    public func providePluginSecret(_ id: String, key: String, value: String) throws(FlashError) {}
    public func pluginEntries(_ id: String) throws(FlashError) -> [PluginEntry] { [] }
    public func storeDetail(itemKey: String) throws(FlashError) -> [StoreDetailLine] { [] }
    public func storePublishPrepare(folder: URL) throws(FlashError) {}
    public func pluginHelp(_ id: String) throws(FlashError) -> [DocRun] { [] }
    public func setPluginMenuEnabled(plugin: String, isEnabled: Bool) throws(FlashError) {}
    public func pluginMenu(plugin: String) throws(FlashError) -> [PluginMenuItem] { [] }
    public func activatePluginMenuItem(
        plugin: String, snapshot: UInt32, index: UInt32
    ) throws(FlashError) -> FlashAction { .none }
    public func pluginMenuOpened(plugin: String) throws(FlashError) {}
    public func allowPluginInput(plugin: String, isAllowed: Bool) throws(FlashError) {}
    public func setPluginInput(
        plugin: String, text: String, source: TextSource, flags: TextInputFlags
    ) throws(FlashError) {}
    public func createPlugin(template: String, name: String) throws(FlashError) -> FlashAction { .none }
    public func pluginOAuth(plugin: String) throws(FlashError) -> OAuthGrantRecord {
        throw FlashError(kind: .notFound, message: "plugin oauth unavailable")
    }
    public func signInPlugin(_ plugin: String) throws(FlashError) {}
    public func signOutPlugin(_ plugin: String) throws(FlashError) {}
    public func testSetOAuthSource(_ base: String) throws(FlashError) {}
    public func runProgram(_ itemKey: String) throws(FlashError) -> UInt64 { 0 }
    public func cancelProgram(_ itemKey: String) throws(FlashError) {}
    public func testSetAppleShortcutsFake(_ list: Data) throws(FlashError) {}
    public func fetchSecret(arg: String) throws(FlashError) -> UInt64 {
        throw FlashError(kind: .invalidArgument, message: "passwords unavailable")
    }
    public func unlockPasswords(_ masterPassword: SecretBuffer) throws(FlashError) -> UInt64 {
        throw FlashError(kind: .invalidArgument, message: "passwords unavailable")
    }
    public func lockPasswords() throws(FlashError) {}
    public func expirePasswords() throws(FlashError) {}
    public func testSetProgram(purpose: String, path: String) throws(FlashError) {}

    public func windowPlace(_ request: WindowRequest) throws(FlashError) -> WindowPlacement {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func windowCommands() throws(FlashError) -> [WindowCommandEntry] { [] }

    public func addWindowCommand(_ spec: WindowCommandSpec) throws(FlashError) -> Int64 {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func updateWindowCommand(_ id: Int64, _ spec: WindowCommandSpec) throws(FlashError) {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func removeWindowCommand(_ id: Int64) throws(FlashError) {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func windowLayouts() throws(FlashError) -> [WindowLayout] { [] }

    public func saveWindowLayout(_ draft: WindowLayoutDraft) throws(FlashError) -> SavedWindowLayout {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func renameWindowLayout(_ id: Int64, _ name: String) throws(FlashError) {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func removeWindowLayout(_ id: Int64) throws(FlashError) {
        throw FlashError(kind: .notFound, message: "windows not available", details: "")
    }

    public func disableItem(_ itemKey: String) throws(FlashError) {}
    public func enableItem(_ itemKey: String) throws(FlashError) {}
    public func disabledItems() throws(FlashError) -> [DisabledItem] { [] }
    public func rootSources() throws(FlashError) -> [RootSource] { [] }
    public func forgetRanking(_ itemKey: String) throws(FlashError) {}
    public func queryHistory() throws(FlashError) -> [String] { [] }
    public func parseLink(_ url: String) throws(FlashError) -> FlashLink {
        throw FlashError(kind: .invalidArgument, message: "not a Flash link", details: "")
    }
    @MainActor public func linkItemRowBlock(itemKey: String, text: String) throws(FlashError) -> any RowBlock {
        throw FlashError(kind: .notFound, message: "item not found", details: "")
    }
    public func link(for itemKey: String) throws(FlashError) -> String {
        throw FlashError(kind: .invalidArgument, message: "not linkable", details: "")
    }
    public func colorPicked(rgba: UInt32) throws(FlashError) -> FlashAction { .none }
    public func deleteCalcHistoryEntry(itemKey: String) throws(FlashError) {}
    @discardableResult
    public func clearCalcHistory() throws(FlashError) -> UInt64 { 0 }
    public func scopeShown(_ scope: SearchScope) throws(FlashError) {}
    public func clearShellHistory() throws(FlashError) {}
    public func terminalOpenAction(folder: String) throws(FlashError) -> FlashAction { .none }
    public func testSetShellFake(_ output: Data, exitCode: Int32) throws(FlashError) {}
    public func testSetPackagesFake(_ payload: Data) throws(FlashError) {}
    public func search(_ text: String, scope: SearchScope, tag: String) throws(FlashError) -> UInt64 {
        try search(text, scope: scope)
    }
    /// Fakes without tag support still see the kind filter, so older tests keep their meaning.
    public func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds, tag: String) throws(FlashError)
        -> UInt64
    {
        try search(text, scope: scope, clipKinds: clipKinds)
    }
    @discardableResult
    public func putSnippet(_ input: SnippetInput) throws(FlashError) -> Int64 {
        if input.id == 0 {
            return try addSnippet(name: input.name, keyword: input.keyword, text: input.text)
        }
        try updateSnippet(id: input.id, name: input.name, keyword: input.keyword, text: input.text)
        return input.id
    }
    @discardableResult
    public func putQuicklink(_ input: QuicklinkInput) throws(FlashError) -> Int64 {
        if input.id == 0 {
            return try addQuicklink(name: input.name, urlTemplate: input.link)
        }
        try updateQuicklink(id: input.id, name: input.name, urlTemplate: input.link)
        return input.id
    }
    public func linkTarget(_ link: String) throws(FlashError) -> LinkTarget {
        throw FlashError(kind: .invalidArgument, message: "link target unavailable")
    }
    public func itemArguments(itemKey: String) throws(FlashError) -> [ArgumentSpec] { [] }
    public func runPluginCommand(pluginID: String, commandID: String, arguments: [String]) throws(FlashError)
        -> FlashAction
    { .none }
    public func renderQuicklink(id: Int64, request: SnippetRenderRequest) throws(FlashError) -> RenderedQuicklink {
        throw FlashError(kind: .notFound, message: "quicklink render unavailable")
    }
    public func setClipTitle(id: String, title: String) throws(FlashError) {}
    public func clipRecentWindows() throws(FlashError) -> [ClipRecentWindow] { [] }
    @discardableResult
    public func deleteRecentClips(withinMs: Int64) throws(FlashError) -> UInt64 { 0 }
    public func previewImport(source: ImportSource, files: [ImportFile]) throws(FlashError) -> ImportPreview {
        ImportPreview(counts: ImportCounts(), items: [])
    }
    public func applyImport(source: ImportSource, files: [ImportFile]) throws(FlashError) -> ImportPreview {
        ImportPreview(counts: ImportCounts(), items: [])
    }
    public func export(_ kind: ExportKind) throws(FlashError) -> ExportedFile {
        ExportedFile(bytes: "[]", fileName: "export.json")
    }
    public func restoreBackup(_ json: Data) throws(FlashError) -> ImportCounts { ImportCounts() }
    public func testSetSpeedTestFake(_ output: Data, exitCode: Int32) throws(FlashError) {}
    public func setMonitorSample(_ sample: MonitorSample) throws(FlashError) {}
    public func clearMonitor() throws(FlashError) {}
    public func setIpAddresses(_ records: [IpAddressRecord]) throws(FlashError) {}
    public func setBluetoothDevices(_ status: RadioStatus, _ records: [BluetoothDeviceRecord]) throws(FlashError) {}
    public func setWifiNetworks(_ status: RadioStatus, _ records: [WifiNetworkRecord]) throws(FlashError) {}
    public func search(_ text: String, scope: SearchScope, plugin: String) throws(FlashError) -> UInt64 {
        try search(text, scope: scope)
    }
}

extension Core: CoreClient {
    public func pluginHelp(_ id: String) throws(FlashError) -> [DocRun] {
        try pluginHelp(plugin: id)
    }
    public func rootSearch(_ text: String) throws(FlashError) -> UInt64 {
        try search(text, scope: .root)
    }

    public func search(_ text: String, scope: SearchScope) throws(FlashError) -> UInt64 {
        try search(text, scope: scope, limit: 0, offset: 0)
    }

    public func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds) throws(FlashError) -> UInt64 {
        try search(text, scope: scope, limit: 0, offset: 0, clipKinds: clipKinds)
    }

    public func search(_ text: String, scope: SearchScope, tag: String) throws(FlashError) -> UInt64 {
        try search(text, scope: scope, limit: 0, offset: 0, tag: tag)
    }

    public func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds, tag: String) throws(FlashError)
        -> UInt64
    {
        try search(text, scope: scope, limit: 0, offset: 0, clipKinds: clipKinds, tag: tag)
    }

    public func search(_ text: String, scope: SearchScope, plugin: String) throws(FlashError) -> UInt64 {
        try search(text, scope: scope, limit: 0, offset: 0, plugin: plugin)
    }

    public func pluginSearch(_ text: String, plugin: String) throws(FlashError) -> UInt64 {
        try search(text, scope: .plugin, limit: 0, offset: 0, plugin: plugin)
    }

    @MainActor
    public func homeBlock(_ request: HomeRequest) throws(FlashError) -> (any RowBlock, HomeSections) {
        let (block, sections) = try home(request)
        return (CoreRowBlock(block), sections)
    }

    @MainActor
    public func linkItemRowBlock(itemKey: String, text: String) throws(FlashError) -> any RowBlock {
        CoreRowBlock(try linkItemBlock(itemKey: itemKey, text: text))
    }

    public func clipPayload(id: String) throws(FlashError) -> ClipPayload {
        let clip = try clip(id: id)
        return ClipPayload(
            kind: clip.kind, text: clip.text, filePaths: clip.filePaths, imagePath: clip.imagePath,
            htmlPath: clip.htmlPath, rtfPath: clip.rtfPath, sourceApp: clip.sourceApp, copiedAt: clip.copiedAt)
    }

    public func snippetList() throws(FlashError) -> [Snippet] {
        try snippets()
    }
}

/// One result row as the panel shows it.
public struct ResultRow: Sendable, Equatable {
    public var title: String
    public var subtitle: String
    public var iconKey: String
    public var accessory: String
    /// A `FLASH_RECORD_KIND_*` value.
    public var kind: UInt16
    /// Matched title ranges as (start, length) in UTF-16 units.
    public var matches: [Range<Int>]

    public init(
        title: String, subtitle: String = "", iconKey: String = "", accessory: String = "", kind: UInt16 = 0,
        matches: [Range<Int>] = []
    ) {
        self.title = title
        self.subtitle = subtitle
        self.iconKey = iconKey
        self.accessory = accessory
        self.kind = kind
        self.matches = matches
    }

    // The `FLASH_RECORD_KIND_*` numbers are frozen and append-only (bridge v1), so the app names
    // them here instead of importing the C module, which FlashCore does not export.
    public static let appKind: UInt16 = 0
    public static let fileKind: UInt16 = 1
    public static let commandKind: UInt16 = 2
    public static let clipKind: UInt16 = 3
    public static let snippetKind: UInt16 = 4
    public static let calcKind: UInt16 = 5
    public static let quicklinkKind: UInt16 = 6
    public static let dirKind: UInt16 = 7
    /// An installed plugin's entry row; its icon key is the plugin id.
    public static let pluginKind: UInt16 = 8
    /// A row a plugin answered in its own scope; its icon key is the plugin id.
    public static let pluginItemKind: UInt16 = 9
    /// A script command installed from a script folder.
    public static let scriptKind: UInt16 = 10
    /// A System Settings pane row.
    public static let settingsPaneKind: UInt16 = 11
    /// An Apple Shortcut root row.
    public static let appleShortcutKind: UInt16 = 12
    /// A running process in the Kill Process scope.
    public static let processKind: UInt16 = 13
    /// An audio output or input device in the Switch Audio scopes.
    public static let audioDeviceKind: UInt16 = 14
    /// A timer, pomodoro, or keep-awake row.
    public static let timerKind: UInt16 = 15
    /// A text action row in the text scope.
    public static let textActionKind: UInt16 = 16
    /// A typed `#hex` colour row; `iconKey` is `"color:rrggbbaa"`.
    public static let colorKind: UInt16 = 17
    /// A drawn number, coin, dice, or password generator row.
    public static let generatorKind: UInt16 = 18
    /// Another app's open window in the Switch Windows scope.
    public static let windowKind: UInt16 = 19
    /// A menu bar item of another app in the Search Menu Items scope.
    public static let menuItemKind: UInt16 = 20
    public static let lookupKind: UInt16 = 21
    /// A recent editor project or an Obsidian vault; `iconKey` is its absolute path.
    public static let projectKind: UInt16 = 22
    /// An Obsidian markdown note; `iconKey` is its absolute path.
    public static let noteKind: UInt16 = 23
    public static let outputLineKind: UInt16 = 24
    public static let packageKind: UInt16 = 25
    public static let passwordItemKind: UInt16 = 26
    public static let systemStatKind: UInt16 = 27
    public static let ipAddressKind: UInt16 = 28
    public static let speedResultKind: UInt16 = 29
    public static let bluetoothDeviceKind: UInt16 = 30
    public static let wifiNetworkKind: UInt16 = 31
    public static let storeEntryKind: UInt16 = 32
    public static let storeFileKind: UInt16 = 33
    public static let storeLineKind: UInt16 = 34
    public static let storeNoticeKind: UInt16 = 35
    public static let fileSelectionKind: UInt16 = 36
    public static let pluginTemplateKind: UInt16 = 37
    public static let tabKind: UInt16 = 38
    public static let trackKind: UInt16 = 39
    /// Browser history web page or a page visited in Flash's web panel (`iconKey` is its URL).
    public static let webPageKind: UInt16 = 40
    public static let bookmarkKind: UInt16 = 41
    /// One screenshot file (`iconKey` and `stable_id` hold its absolute path).
    public static let screenshotKind: UInt16 = 42
    /// A calendar event row in Up Next or My Schedule.
    public static let calendarEventKind: UInt16 = 43
    /// One contact email address or phone number row.
    public static let contactKind: UInt16 = 44
    /// One open or session-completed reminder row.
    public static let reminderKind: UInt16 = 45
    /// One Apple Notes row.
    public static let appNoteKind: UInt16 = 46
    /// One static Unicode emoji entry (`Scope::Emoji`).
    public static let emojiKind: UInt16 = 47
    /// One `!bang` search shortcut entry (`PluginId::BANGS`).
    public static let bangKind: UInt16 = 48
    /// One built-in local Markdown note row (`Scope::FlashNotes`).
    public static let flashNoteKind: UInt16 = 49
    /// One built-in local task row (`Scope::FlashTasks`).
    public static let flashTaskKind: UInt16 = 50
    /// One discovered local Git repository (`PluginId::GIT_REPOS`).
    public static let gitRepoKind: UInt16 = 51
    /// One parsed `~/.ssh/config` host entry (`PluginId::SSH_HOSTS`).
    public static let sshHostKind: UInt16 = 52
    /// One Cron or Regex tester row (`PluginId::DEV_TESTER`).
    public static let devTesterKind: UInt16 = 53
}

/// A delivered block of results. `SearchSession` holds at most one; the core's own block is freed
/// when it lets go of it.
@MainActor
public protocol RowBlock: AnyObject {
    var queryNo: UInt64 { get }
    var blockNo: UInt64 { get }
    var count: Int { get }
    /// Copies one row's strings; only visible rows are read.
    func row(at index: Int) -> ResultRow?
    /// The row's plugin and slot, stable across the blocks of one query: the item a kept selection
    /// follows. Nil when unknown.
    func identity(at index: Int) -> RowIdentity?
}

/// Which item a row shows: its plugin and its slot in that plugin's view.
public struct RowIdentity: Equatable, Hashable, Sendable {
    public var plugin: UInt16
    public var slot: UInt32

    public init(plugin: UInt16, slot: UInt32) {
        self.plugin = plugin
        self.slot = slot
    }

    /// True for a row of the section that ends a root list ("Use … with").
    public var isFallback: Bool { plugin == PluginID.fallbacks }
}

/// A core `ResultBlock` read in place.
public final class CoreRowBlock: RowBlock {
    public let block: ResultBlock

    public init(_ block: ResultBlock) {
        self.block = block
    }

    public var queryNo: UInt64 { block.queryNo }
    public var blockNo: UInt64 { block.blockNo }
    public var count: Int { block.count }

    public func row(at index: Int) -> ResultRow? {
        guard let record = try? block.record(at: index) else { return nil }
        return ResultRow(
            title: record.title, subtitle: record.subtitle, iconKey: record.iconKey, accessory: record.accessory,
            kind: record.kind,
            matches: record.matches.map { Int($0.0)..<(Int($0.0) + Int($0.1)) })
    }

    public func identity(at index: Int) -> RowIdentity? {
        guard let record = try? block.record(at: index) else { return nil }
        return RowIdentity(plugin: record.plugin, slot: record.slot)
    }
}

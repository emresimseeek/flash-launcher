import AppKit
import Carbon.HIToolbox
import FlashCore
import Quartz

/// While true, the empty window is built when the panel hides, so a show makes no core call.
/// False is the named fallback: the block is built on show.
public let prefetchHome = true

/// Services and seams injected into `LauncherController`.
@MainActor
public struct LauncherDependencies {
    public var presenter: PanelPresenter
    public var decorations: RowDecorations?
    public var announcer: Announcer
    public var probe: TimingProbe
    public var log: LogSink
    public var scheduler: Scheduler
    public var notificationCenter: NotificationCenter
    public var previewPanel: PreviewPanel?

    public init(
        presenter: PanelPresenter, decorations: RowDecorations?, announcer: Announcer, probe: TimingProbe,
        log: LogSink, scheduler: Scheduler = MainScheduler(),
        notificationCenter: NotificationCenter = NSWorkspace.shared.notificationCenter,
        previewPanel: PreviewPanel? = nil
    ) {
        self.presenter = presenter
        self.decorations = decorations
        self.announcer = announcer
        self.probe = probe
        self.log = log
        self.scheduler = scheduler
        self.notificationCenter = notificationCenter
        self.previewPanel = previewPanel
    }
}

/// The panel's behaviour: show and hide, typing, keys, mouse, Enter, the empty window and the
/// action list.
@MainActor
public final class LauncherController: NSObject {
    public let panel: LauncherPanel
    public let content: PanelContentView
    /// The ⌘K list's window, made with the launcher and attached to it while the list is open.
    public let actionsWindow: ActionsWindow
    public let session: SearchSession
    let presenter: PanelPresenter
    let decorations: RowDecorations?
    let announcer: Announcer
    let probe: TimingProbe
    let log: LogSink
    let scheduler: Scheduler
    let notificationCenter: NotificationCenter
    private var observers: [NSObjectProtocol] = []
    var screen: ScreenFrames?
    /// Active `[ui] window_size` preset (`compact`, `default`, `large`).
    public var windowSizePreset: FlashLauncherSize = .default
    /// Active responsive window preset (`default`, `studio`, or `browser`) driven by scope/plugin/web panel.
    public internal(set) var activeWindowPreset: WindowPreset = .default
    /// Keyword that triggered a zero-Enter instant plugin scope so empty Backspace restores it.
    var instantEntryKeyword: String?
    /// Current `[launcher]` options applied from the core.
    public var launcherOptions = LauncherOptions()
    /// Screen provider called once per show and on first-show warm-up; injectable for tests.
    public var screenProvider: @MainActor (ShowOnPolicy) -> ScreenFrames? = { livePanelScreen(policy: $0) }
    /// Optional keyboard input source switcher owned by `AppDelegate` or injected in tests.
    public var inputSourceSwitch: InputSourceSwitch?
    /// Hosts pushed plugin pages (Detail, Reading, Form) and Grid/Agenda layouts in the list area.
    public var pageHost: PluginPageHost? { didSet { wirePageHostCallbacks() } }
    /// Holds M6a Rich UI state (toast banner, floating HUD, confirmation hook).
    public let richUI = RichUIControllerState()
    /// Hosts the in-app web panel (`WKWebView`) in the launcher's list area.
    public var webPanel: WebPanelController? {
        didSet { wireWebPanelCallbacks() }
    }
    /// Last applied WebPanel actions signature so live-page ticks never flicker an open ⌘K menu.
    var lastWebPanelActionsSignature: WebPanelActionsSignature?
    /// Pending Pop-to-Root reset timer scheduled on hide when `popToRootSeconds > 0`.
    var popToRootWork: (any ScheduledWork)?
    /// True while hidden with a root search preserved for Pop to Root.
    public internal(set) var isKeepingRootSearch = false
    /// True when `RESULTS_STALE` arrived while a root search was preserved across a hide.
    var staleWhileHidden = false
    var isSettingSelection = false
    private var pendingShowTimeNanoseconds: UInt64 = 0
    var keyTimeNanoseconds: UInt64 = 0
    var textTimeNanoseconds: UInt64 = 0
    /// The query of the last rows line (timing mode): a root query's second block is its files block.
    var lastRowsQueryNo: UInt64 = 0
    var lastFilesQueryNo: UInt64 = 0
    /// Start timestamp for an active browser history or bookmarks scope entry waiting for its first
    /// non-loading block (`scope_entry browser_history|bookmarks first_rows_ms=<n> rows=<n>`).
    var pendingBrowserScopeEntry: (scope: SessionScope, startedNs: UInt64)?
    /// Tells when the fast block's rows are on screen; nil loads a files block at once (the logic
    /// tests that do not test the hold).
    public var frames: FrameSignal?
    /// The root query whose fast rows wait for their frame, with that wait and its time limit.
    var fastFrame: (queryNo: UInt64, waits: [any ScheduledWork])?
    /// When the files block now held reached main; nil when none is held.
    var heldArrivalNanoseconds: UInt64?
    /// The fast block's first rows, copied when its frame wait starts: while a files block is held
    /// the session holds only that block, yet the table still shows the fast layout and may make a
    /// row view for it. Plain values, so the session stays the only owner of a block.
    var heldFastRows: (start: Int, rows: [ResultRow]) = (0, [])
    /// A view that is not on a display gets no frame callback, so a held block waits at most this.
    static let fastFrameLimit: Duration = .milliseconds(100)
    private var isRefreshQueued = false
    /// The one-time work of a first show was done while the panel was hidden.
    public private(set) var isFirstShowPrepared = false
    public internal(set) var layout = HomeLayout(rowCount: 0, sections: nil)
    /// Staged update surfaced as a top row on the empty home screen (never a footer pill).
    public private(set) var readyUpdate: ReadyUpdate?
    /// True while the user's highlight is on the top `Update Available` home row.
    public internal(set) var updateRowSelected = false
    /// Invoked when the user activates the top `Update Available` row.
    public var onInstallUpdate: (@MainActor () -> Void)?
    /// Invoked when a Root Search widget card or `⌥⌘1–9` shortcut dispatches an action.
    public var onWidgetAction: (@MainActor (WidgetActionOutcomeDTO) -> Void)?
    /// Invoked for direct native widget card events (media seek, weather unit toggle/refresh).
    public var onWidgetCardEvent: (@MainActor (WidgetCardEvent) -> Void)?
    /// Invoked whenever Root Search widget visibility changes so live feeds pay 0 idle CPU.
    public var onWidgetVisibilityChanged: (@MainActor (Bool, WidgetsSnapshotDTO?) -> Void)?
    /// Latest `[widgets]` snapshot from Rust core (`nil` or `enabled == false` keeps the strip hidden).
    public internal(set) var widgetsSnapshot: WidgetsSnapshotDTO?

    var hasUpdateHomeRow: Bool {
        readyUpdate != nil && session.holdsHome && session.queryIsEmpty
    }

    /// Surfaces or clears a verified staged update as the top row of the empty home list.
    public func setUpdateReady(_ update: ReadyUpdate?) {
        readyUpdate = update
        if update == nil {
            updateRowSelected = false
        } else if session.holdsHome && session.queryIsEmpty {
            updateRowSelected = true
        }
        refreshContent()
        syncTableSelection()
        updateFooter()
    }

    func activateUpdateRowIfSelected() -> Bool {
        guard updateRowSelected, hasUpdateHomeRow else { return false }
        hide(.action)
        onInstallUpdate?()
        return true
    }

    /// A line shown instead of results while the query is empty, or nil.
    public var statusLine: String? {
        didSet {
            session.messageCoversEmptyQuery = statusLine != nil
            if isShown { refreshContent() }
        }
    }
    /// True when the core never started: the panel can only show `statusLine`.
    public var isCoreUnavailable = false
    /// A one-shot message from a running script or plugin; cleared on hide, typing, or scope change.
    var transientMessage: String?
    /// Last key event handled as a page jump so multi-selector bindings (⌥↑/⌥↓) act once per event.
    weak var lastHandledPageEvent: NSEvent?
    /// Test hook: overrides `NSApp.currentEvent` when exercising `control(_:textView:doCommandBy:)`.
    public var currentEventOverride: NSEvent?
    public internal(set) var isShown = false
    /// Compact mode's one grow of this show has happened; reset at each hide. Expanded mode is at the
    /// full height from the first frame, whatever this says.
    public internal(set) var grown = false
    /// Rows that carry a ⌘ digit keycap.
    static let digitRows = 9
    /// The beat a hidden launcher closes a preview that is still on screen again, and how many
    /// beats it tries: the preview animates out and can take the key the launcher leaves, so one
    /// close may not take; a second at most is how long that animation runs.
    static let previewCloseBeat: Duration = .milliseconds(50)
    static let previewCloseTries = 20
    /// Bands the first-show warm-up draws the panel in.
    static let warmUpBandCount = 4
    /// The rects the first-show warm-up drew, for the tests.
    private(set) var warmUpRects: [NSRect] = []
    // The app titles that two app rows of the held block share, read once per block.
    // Keyed by block and query number, which a process never reuses, unlike a freed block's address.
    private var sharedTitles: (block: BlockID?, titles: Set<String>) = (nil, [])

    struct BlockID: Equatable {
        let queryNo: UInt64
        let blockNo: UInt64
    }

    /// The app titles shown by more than one app row of the held block: one pass per block over its
    /// rows into a reused set, never per frame.
    func sharedAppTitles() -> Set<String> {
        guard let block = session.block else { return [] }
        let id = BlockID(queryNo: block.queryNo, blockNo: block.blockNo)
        if sharedTitles.block == id { return sharedTitles.titles }
        var seen = Set<String>()
        var shared = Set<String>()
        for index in 0..<block.count {
            guard let row = block.row(at: index), row.kind == ResultRow.appKind else { continue }
            if !seen.insert(row.title).inserted { shared.insert(row.title) }
        }
        sharedTitles = (id, shared)
        return shared
    }

    /// From the show's own frame set until the hide: the resize probe lines are written then.
    var countsResizes = false
    // The one chain that closes a hidden launcher's preview again on a beat.
    var previewCloseWork: (any ScheduledWork)?

    /// Every panel frame set, counted: a block, a scope, a message or ⌘K never sets one.
    public internal(set) var frameSets = 0
    public var strategy: ActivationStrategy { presenter.strategy }
    public internal(set) var lastHideReason: HideReason?
    /// Called when an app opened (nil) or failed to open (the error).
    public var onOpenResult: (@MainActor (_ path: String, _ error: (any Error)?) -> Void)?
    /// Performs every action that is not opening an app; set by the app delegate.
    public var executor: ActionExecutor?
    /// The calls the action list makes (pins, hidden suggestions).
    public var core: CoreClient?
    /// Opens the settings window (on an item's page).
    public var onOpenSettings: (@MainActor (SettingsTarget) -> Void)?
    /// Tab on a typed Root Search query; true when Quick AI took it, false leaves Tab to Clipboard History.
    public var onQuickAiTab: (@MainActor (String) -> Bool)?
    /// Typing `"? "` in Root Search; true when Inline Quick AI took it inside the launcher panel.
    public var onInlineQuickAiPrefix: (@MainActor (_ prompt: String, _ submit: Bool) -> Bool)?
    /// Opens Settings > Quicklinks pre-filled with a file path and name.
    public var onSaveAsQuicklink: (@MainActor (_ name: String, _ path: String) -> Void)?
    /// Opens Settings > Snippets pre-filled with clip text.
    public var onSaveAsSnippet: (@MainActor (_ text: String) -> Void)?
    /// Copies PNG image data to the pasteboard.
    public var onCopyPNG: (@MainActor (Data) -> Void)?
    /// Pastes plain text into the previous frontmost app.
    public var onPastePlainText: (@MainActor (String) -> Void)?
    /// Lazy overlays built on first use so cold show allocates zero views for them.
    public internal(set) var clipEditorView: ClipEditorView?
    public internal(set) var clipRenameView: ClipRenameView?
    public internal(set) var qrCodeView: QRCodeView?
    public internal(set) var argumentStripView: ArgumentStripView?
    /// Per-block argument lookup cache so arrow navigation avoids repeating FFI calls.
    var argumentBlockCache: (queryNo: UInt64, blockNo: UInt64, rows: [Int: [ArgumentSpec]])?
    var lastArgumentSelection: (queryNo: UInt64, blockNo: UInt64, row: Int)?
    /// Called when entering the Kill Process scope to refresh the process list.
    public var onProcessesScope: (@MainActor () -> Void)?
    /// Called when leaving the Kill Process scope or hiding the panel from it.
    public var onLeaveProcessesScope: (@MainActor () -> Void)?
    /// Called when entering the System Monitor scope.
    public var onMonitorScope: (@MainActor () -> Void)?
    /// Called when leaving the System Monitor scope or hiding the panel from it.
    public var onLeaveMonitorScope: (@MainActor () -> Void)?
    /// Called when entering the IP Address scope.
    public var onIpAddressesScope: (@MainActor () -> Void)?
    /// Called when leaving the IP Address scope or hiding the panel from it.
    public var onLeaveIpAddressesScope: (@MainActor () -> Void)?
    /// Called when entering the Bluetooth Devices scope.
    public var onBluetoothScope: (@MainActor () -> Void)?
    /// Called when leaving the Bluetooth Devices scope or hiding the panel from it.
    public var onLeaveBluetoothScope: (@MainActor () -> Void)?
    /// Called when entering the Wi-Fi scope.
    public var onWifiScope: (@MainActor () -> Void)?
    public var onStoreInstallAuth: (@MainActor () -> Void)?
    /// Called when leaving the Wi-Fi scope or hiding the panel from it.
    public var onLeaveWifiScope: (@MainActor () -> Void)?
    /// Called when entering an audio scope (`true` = output, `false` = input).
    public var onAudioScope: (@MainActor (Bool) -> Void)?
    /// Called when leaving an audio scope or hiding the panel from it.
    public var onLeaveAudioScope: (@MainActor () -> Void)?
    /// Called when entering Switch Windows with the front app pid captured per scope entry rules.
    public var onOpenWindowsScope: (@MainActor (_ frontPID: pid_t) -> Void)?
    /// Called when leaving Switch Windows or hiding the panel from it.
    public var onLeaveOpenWindowsScope: (@MainActor () -> Void)?
    /// Called when a ⌘K row action targets an `open_windows:<token>` row.
    public var onWindowRowAction: (@MainActor (_ kind: RowActionKind, _ token: String) -> Void)?
    /// Empty-state message shown in `.openWindows` while reading or when empty.
    public var openWindowsEmptyText: String = "Reading windows\u{2026}"
    /// Called when entering Search Menu Items with the front app pid and name.
    public var onMenuItemsScope: (@MainActor (_ frontPID: pid_t, _ appName: String?) -> Void)?
    /// Called when leaving Search Menu Items or hiding the panel from it.
    public var onLeaveMenuItemsScope: (@MainActor () -> Void)?
    /// Empty-state message shown in `.menuItems` while reading or when empty.
    public var menuItemsEmptyText: String = "Reading menus\u{2026}"
    /// App-object scope hooks, front-app override, and Show Info / summary-row performers.
    public var appObjects = AppObjectsHooks()
    /// Called when entering the Projects scope so the app can supply Xcode recents off main.
    public var onProjectsScope: (@MainActor () -> Void)?
    /// Called when the launcher enters the Bookmarks scope so Safari bookmarks can be supplied.
    public var onBookmarksScope: (@MainActor () -> Void)?
    /// Called when entering or refreshing the Screenshots scope so folders are scanned off main.
    public var onScreenshotsScope: (@MainActor () -> Void)?
    /// Called when leaving or hiding the Screenshots scope so the core feed clears immediately.
    public var onLeaveScreenshotsScope: (@MainActor () -> Void)?
    /// Pins a loaded clipboard or preview image to a floating borderless overlay.
    public var onPinImageToScreen: (@MainActor (NSImage) -> Void)?
    /// Pins an image file (such as a screenshot) to a floating borderless overlay.
    public var onPinFileToScreen: (@MainActor (URL) -> Void)?
    /// Adds one or more file paths to the floating drag-and-drop File Shelf.
    public var onAddPathsToFileShelf: (@MainActor ([String]) -> Void)?
    /// Opens the transparent full-screen Screen Ruler overlay.
    public var onOpenScreenRuler: (@MainActor () -> Void)?
    var screenshotsMessage: String?
    public var personal = PersonalScopeHooks()
    /// "Dismiss" on the release-notes row.
    public var onDismissWhatsNew: (@MainActor () -> Void)?
    /// True after an update until the release notes are opened or dismissed: the notes row then
    /// leads the empty window and wears an accent badge.
    public var isReleaseNotesPending: (@MainActor () -> Bool)?
    /// A copy the user asked for (Copy Name).
    public var onCopy: (@MainActor (String) -> Void)?
    /// Copies plain text marked as Flash's own write so clipboard history skips it (Copy Link).
    public var onCopyMarked: (@MainActor (String) -> Void)?
    /// An action-list call failed (non-nil) or succeeded (nil).
    public var onActionStatus: (@MainActor (String?) -> Void)?
    /// Status line from an app or file row action (nil clears the line of its kind).
    public var onRowActionStatus: (@MainActor (_ text: String?, _ kind: ActionFailureKind) -> Void)?
    /// Queries running apps only when ⌘K or a shortcut inspects a running-only entry.
    public var runningApps: RunningApps = SystemRunningApps()
    /// Performs Quit, Force Quit, Hide, Restart, Show Package Contents and Move to Trash for apps.
    public var appActions: AppActionPerformer?
    /// Performs Move to Trash, Duplicate, Open in Terminal and Open With for files.
    public var fileActions: FileActionPerformer?
    /// Opens a resolved terminal app with a structured payload from the core.
    public var terminalOpener: TerminalOpener?
    /// Builds Open With app lists.
    public var fileOperations: FileOperations = WorkspaceFileOperations()
    /// Presents the system Share picker anchored to the selected file row.
    public var sharePicker: SharePickerPresenter = SystemSharePicker()
    /// Looks up the reveal path of an app by bundle id (from the catalog's in-memory mirror).
    public var appRevealPath: (@MainActor (String) -> String?)?
    /// Notifies the file feed that a trashed file is gone so it leaves the index at once.
    public var onFileGone: (@MainActor (String) -> Void)?
    /// True while the system Share picker popover is open (resign is ignored like Quick Look).
    var isSharePickerOpen = false
    /// The file path currently open in the Open With sub-list of ⌘K.
    var openWithPath: String?
    /// Every show, after the frame is set (tests count core calls around it).
    public var onShown: (@MainActor () -> Void)?
    /// The clipboard scope opened: the watcher checks the pasteboard at once, so a copy made a moment
    /// ago is already listed.
    public var onClipboardScope: (@MainActor () -> Void)?
    /// Clips left the history (a delete or Delete Recent): copies of the latest clip kept elsewhere follow.
    public var onClipHistoryRemoved: (@MainActor (ClipHistoryRemoval) -> Void)?
    /// The name of the app in front when the panel showed (mode A keeps it frontmost); the paste verb
    /// names it.
    public var frontAppName: @MainActor () -> String? = { NSWorkspace.shared.frontmostApplication?.localizedName }
    public internal(set) var shownOverApp: String?
    public internal(set) var shownOverPid: pid_t?
    /// Reads the selection of the app shown over (Accessibility only); nil while
    /// `quicklinks.pass_selected_text` is off.
    public var readSelectionForArgument:
        (@MainActor (_ pid: pid_t, _ done: @escaping @MainActor (String?) -> Void) -> Void)?
    /// Reads the frontmost app's name and pid when the panel opens; injectable for tests.
    public var frontAppInfo: @MainActor () -> FrontApp? = { FrontApp.frontmost() }
    /// State for the `.text` scope (source header, cut fallback header, miss message).
    public var textScopeState = TextScopeState(source: .selection)
    /// Invoked when leaving `.text` scope or hiding so `SelectionEntry` cancels any pending read.
    public var onCancelSelection: (@MainActor () -> Void)?
    /// Invoked when the user picks the Selected Text command from inside the panel.
    public var onOpenSelectedText: (@MainActor (SelectionOrigin) -> Void)?
    /// Submits a Bitwarden master password buffer (wiped by the callee immediately after FFI call).
    public var onUnlockBitwarden: (@MainActor (SecretBuffer) -> Void)?
    /// Fired when the Bitwarden master-password field gains or loses focus so the key tap drops keys.
    public var onUnlockFocusChanged: (@MainActor (Bool) -> Void)?
    /// True while the panel is prompting for the Bitwarden master password.
    public internal(set) var isUnlockingBitwarden = false
    var unlockInFlight = false
    var unlockErrorText: String?
    let clipboardPreviewCoordinator = ClipboardPreviewCoordinator()
    /// Preserves a front app captured before `openTextScope` so `show()` does not overwrite it.
    var pendingFrontApp: FrontApp?
    /// Every hide, before the query is reset: a line meant for one look at the panel ends here.
    public var onHidden: (@MainActor () -> Void)?
    /// Quick Look of the selected file row; owned here for the app's life (the panel holds its data
    /// source and delegate unretained).
    public let quickLook: QuickLookController
    /// The file index's last status, for the files scope's empty state.
    public var filesStatus: IndexStatus? {
        didSet { if isShown, session.scope == .files, session.queryIsEmpty { refreshContent() } }
    }
    /// Without Full Disk Access the files scope says what is not searched.
    public var isFilesAccessDenied = false
    /// A scan failed (or the core refused the blocked list): the scope says so before anything else.
    public var hasFilesFailed = false
    /// The blocked-list test: a row there is never opened, statted or previewed.
    public var isBlockedPath: @MainActor (String) -> Bool = { _ in false }
    /// The home folder, shown as `~` in a file row's folder text.
    public var homeFolder = NSHomeDirectory()
    /// The installed plugins, as the core last reported them.
    public internal(set) var plugins: [InstalledPlugin] = []
    /// The app that was in front before a preview activated Flash.
    var reactivateAfterPreview: NSRunningApplication?
    /// Other apps' clicks while the preview is open.
    var clickMonitor: Any?
    /// Another app's activation while the preview is open.
    var activationObserver: NSObjectProtocol?

    public init(session: SearchSession, dependencies: LauncherDependencies) {
        self.quickLook = QuickLookController(panel: dependencies.previewPanel ?? SystemPreviewPanel())
        self.panel = LauncherPanel()
        self.content = PanelContentView(announcer: dependencies.announcer)
        self.actionsWindow = ActionsWindow(list: content.actionList)
        self.session = session
        self.presenter = dependencies.presenter
        self.decorations = dependencies.decorations
        self.announcer = dependencies.announcer
        self.probe = dependencies.probe
        self.log = dependencies.log
        self.scheduler = dependencies.scheduler
        self.notificationCenter = dependencies.notificationCenter
        super.init()
        panel.contentView = content
        panel.delegate = self
        panel.onHideCommand = { [weak self] in self?.hide(.command) }
        panel.onCommand = { [weak self] command in self?.run(command) }
        panel.onRowShortcut = { [weak self] shortcut in self?.runRowShortcut(shortcut) ?? false }
        panel.onWebPanelEvent = { [weak self] event in self?.handleWebPanelKeyEvent(event) ?? false }
        panel.canOpenKindFilter = { [weak self] in self?.session.scope == .clipboard }
        content.onKindFilterChange = { [weak self] kinds in self?.session.setClipFilter(kinds: kinds, tag: "") }
        content.onClipTagChange = { [weak self] tag in self?.session.setClipFilter(kinds: [], tag: tag) }
        content.onWebBack = { [weak self] in self?.performWebPanelAction(.webBack) }
        content.onWebForward = { [weak self] in self?.performWebPanelAction(.webForward) }
        content.onWebReload = { [weak self] in self?.performWebPanelAction(.webReload) }
        content.onWebAddressClick = { [weak self] in self?.beginWebAddressEdit() }
        content.onWebAddressSubmit = { [weak self] raw in self?.submitWebAddress(raw) }
        content.onWebAddressCancel = { [weak self] in self?.cancelWebAddressEdit() }
        content.field.delegate = self
        content.unlockField.delegate = self
        content.table.dataSource = self
        content.table.delegate = self
        content.table.target = self
        content.table.doubleAction = #selector(doubleClicked(_:))
        content.actionList.onRun = { [weak self] id in self?.runAction(id) }
        content.actionList.onPickOpenWith = { [weak self] app in self?.pickOpenWith(app) }
        content.actionList.appIcon = { url in NSWorkspace.shared.icon(forFile: url.path(percentEncoded: false)) }
        content.actionList.onClose = { [weak self] in self?.closeActions() }
        content.actionList.onHeightChange = { [weak self] in self?.placeActions() }
        actionsWindow.delegate = self
        actionsWindow.onCommand = { [weak self] command in self?.panel.perform(command) ?? false }
        wirePinOverlayPreview()
        content.enterButton.onClick = { [weak self] in
            guard let self else { return }
            if self.isUnlockingBitwarden {
                self.submitBitwardenUnlock()
                return
            }
            self.flushHeldReload()
            if self.activateUpdateRowIfSelected() {
                return
            }
            self.session.activate()
        }
        content.actionsButton.onClick = { [weak self] in self?.run(.actions) }
        panel.previewController = { [weak self] in
            guard let self, self.isShown else { return nil }
            return self.quickLook
        }
        quickLook.onKey = { [weak self] key in self?.previewKey(key) }
        session.delegate = self
        bindStoreMarketplace()
        wireEmojiGridCallbacks()
        let hidingEvents: [Notification.Name] = [
            NSWorkspace.willSleepNotification, NSWorkspace.sessionDidResignActiveNotification,
            NSWorkspace.activeSpaceDidChangeNotification,
        ]
        for name in hidingEvents {
            observers.append(
                notificationCenter.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.hide(.system) }
                })
        }
    }

    /// Stops listening for system events (quit).
    public func stop() {
        freeWebPanel()
        cancelPopToRoot()
        inputSourceSwitch?.stop()
        for observer in observers {
            notificationCenter.removeObserver(observer)
        }
        observers.removeAll()
    }

    // MARK: show and hide

    /// The screen the panel should open on now.
    private func currentScreen() -> ScreenFrames? {
        screenProvider(launcherOptions.showOn)
    }

    /// The launcher hotkey: show when hidden, hide when visible.
    public func toggle(press: HotKeyPress? = nil) {
        if isShown {
            hide(.toggle)
        } else {
            show(press: press)
        }
    }

    public func show(press: HotKeyPress? = nil) {
        guard !isShown else { return }
        let wasKeepingRootSearch = isKeepingRootSearch
        let needsStaleRerun = staleWhileHidden
        cancelPopToRoot()
        transientMessage = nil
        isShown = true
        previewCloseWork?.cancel()
        previewCloseWork = nil
        if let pending = pendingFrontApp {
            pendingFrontApp = nil
            shownOverApp = pending.name
            shownOverPid = pending.pid
            appObjects.shownOverBundleID = pending.bundleID
        } else {
            onCancelSelection?()
            let front = frontAppInfo()
            shownOverApp = front?.name ?? frontAppName()
            shownOverPid = front?.pid
            appObjects.shownOverBundleID = front?.bundleID
        }
        try? core?.setFrontApp(appObjects.frontAppOverride ?? appObjects.shownOverBundleID ?? "")
        pendingShowTimeNanoseconds = press?.handlerTime ?? 0
        keyTimeNanoseconds = 0
        var work = ShowWork(isEnabled: probe.isEnabled)
        // The screen is chosen once per show; row changes keep it.
        screen = currentScreen()
        work.mark()
        // Whatever would grow compact mode at once (a scope, a status line, an unstarted core) opens
        // it at full height, so this show never resizes; decided before any refresh can grow it.
        let hasWebPanel = prepareWebPanelForShow()
        grown = !compactHolds || hasWebPanel
        if wasKeepingRootSearch, needsStaleRerun, !session.queryIsEmpty, session.scope == .root {
            session.resultsStale(visible: true)
        }
        if session.isExpanded, session.canShowHome, session.needsHomeRefresh(prefetch: prefetchHome), !isCoreUnavailable
        {
            session.refreshHome()
        }
        refreshContent()
        // A prefetch already loaded these lines while the panel was hidden; loading them again
        // would build every row view a second time inside the measured show.
        if tableNeedsReload {
            reloadTable()
        }
        if hasUpdateHomeRow {
            updateRowSelected = true
        }
        syncTableSelection()
        if updateRowSelected {
            updateFooter()
        }
        setPanelFrame()
        work.mark()
        inputSourceSwitch?.willShow()
        work.mark()
        presenter.show(panel)
        countsResizes = true
        work.mark()
        // The panel comes back key with the field still editing (hiding orders it out and keeps
        // its first responder). Making the field first responder again would end that editing
        // session and start a new one, which costs a few milliseconds inside the measured show
        // and wakes the system's text-input services twice.
        focusWebPanelAfterShow()
        (content.field.currentEditor() as? NSTextView)?.allowsUndo = true
        onShown?()
        work.mark()
        let handlerTime = pendingShowTimeNanoseconds
        let segments = work
        probe.afterNextFrame(of: content) { [weak self] target, timestamp, duration in
            // The last part runs to this callback: the layout and drawing of the run-loop turn that
            // ordered the panel in, and any wait for the display. Both lines are written after the
            // frame, so no file write lands inside the measured interval.
            var parts = segments
            parts.mark()
            guard let self else { return }
            let scopeSuffix = self.session.scope == .text ? " scope=text" : ""
            self.probe.write(
                "show \(handlerTime) \(self.keyTimeNanoseconds) \(target) \(timestamp) \(duration)\(scopeSuffix)")
            self.probe.write("show-work \(parts.line)")
        }
    }

    /// Shows the panel to say why an action failed; Esc hides it as usual.
    public func showMessage() {
        if isShown {
            refreshContent()
        } else {
            show()
        }
    }

    public func hide(_ reason: HideReason, cancelSelection: Bool = true) {
        performHide(reason, cancelSelection: cancelSelection) { presenter, panel in
            presenter.hide(panel)
        }
    }

    /// Hides the panel right before focusing `pid`'s window.
    public func hideForOpening(pid: pid_t) {
        performHide(.action, cancelSelection: true) { presenter, panel in
            presenter.hideForOpening(panel, pid: pid)
        }
    }

    /// Hides the panel handing activation over to `pid` (full screen, hide app).
    public func hideHandingOver(pid: pid_t) {
        performHide(.action, cancelSelection: true) { presenter, panel in
            presenter.hideHandingOver(panel, pid: pid)
        }
    }

    private func performHide(
        _ reason: HideReason,
        cancelSelection: Bool,
        presentHide: (PanelPresenter, NSPanel) -> Void
    ) {
        guard isShown else { return }
        heldArrivalNanoseconds = nil
        heldFastRows = (0, [])
        endFastFrameWait()
        quickLook.close()
        onPanelHideTransientScopes()
        if isSharePickerOpen {
            isSharePickerOpen = false
            sharePicker.close()
        }
        stopWatchingClicks()
        if let app = reactivateAfterPreview {
            reactivateAfterPreview = nil
            if NSApp.isActive { app.activate(options: []) }
        }
        isShown = false
        exitBitwardenUnlock(refocusSearch: false)
        dismissInlineQuickAi(clearField: false)
        transientMessage = nil
        grown = false
        countsResizes = false
        session.clearPendingActions()
        lastHideReason = reason
        probe.cancelPendingFrames()
        closeActions()
        closeOverlays()
        argumentBlockCache = nil
        lastArgumentSelection = nil
        clearClipboardPreviewCache()
        ResultRowView.clearHover(in: content.table)
        inputSourceSwitch?.willHide()
        content.widgetStrip.setModifierHeld(false)
        onWidgetVisibilityChanged?(false, widgetsSnapshot)
        onHidden?()
        try? core?.setFrontApp("")
        appObjects.onLeaveFileSelectionScope?()
        appObjects.onLeaveFrontTabScope?()
        appObjects.onLeaveNowPlayingScope?()
        clearTextScopeInput(cancelSelection: cancelSelection)
        let keepsWebPanel = handleHideForWebPanel()
        let keepsRootSearch =
            launcherOptions.popToRootSeconds > 0
            && session.scope == .root
            && !session.queryIsEmpty
            && reason.keepsRootSearch
        if keepsWebPanel {
            cancelPopToRoot()
        } else if keepsRootSearch {
            schedulePopToRoot(afterSeconds: launcherOptions.popToRootSeconds)
        } else {
            cancelPopToRoot()
            resetQuery()
        }
        presentHide(presenter, panel)
        // `orderOut` animates the preview out, so it is still on screen when the launcher leaves,
        // and AppKit makes "the window object immediately behind" key in its place: the preview,
        // which then stays. One chain closes it again on a beat until it is gone (bounded), and
        // the key handler restarts that chain once the preview holds the key.
        closePreviewUntilGone(tries: Self.previewCloseTries)
        if !keepsRootSearch {
            homeInputsChanged()
        }
    }

    func resetQuery() {
        dismissWebPanelForTransition()
        notifyLeavingTransientScope(previous: session.scope, next: .root)
        // The empty window that was on screen stays held until the hide's prefetch replaces it, so
        // its row views survive the hide when the new block reads the same, and the next show
        // draws nothing new.
        session.clear(keepingHome: prefetchHome && !isCoreUnavailable)
        content.field.stringValue = ""
        content.setPlaceholder(PanelContentView.rootPlaceholder)
        panel.fieldUndoManager.removeAllActions()
        refreshContent()
        reloadTable()
    }

    /// Something the empty window shows changed (a hide, stale data, `[home]`, `[ui]`, the release
    /// notes): build it again on the next main run-loop turn, once however many changes came in.
    public func homeInputsChanged() {
        guard !isCoreUnavailable, prefetchHome || isShown, !isRefreshQueued else { return }
        isRefreshQueued = true
        scheduler.schedule(after: .zero) { [weak self] in
            guard let self else { return }
            self.isRefreshQueued = false
            // Checked again now: a typed query, link block, or non-root scope is never replaced.
            guard self.session.canShowHome else { return }
            guard self.session.isExpanded else {
                // A visible panel keeps its rows until the next show; a hidden one must not bring
                // the empty window it still holds into compact mode.
                if !self.isShown, self.session.dropHome() {
                    self.refreshContent()
                    self.reloadTable()
                }
                return
            }
            guard self.isShown || prefetchHome else { return }
            self.session.refreshHome()
            if !self.isShown {
                self.warmVisibleRows()
                self.prepareFirstShow()
            }
        }
    }

    /// The first show after launch would otherwise pay inside the measured interval for work done
    /// once per process: the row views made and laid out, the symbols rasterized, the text system
    /// and the field editor set up, and the keyboard's language data read when the field takes
    /// the keyboard. All of it is done here once, with the panel still hidden: the content is
    /// sized for the screen it would open on and drawn into a bitmap that is thrown away, so
    /// nothing reaches the screen.
    func prepareFirstShow() {
        guard !isFirstShowPrepared, !isShown, session.block != nil else { return }
        isFirstShowPrepared = true
        screen = currentScreen()
        refreshContent()
        // Laid out and drawn at the height the first show opens at, so it pays for no new size.
        setPanelFrame()
        content.layoutSubtreeIfNeeded()
        // In bands, not the whole panel at once: `CALayer.renderInContext` opens transparency layers
        // the size of the drawn rect (five of the whole panel, 5.7 MB each at 2x, measured), and
        // malloc keeps those blocks after they are freed. Every view is still drawn once, at the
        // screen's scale.
        warmUpRects = warmUpBands(content.bounds, count: Self.warmUpBandCount)
        for band in warmUpRects {
            if let bitmap = content.bitmapImageRepForCachingDisplay(in: band) {
                content.cacheDisplay(in: band, to: bitmap)
            }
        }
        _ = panel.fieldEditor(true, for: content.field)
        if let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue() {
            _ = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages)
        }
    }

    /// Reads the first rows and their icons now, so the first frame after a show copies nothing
    /// out of the block and opens no icon file.
    private func warmVisibleRows() {
        guard let block = session.block else { return }
        let appearance = content.effectiveAppearance
        for index in 0..<min(block.count, PanelMetrics.maxVisibleRows) {
            if let row = block.row(at: index) {
                _ = decorations?.icon(for: row, appearance: appearance)
            }
        }
        refreshContent()
        reloadTable()
    }

    // MARK: content

    /// What the table last loaded: the block and the lines it was loaded with.
    var tableLines: TableLines?

    /// Block numbers are never reused within a process, unlike a freed block's address. The
    /// appearance is part of it because each row picks its icon variant for it.
    struct TableLines: Equatable {
        let queryNo: UInt64?
        let blockNo: UInt64?
        let layout: HomeLayout
        let appearance: NSAppearance.Name?
    }

    var currentTableLines: TableLines {
        TableLines(
            queryNo: session.block?.queryNo, blockNo: session.block?.blockNo, layout: layout,
            appearance: content.effectiveAppearance.matchedAquaName)
    }

    /// The rows on screen are not the ones the session and appearance call for.
    var tableNeedsReload: Bool { tableLines != currentTableLines }

    /// What the visible lines of the last reload showed. A new block with the same lines keeps the
    /// row views: a reload makes them again, and new views draw inside the next show.
    private var tableLook: TableLook?

    /// Command rows have no icon object to compare, so the appearance their symbols were drawn
    /// for is part of the look.
    private struct TableLook: Equatable {
        let appearance: NSAppearance.Name?
        let lines: [LineLook]
    }

    /// One visible line as drawn: the line, its row, the folder text and the icon image object.
    private struct LineLook: Equatable {
        let line: DisplayRow
        let row: ResultRow?
        let folder: String
        let image: ObjectIdentifier?
    }

    /// Reloads that made the row views again (the logic tests count them).
    public private(set) var tableReloads = 0
    /// Times the table took new lines or rows, by a reload or in place (the logic tests count them).
    public private(set) var tableLoads = 0

    /// A thumbnail arrived: the rows show their icons again.
    public func iconsChanged() {
        guard isShown else { return }
        flushHeldReload()
        content.table.reloadData()
        syncTableSelection()
    }

    func reloadTable() {
        let lines = currentTableLines
        let look = currentLook()
        if let look, look == tableLook, content.table.numberOfRows == layout.lines.count {
            tableLines = lines
            return
        }
        if let loaded = tableLines, loaded.appearance == lines.appearance,
            updateCellsInPlace(from: loaded.layout.lines)
        {
            tableLoads += 1
            tableLines = lines
            tableLook = look
            return
        }
        content.table.reloadData()
        tableReloads += 1
        tableLoads += 1
        tableLines = lines
        tableLook = look
    }

    /// Only the empty window is compared: it has at most a few dozen lines and is built again on
    /// every hide, while a search block is new on every keystroke and may hold many rows. It stays
    /// compared after the first key, so the rows kept until that query's block arrives are not
    /// made again.
    private func currentLook() -> TableLook? {
        guard session.holdsHome else { return nil }
        let appearance = content.table.effectiveAppearance
        let lines = layout.lines.map { line in
            guard case .row(let index) = line, let row = session.block?.row(at: index) else {
                return LineLook(line: line, row: nil, folder: "", image: nil)
            }
            let image = decorations?.icon(for: row, appearance: appearance)
            let folder =
                row.kind == ResultRow.appKind && sharedAppTitles().contains(row.title)
                ? decorations?.folder(for: row) ?? "" : ""
            return LineLook(line: line, row: row, folder: folder, image: image.map(ObjectIdentifier.init))
        }
        return TableLook(appearance: appearance.matchedAquaName, lines: lines)
    }

    /// Action list lookup cache.
    var footerMemo: (ref: RowRef, actions: [RowAction])?

    /// Bridge calls the footer made (the logic tests count them).
    public internal(set) var footerCalls = 0

    func syncTableSelection() {
        isSettingSelection = true
        defer { isSettingSelection = false }
        if updateRowSelected, hasUpdateHomeRow, layout.lines.indices.contains(0), case .updateReady = layout.lines[0] {
            if content.table.selectedRowIndexes != IndexSet(integer: 0) {
                content.table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
            }
            content.table.scrollRowToVisible(0)
            return
        }
        updateRowSelected = false
        if session.rowCount > 0, !session.isUnselected, let line = layout.line(ofRow: session.selection) {
            // Selecting the selected row again still walks every row view.
            if content.table.selectedRowIndexes != IndexSet(integer: line) {
                content.table.selectRowIndexes(IndexSet(integer: line), byExtendingSelection: false)
            }
            // A header line just above the row belongs with it: row 0 never shows without its
            // section's name, which scrolls with the rows.
            if line > 0, case .header = layout.lines[line - 1] {
                content.table.scrollRowToVisible(line - 1)
            }
            content.table.scrollRowToVisible(line)
        } else {
            content.table.deselectAll(nil)
        }
    }

    /// ⌘N: row `row` as a double click opens it, but only a row the user can see: one of the
    /// latest query's block, not covered by a status line, whose keycap lies wholly inside the
    /// list's visible rect.
    func openRow(_ row: Int) {
        guard row >= 0, row < session.rowCount, !session.rowsCovered, !session.isUnselected, keycapVisible(row) else {
            return
        }
        guard let block = session.block, block.queryNo >= session.latestQueryNo else { return }
        session.select(row: row)
        syncTableSelection()
        session.activate(pick: .primary)
    }

    /// Whether row `row`'s keycap is wholly on screen in the list.
    func keycapVisible(_ row: Int) -> Bool {
        guard let line = layout.line(ofRow: row) else { return false }
        let table = content.table
        guard line < table.numberOfRows else { return false }
        let rowRect = table.rect(ofRow: line)
        let keyTop = rowRect.minY + RowLayout.keycapY(in: rowRect.height)
        let key = NSRect(x: rowRect.minX, y: keyTop, width: rowRect.width, height: RowLayout.keycapHeight)
        return table.visibleRect.contains(key) && !content.scroll.isHidden
    }

    /// The double action: the table sends itself, and its `clickedRow` is "meaningful in the target
    /// object's implementation of the action and double-action methods" (NSTableView docs).
    @objc func doubleClicked(_ sender: Any?) {
        flushHeldReload()
        let line = (sender as? NSTableView ?? content.table).clickedRow
        if layout.lines.indices.contains(line), case .updateReady = layout.lines[line] {
            hide(.action)
            onInstallUpdate?()
            return
        }
        guard let row = layout.row(atLine: line) else { return }
        updateRowSelected = false
        session.select(row: row)
        session.activate()
    }
}

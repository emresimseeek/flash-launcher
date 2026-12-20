import AppKit
import CoreGraphics
import Darwin
import FlashCore
import Quartz

/// The bridge ABI this app was built against (`FLASH_ABI_VERSION`, bridge v1). FlashCore does not
/// export the C module, so the frozen number is named here.
public let expectedABIVersion: UInt32 = 1

/// Owns the app's parts in start-up order and tears them down in reverse.
@MainActor
public final class AppDelegate: NSObject, NSApplicationDelegate {
    public let model = AppModel()
    var services: AppServices

    public private(set) var paths: DataPaths?
    public private(set) var core: CoreClient?
    public private(set) var hotkeys: HotKeyCenter?
    public private(set) var icons: IconCache?
    public private(set) var controller: LauncherController?
    public private(set) var discovery: AppDiscovery?
    public private(set) var readyProbe = ReadyProbe()
    public internal(set) var probe = TimingProbe(file: nil)
    public private(set) var store: KeyValueStore = MemoryStore()
    public private(set) var whatsNew: WhatsNew?
    public internal(set) var executor: ActionExecutor?
    public private(set) var commandHotKeys: CommandHotKeys?
    public internal(set) var paster: Paster?
    /// The one registry of this app's hosted windows (Settings, What's New, onboarding, welcome),
    /// so the activation policy goes back to accessory when the last of them closes.
    public let hostedWindows = HostedWindows()
    public internal(set) var settingsWindow: HostedWindowController?
    public internal(set) var settingsModel: SettingsModel?
    public internal(set) var whatsNewWindow: HostedWindowController?
    public private(set) var hub: WatcherHub?
    public internal(set) var appleShortcutsWatcher: AppleShortcutsWatcher?
    /// Window management mover (built-in and custom commands).
    public internal(set) var windowMover: WindowMover?
    /// Window layout capture and applier.
    public internal(set) var layoutApplier: LayoutApplier?
    /// Open windows list reader for Switch Windows.
    public internal(set) var windowList: WindowList?
    /// Open window focus coordinator for Switch Windows.
    public internal(set) var windowFocus: WindowFocus?
    /// Open window ⌘K row actions coordinator for Switch Windows.
    public internal(set) var windowActions: WindowActions?
    /// Menu bar reader for Search Menu Items.
    public internal(set) var menuReader: MenuReader?
    /// Menu item press coordinator for Search Menu Items.
    public internal(set) var menuPress: MenuPress?
    /// File search: Full Disk Access, the FSEvents feed and the scans.
    public internal(set) var files: FilesHub?
    var standaloneAccess: StandaloneDiskAccess?
    var filesPower: PowerState?
    var activeObserver: NSObjectProtocol?
    /// The permission checks as this launch answers them (`--access-override denied` makes both false).
    public internal(set) var access: PostEventAccess?
    public internal(set) var gate: PostEventGate?
    var recorder: ShortcutRecorder?
    /// The core's row-action combos, read once per settings window: the lists are fixed, and the
    /// recorder checks a key press against them without a bridge call.
    var flashShortcutCombos: Set<String> = []
    var loginItem: LoginItem?
    var prompts: PermissionPrompts?
    var onboarding: OnboardingPresenter?
    var automationDenied: AutomationDeniedPresenter?
    public internal(set) var consentReader: ConsentReader?
    public internal(set) var appleEventChannel: AppleEventChannel?
    var hasOfferedClipboardStep = false
    var hasAskedOnSnippetSave = false
    public internal(set) var welcomeWindow: HostedWindowController?
    /// The open welcome window's state (tests press its buttons).
    public internal(set) weak var welcomeModel: WelcomeModel?
    var welcomePoller: WelcomePermissionPoller?
    var filesPagePoll: (any ScheduledWork)?
    var processTable: ProcessTable?
    var monitorTicker: MonitorTicker?
    var wifiLocation: WifiLocationAccess?
    var processEnder: ProcessEnding?
    var audioDevices: AudioDeviceController?
    var notifier: Notifier?
    public internal(set) var timerReconciler: TimerReconciler?
    public internal(set) var pluginMenuBar: PluginMenuBarController?
    public internal(set) var statusItemHost: StatusItemHost?
    var mainMenuBar: MainMenuBarController?
    public internal(set) var nowPlayingMenuBar: NowPlayingMenuBarController?
    public internal(set) var calendarWindow: CalendarWindowController?
    public internal(set) var calendarMenuBar: CalendarMenuBarController?
    public internal(set) var updater: UpdateService?
    var selectionEntry: SelectionEntry?
    var lookupSelectionReader: (any SelectionReading)?
    public var axProbeReader: AXSelectionReader?
    var secretClearer: SecretClipboardClearer?
    var secretsResponder: SecretsResponder?
    var bitwardenLockTimer: BitwardenLockTimer?
    var isBitwardenUnlocked = false
    let linkHandler = LinkHandler()
    var colorPicker: ColorPickerCoordinator?
    var captureRunCoordinator: CaptureRunCoordinator?
    var appObjectReader: (any AppObjectReading)?
    public internal(set) var pluginHostCallCoordinator: PluginHostCallCoordinator?
    var localeFeed: LocaleFeed?
    var cleanKeyboard: CleanKeyboardController?
    /// M1 ergonomics: Hyper key, Auto-Quit, Quicklink favicons and per-app paste keys.
    public internal(set) var hyperKey: HyperKeyController?
    public internal(set) var idleApps: IdleAppMonitor?
    var favicons: FaviconCache?
    var pasteRules: [String: String] = [:]
    var personalSession: PersonalSession?
    /// Terminal opener (live or recording under `--system-runner record`).
    public internal(set) var terminalOpener: TerminalOpener?
    /// Called once everything start-up work is over (tests).
    public var onSettled: (@MainActor () -> Void)?

    public override init() {
        self.services = .live()
        super.init()
    }

    public init(services: AppServices) {
        self.services = services
        super.init()
    }

    // MARK: NSApplicationDelegate

    public func applicationDidFinishLaunching(_ notification: Notification) {
        // A test or `swift run` may start the bare executable, which has no LSUIElement.
        NSApp.setActivationPolicy(.accessory)
        installMainMenu()
        let bar = MainMenuBarController(model: model) { [weak self] in
            self?.menuActions
        }
        bar.install()
        mainMenuBar = bar
        start()
    }

    private func installMainMenu() {
        let main = NSMenu()
        let appItem = NSMenuItem()
        let appMenu = NSMenu(title: model.releaseChannel.displayName)
        let settingsItem = NSMenuItem(
            title: "Settings\u{2026}", action: #selector(openSettingsFromMainMenu), keyEquivalent: ",")
        settingsItem.target = self
        appMenu.addItem(settingsItem)
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Hide Flash", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        let hideOthers = NSMenuItem(
            title: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        hideOthers.keyEquivalentModifierMask = [.command, .option]
        appMenu.addItem(hideOthers)
        appMenu.addItem(
            withTitle: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        let quitItem = NSMenuItem(title: "Quit Flash", action: #selector(quitFromMainMenu), keyEquivalent: "q")
        quitItem.target = self
        appMenu.addItem(quitItem)
        appItem.submenu = appMenu
        main.addItem(appItem)

        let editItem = NSMenuItem()
        let editMenu = NSMenu(title: "Edit")
        editMenu.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        let redo = NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        editMenu.addItem(redo)
        editMenu.addItem(.separator())
        editMenu.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = editMenu
        main.addItem(editItem)

        let windowItem = NSMenuItem()
        let windowMenu = NSMenu(title: "Window")
        windowMenu.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        windowMenu.addItem(
            withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        windowItem.submenu = windowMenu
        main.addItem(windowItem)
        NSApp.mainMenu = main
    }

    @objc private func openSettingsFromMainMenu() {
        openSettings(.general)
    }

    @objc private func quitFromMainMenu() {
        services.terminate()
    }

    public func applicationWillTerminate(_ notification: Notification) {
        shutdown()
    }

    /// Opening Flash.app again (Finder, `open`) shows the panel and puts the menu item back;
    /// clicking the Dock icon while a hosted window (Settings, Calendar, Notes) is already open
    /// brings that window forward instead of popping the launcher over it.
    public func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if flag, hostedWindows.anyOpen {
            return true
        }
        reopen()
        return false
    }

    // The preview searches the responder chain for its controller; once the preview itself is key
    // the chain ends at the app's delegate, and the launcher (never main) is not on it.
    public override nonisolated func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool {
        MainActor.assumeIsolated { controller?.isShown == true }
    }

    public override nonisolated func beginPreviewPanelControl(_ panel: QLPreviewPanel!) {
        guard let panel else { return }
        MainActor.assumeIsolated { controller?.quickLook.begin(panel) }
    }

    public override nonisolated func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
        guard let panel else { return }
        MainActor.assumeIsolated { controller?.quickLook.end(panel) }
    }

    public func reopen() {
        model.isMenuBarInserted = true
        controller?.show()
    }

    // MARK: start-up

    public func start() {
        let services = self.services
        let paths = DataPaths.resolve(arguments: services.arguments, defaults: services.defaultPaths)
        self.paths = paths
        let log = services.log
        try? FileManager.default.createDirectory(at: paths.logs, withIntermediateDirectories: true)
        let logStarted = services.initializeLog(paths.logs)
        if !paths.hasCustomDataDirectory, otherFlashRunning(in: services.processes(), ownPID: getpid()) {
            log.write(.warn, "another Flash is running with the default data folder; quitting")
            services.terminate()
            return
        }
        let abi = services.abiVersion()
        log.write(
            .info,
            "Flash \(services.bundleVersion) on macOS \(ProcessInfo.processInfo.operatingSystemVersionString), abi \(abi.map(String.init) ?? "none"), core \(services.buildVersion())"
        )
        if !logStarted {
            model.backgroundError = "Flash could not start its log file"
        }
        probe = TimingProbe(file: paths.timingFile)
        if runProbeLaunch(paths: paths) { return }

        store = services.makeStore(paths.switches.usesMemorySettingsStore)
        if let seeded = paths.switches.lastSeenVersion {
            store.set(seeded, forKey: WhatsNew.storeKey)
        }
        loginItem = services.makeLoginItem(paths.switches.usesFakeLoginItem)
        model.onMenuBarRemoved = {
            log.write(.info, "the menu bar item was removed; Flash keeps running and the hotkey still opens it")
        }
        startCore(paths: paths, abi: abi)
        startHotkeys(paths: paths)
        startPanel(paths: paths)
        startUpdater(paths: paths)

        guard let core, let icons else {
            writeReady()
            return
        }
        let discovery = AppDiscovery()
        discovery.onWake = { [weak self] in
            guard let self, self.appleShortcutsWatcher != nil else { return }
            self.refreshAppleShortcuts(trigger: "wake")
        }
        self.discovery = discovery
        discovery.start(
            core: core, icons: icons, services: services, probe: probe,
            extraAppRoot: paths.switches.appRoot,
            onReady: { [weak self] in
                self?.handleIntegrationPresenceChanged()
                self?.writeReady()
            },
            onSettled: { [weak self] in self?.discoverySettled() },
            onKnownHoldersUpdated: { [weak self] in
                self?.updateHotkeyNote()
                self?.handleIntegrationPresenceChanged()
            })
    }

    private func runProbeLaunch(paths: DataPaths) -> Bool {
        if runKeychainProbeIfNeeded(paths: paths) {
            return true
        }
        if paths.switches.probesFullDiskAccess {
            // The one launch that probes for real: the outcome per target by its index, never a path,
            // and the process's policy for cloud files, read from inside Flash.
            let access = DiskAccess(targets: SystemProbeTargets(home: NSHomeDirectory()))
            let state = access.state(fresh: true)
            let targets = access.lastOutcomes.enumerated().map { "t\($0.offset)=\($0.element.rawValue)" }
            probe.write("fda probe=\(state.rawValue) \(targets.joined(separator: " "))")
            probe.write(
                "dataless policy=\(getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_PROCESS))")
            probe.flush()
            services.terminate()
            return true
        }
        if let scratch = paths.switches.probeFSEvents {
            // A probe launch measures one thing and quits; it starts nothing else.
            FileProbes.fsevents(scratch: scratch, home: NSHomeDirectory(), probe: probe) { [services] in
                services.terminate()
            }
            return true
        }
        if let file = paths.switches.probeCloudFile {
            FileProbes.cloud(file: file, folder: paths.switches.probeCloudFolder, probe: probe) { [services] in
                services.terminate()
            }
            return true
        }
        if let pid = paths.switches.probeAppActionsPID {
            AppActionsProbe.run(
                pid: pid, force: paths.switches.probeForce, platform: services.appleEventPlatform, probe: probe
            ) { [services] in
                services.terminate()
            }
            return true
        }
        if let identity = paths.switches.probeEndProcess {
            runEndProcessProbe(identity: identity)
            return true
        }
        return false
    }

    private func startCore(paths: DataPaths, abi: UInt32?) {
        if abi != expectedABIVersion {
            model.startError = StatusText.versionMismatch
            model.startErrorKind = nil
            services.log.write(
                .error, "core ABI \(abi.map(String.init) ?? "none") does not match \(expectedABIVersion)")
            return
        }
        do {
            core = try services.makeCore(paths.dataFolder) { [weak self] event in self?.handle(event) }
            model.startErrorKind = nil
            if let core {
                let feed = LocaleFeed(core: core, log: services.log)
                feed.start()
                localeFeed = feed
            }
            startAppleShortcuts(paths: paths)
            startIntegrationFakes(paths: paths)
            startAccount()
        } catch {
            model.startErrorKind = error.kind
            model.startError = StatusText.coreFailed(
                error, dataFolder: paths.dataFolder.path(percentEncoded: false))
            services.log.write(.error, "the core did not start: \(error.kind) \(error.message)")
        }
    }

    private func startHotkeys(paths: DataPaths) {
        let log = services.log
        // The hotkey: the setting when there is a core, else the default, so the panel can still
        // show why nothing works.
        let hotkeys = HotKeyCenter(
            registrar: services.registrar, option: paths.hotkeyOption, log: log,
            notificationCenter: services.workspaceCenter
        ) { [weak self] press in
            self?.handleLauncherHotKey(press: press)
        }
        let commandHotKeys = CommandHotKeys(registrar: services.registrar, log: log) { [weak self] combo in
            self?.commandHotkeyFired(combo)
        }
        commandHotKeys.onProblemsChange = { [weak self] count in
            self?.model.commandHotkeyFailures = count
            self?.refreshStatus()
        }
        hotkeys.commands = commandHotKeys
        self.commandHotKeys = commandHotKeys
        recorder = ShortcutRecorder(
            center: hotkeys, monitor: services.keyMonitor(), symbolic: services.symbolicHotKeys,
            flashShortcuts: { [weak self] in self?.flashShortcutCombos ?? [] }, announcer: services.announcer)
        hotkeys.onStateChange = { [weak self] state in
            self?.model.hotkeyState = state
            self?.refreshStatus()
            self?.updateHotkeyNote()
        }
        hotkeys.onRegisteredChange = { [weak self] combo in
            self?.model.hotkeyDisplay = combo?.display
            self?.updateHotkeyNote()
        }
        hotkeys.onRegistration = { [weak self] status in
            guard let self, self.readyProbe.hasWrittenReady else { return }
            self.probe.write("hotkey status=\(status)")
        }
        self.hotkeys = hotkeys
        applyHotkeySetting()
        applyCommandHotkeys()
    }

    private func startPanel(paths: DataPaths) {
        let log = services.log
        let notes =
            paths.switches.releaseNotesFile.flatMap { try? String(contentsOf: $0, encoding: .utf8) }
            ?? services.releaseNotes
        let whatsNew = WhatsNew(store: store, version: services.bundleVersion, notes: notes)
        whatsNew.onChange = { [weak self] in self?.controller?.homeInputsChanged() }
        self.whatsNew = whatsNew
        let session = SearchSession(
            core: core ?? UnavailableCore(), performer: services.performer, scheduler: services.scheduler, log: log)
        // Flash's own commands fill the empty window to one screen of rows.
        session.homeRequest = { [weak whatsNew] in
            HomeRequest(
                showsWhatsNew: whatsNew?.showsRow ?? false,
                fillRows: UInt32(PanelMetrics.maxVisibleRows),
                includeRecent: true)
        }
        session.onHome = { [weak self] sections, rows, nanoseconds in
            self?.probe.write(
                "home \(nanoseconds) rows=\(rows) pinned=\(sections.pinned) suggested=\(sections.suggested)")
        }
        let icons = core == nil ? nil : IconCache(folder: paths.icons, drawer: services.iconDrawer)
        icons?.thumbnails = ClipThumbnails(dataFolder: paths.dataFolder)
        self.icons = icons
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: services.presenter(), decorations: icons, announcer: services.announcer, probe: probe,
                log: log, scheduler: services.scheduler, notificationCenter: services.workspaceCenter))
        controller.isCoreUnavailable = core == nil
        controller.richUI.headlessHUD = paths.switches.recordsSystemCommands
        controller.frames = services.makeFrames?()
        if let makeInputAPI = services.makeInputSourceAPI {
            let switcher = InputSourceSwitch(
                api: makeInputAPI(),
                crashStore: FileInputSourceCrashStore(cacheDirectory: paths.cache),
                log: log)
            switcher.restoreFromCrashIfNeeded()
            controller.inputSourceSwitch = switcher
        }
        controller.onOpenResult = { [weak self] path, error in self?.openFinished(path: path, error: error) }
        controller.onStoreInstallAuth = { [weak self] in self?.notifier?.requestStoreAuthorizationIfNeeded() }
        controller.onClipHistoryRemoved = { [weak self] removal in self?.clipHistoryRemoved(removal) }
        icons?.thumbnails?.onReady = { [weak controller] _ in controller?.iconsChanged() }
        // A decode that finishes after the panel hid is dropped; the next show decodes again.
        icons?.thumbnails?.isVisible = { [weak controller] _ in controller?.isShown == true }
        self.controller = controller
        makeExecutor(paths: paths, controller: controller)
        applyUISettings()
        applyLauncherSettings()
        if let core {
            if let liveCore = core as? Core {
                let pageHost = PluginPageHost(core: liveCore)
                pageHost.onEnterListPage = { [weak controller] plugin in
                    controller?.enter(.pluginPage(plugin))
                }
                pageHost.onActivateGridRow = { [weak controller] row in
                    controller?.session.select(row: row)
                    controller?.updateFooter()
                }
                pageHost.onActivateHostedRow = { [weak controller] row in
                    controller?.session.select(row: row)
                    controller?.session.activate()
                }
                pageHost.onMultilineTextChange = { [weak controller] text in
                    guard let controller else { return }
                    if controller.content.field.stringValue != text {
                        controller.content.field.stringValue = text
                    }
                    controller.session.textChanged(text)
                }
                pageHost.onMultilineEscape = { [weak controller] in
                    guard let controller else { return }
                    controller.leaveScope()
                }
                controller.pageHost = pageHost
                setupWebPanel(liveCore: liveCore, controller: controller, paths: paths)
            }
            secretsResponder = SecretsResponder(
                store: services.makeSecretStore(paths.switches.usesMemorySecretStore))
            applyTestPluginFlags(core: core, paths: paths)
            applyDeveloperMode()
            refreshPlugins()
            // File search first: the welcome window, which the watchers open, asks about its access.
            startFiles(core: core, paths: paths)
            startWatcherHub(core: core, paths: paths)
            startErgonomics(core: core, paths: paths)
            startFocusAndDictation(core: core, paths: paths)
            wireAI(core: core, paths: paths)
            wireMcp(core: core)
            wireSparks(core: core)
            wireStudio(core: core)
        }
        refreshStatus()
        flushPendingLink()
    }

    private func writeReady() {
        let reader: ConsentReader
        if let existing = consentReader {
            reader = existing
        } else {
            let created = ConsentReader(
                platform: services.appleEventPlatform, scheduler: services.scheduler, log: services.log,
                override: paths?.switches.automationOverride)
            consentReader = created
            reader = created
        }
        readyProbe.writeReady(
            paths: paths, controller: controller, hotkeys: hotkeys,
            access: access ?? services.postEventAccess, hub: hub, files: files,
            consentReader: reader, services: services, probe: probe)
    }

    private func discoverySettled() {
        if let files, let status = try? core?.indexStatus() {
            files.scans.startUpSettled(status: status)
        }
        onSettled?()
    }

    // MARK: watchers and permissions

    /// The trigger that asks for the permission sheet.
    public enum PermissionTrigger: Equatable, Sendable {
        /// A snippet save in the settings window: the sheet goes on that window, once per launch.
        case snippetSave
        /// A paste or lock that needs posting.
        case pastePick
        /// The menu's or the Snippets page's status.
        case menu
        /// A paste-mode expansion kept its keyword: the clipboard step is offered.
        case clipboard
        /// A screen capture command ran without Screen Recording permission.
        case screenRecording
    }

    /// A delete or Clear in clipboard history: the menu bar card and Read Aloud must not keep the
    /// deleted text until the next copy.
    func clipHistoryRemoved(_ removal: ClipHistoryRemoval) {
        let current = model.latestClipboardText
        var stored: String?
        // Only a bulk removal asks the core what it still holds; a single delete names its own text.
        if removal == .many, current != nil, let core {
            stored = ClipHistoryRemoval.newestStoredText(in: core)
        }
        model.latestClipboardText = removal.latestText(keeping: current, newestStored: stored)
    }

    private func startWatcherHub(core: CoreClient, paths: DataPaths) {
        guard let access, let gate else { return }
        let watcherServices = services.watcherServices ?? .inert()
        let hub = WatcherHub(
            core: core, services: watcherServices, access: access, paster: paster as? EventPaster,
            dependencies: WatcherHubDependencies(
                probe: probe, log: services.log, scheduler: services.scheduler,
                workspaceCenter: services.workspaceCenter, areWatchersOn: !paths.switches.areWatchersOff))
        hub.onSnippetStatus = { [weak self] status in
            self?.model.snippetStatus = status
            self?.settingsModel?.snippetStatus = status
            self?.refreshStatus()
        }
        hub.onPasteboardState = { [weak self] state in
            self?.model.pasteboardState = state
            self?.settingsModel?.pasteboardState = state
            self?.refreshStatus()
        }
        hub.onPasteRefused = { [weak self] in
            guard let self else { return }
            self.model.isPasteRefused = true
            self.settingsModel?.isPasteRefused = true
            self.refreshStatus()
            // The clipboard step, once per launch, and only where the pane lists Flash.
            if !self.hasOfferedClipboardStep, self.hub?.privacy.state.offersPane == true {
                self.hasOfferedClipboardStep = true
                self.openPermissionSheet(trigger: .clipboard)
            }
        }
        hub.onSnippetsLoaded = { [weak self] list in self?.settingsModel?.snippetsLoaded(list) }
        hub.onLatestTextClip = { [weak self] text in self?.model.latestClipboardText = text }
        wirePasswordsPowerLock(hub: hub)
        self.hub = hub
        prompts = PermissionPrompts(access: access, gate: gate, screenAccess: makeScreenCaptureAccess(paths: paths))
        // A paste or lock without the grant opens the sheet instead of the bare prompt.
        gate.onMissing = { [weak self] in self?.openPermissionSheet(trigger: .pastePick) }
        executor?.sheetHandlesMissingAccess = true
        hub.start()
        model.isExpandOn = hub.isExpandOn
        controller?.onClipboardScope = { [weak hub] in hub?.clipboardScopeOpened() }
        // A user who finished the window before it asked about files sees it once more for that row.
        let filesRowNew =
            store.string(forKey: WelcomeModel.filesShownKey) == nil && files?.accessState.isGranted == false
        let showWelcome =
            paths.timingFile == nil
            ? store.string(forKey: WelcomeModel.storeKey) == nil || filesRowNew : paths.switches.showsWelcome
        if showWelcome {
            openWelcome()
        }
        if paths.switches.probesPasteboardRead {
            readyProbe.probePasteboardRead(pasteboard: hub.welcomeClipboard, services: services, probe: probe)
        }
    }

    public var onboardingPresenter: OnboardingPresenter? { onboarding }
    public var welcomeIsPolling: Bool { welcomePoller?.isPolling == true }

    // MARK: events

    public func handle(_ event: FlashEvent) {
        switch event {
        case .results(let block):
            controller?.session.deliver(CoreRowBlock(block))
        case .resultsStale:
            controller?.noteResultsStale()
        case .settingsChanged(let section):
            hub?.settingsChanged(section)
            ergonomicsSettingsChanged(section)
            if section == "snippets" {
                model.isExpandOn = hub?.isExpandOn ?? true
            }
            if section == "text" {
                reloadTextSettings()
            }
            if section == "commands" {
                applyHotkeySetting()
                applyCommandHotkeys()
            }
            if ["projects", "obsidian", "browsers", "contacts", "reminders", "app_notes"].contains(section) {
                handleIntegrationPresenceChanged()
            }
            if section == "ui" {
                applyUISettings()
            }
            if section == "launcher" {
                applyLauncherSettings()
            }
            if section == "home" || section == "ui" || section == "root" {
                controller?.homeInputsChanged()
            }
            if section == "files" {
                files?.settingsChanged()
            }
            if section == "core" {
                applyDeveloperMode()
            }
            if section == "plugins" {
                refreshPlugins()
            }
            if ["theme_studio", "widgets", "backup", "byo_sync", "sync_e2ee"].contains(section) {
                studioCoreChanged()
            }
            settingsModel?.reload(section: section)
        case .backgroundError(let error):
            // The core already logs it; the app adds nothing.
            model.backgroundError = StatusText.backgroundError(error)
            files?.errorDuringScan()
            refreshStatus()
        case .shortcutsDanglingChanged(let counts):
            model.dangling = counts
            settingsModel?.updateDangling(counts)
        case .indexProgress(let status):
            files?.indexProgress(status)
        case .pluginAction(let pluginID, let action, let origin):
            if origin == .menu {
                executor?.perform(action, row: nil, origin: .hotkey)
            } else {
                routePluginAction(action, from: pluginID)
            }
        case .pluginsChanged:
            refreshPlugins()
            pluginMenuBar?.reconcileAll()
        case .pluginMenuChanged(let pluginID):
            pluginMenuBar?.reconcile(pluginId: pluginID)
        case .oauthChanged(let pluginID):
            settingsModel?.plugins.handleOAuthChanged(plugin: pluginID)
            controller?.handlePluginOAuthChanged(pluginID)
        case .imageTextWanted(let req):
            captureRunCoordinator?.handleImageTextWanted(req)
        case .calendarChanged(let notices):
            handleCalendarChanged(notices: notices)
            refreshWidgetsIfEnabled()
        case .programDone(let done):
            if probe.isEnabled {
                probe.write("program_done \(done.outcome.timingWord) \(done.exitCode)")
            }
            executor?.handleProgramDone(done)
        case .secretReady(let ready):
            handleSecretReady(ready)
        case .vaultState(let state):
            handleVaultState(state)
        case .accountChanged(let notices):
            handleAccountChanged(notices: notices)
        case .pluginSecretsWanted(let id):
            handlePluginSecretsWanted(id)
        case .syncChanged:
            handleSyncChanged()
        case .storeChanged:
            controller?.storeChanged()
        case .storeNotice(let notice):
            handleStoreNotice(notice)
        case .pageState(let plugin, let pageNo):
            routePageState(plugin: plugin, pageNo: pageNo)
        case .pluginImage(let plugin, let imageRef):
            controller?.pageHost?.handlePluginImage(plugin: plugin, imageRef: imageRef)
        case .notesChanged:
            handleNotesChanged()
            refreshWidgetsIfEnabled()
        case .focusChanged:
            break
        case .dictationChanged:
            settingsModel?.dictationSettings.reloadHistory()
        case .aiChanged:
            aiCoreChanged()
            refreshWidgetsIfEnabled()
        case .mcpChanged:
            mcpCoreChanged()
        case .browserBridgeChanged:
            break
        case .studioChanged:
            studioCoreChanged()
        case .agentsChanged:
            sparksCoreChanged()
        case .pluginHostCall(let req):
            pluginHostCallCoordinator?.handle(req)
        case .pluginToast(let toast):
            controller?.handlePluginToast(toast)
        }
    }

    private func applyHotkeySetting() {
        guard let hotkeys else { return }
        var fragment = SettingsModel.tomlString(defaultLauncherCombo)
        if let core {
            do {
                fragment = try core.setting("commands.launcher_hotkey")
            } catch {
                services.log.write(.error, "launcher hotkey: the setting could not be read: \(error.kind)")
            }
        }
        hotkeys.apply(settingFragment: fragment)
        // Also when nothing changed hands, as when the very first registration fails.
        model.hotkeyDisplay = hotkeys.registered?.display
    }

    private func updateHotkeyNote() {
        discovery?.updateHotkeyNote(hotkeys: hotkeys, store: store, model: model, log: services.log) { [weak self] in
            self?.refreshStatus()
        }
    }

    func openFinished(path: String, error: (any Error)?) {
        discovery?.openFinished(path: path, error: error, model: model) { [weak self] in
            self?.refreshStatus()
        }
    }

    func refreshStatus() {
        controller?.statusLine = model.statusLine ?? (discovery?.pendingNoteKey != nil ? model.hotkeyNote : nil)
    }

    // MARK: quit

    public func shutdown() {
        writeHostCountsProbeLine()
        releaseCoreHolders()
        settingsWindow?.close()
        whatsNewWindow?.close()
        settingsModel = nil
        settingsWindow = nil
        mainMenuBar?.teardown()
        mainMenuBar = nil
        whatsNewWindow = nil
        updater?.stop()
        updater = nil
        // The timing lines are written off main; the last ones land before the process ends.
        probe.flush()
        services.shutdownLog()
    }

    /// Stops every subsystem holding a `Core` reference and releases `core` so `flash_core_free`
    /// runs before the database is modified or the process exits. Keeps the app shell and updater
    /// alive so downgrade confirmation failures can still be surfaced cleanly.
    func releaseCoreHolders() {
        // The new holders of the core go first: the settings model, a running recording (its
        // resume is skipped), a pending clipboard restore and the command hotkeys.
        recorder?.abandon()
        localeFeed?.stop()
        localeFeed = nil
        timerReconciler?.shutdown()
        timerReconciler = nil
        pluginMenuBar?.shutdown()
        pluginMenuBar = nil
        shutdownCalendar()
        shutdownNotes()
        shutdownPinOverlay()
        shutdownFileShelf()
        shutdownScreenRuler()
        shutdownFocusDim()
        shutdownMenuBarMonitor()
        shutdownSnapZones()
        shutdownMicMute()
        shutdownReadAloud()
        shutdownNightDim()
        shutdownCursorSpotlight()
        shutdownFloatingTimer()
        shutdownColorLoupe()
        shutdownDisplayInspector()
        shutdownKeyVisualizer()
        shutdownBreakCurtain()
        shutdownTeleprompter()
        shutdownScreenDraw()
        shutdownQuickCapture()
        shutdownAmbientNoise()
        shutdownWorldClock()
        shutdownQuickChecklist()
        shutdownAutoTheme()
        shutdownBluetoothHud()
        shutdownVideoTools()
        shutdownBatteryHealth()
        shutdownCameraMirror()
        shutdownVisualSwitcher()
        shutdownFileLocksmith()
        shutdownAudioMixer()
        shutdownMonitorBrightness()
        shutdownMenuBarOrganizer()
        shutdownScreenRecorder()
        shutdownVoiceNote()
        shutdownDictation()
        shutdownFocus()
        shutdownAI()
        shutdownMcp()
        shutdownSparks()
        shutdownStudio()
        notifier = nil
        settingsModel?.detach()
        automationDenied?.close()
        automationDenied = nil
        filesPagePoll?.cancel()
        filesPagePoll = nil
        onboarding?.close()
        onboarding = nil
        welcomePoller?.stop()
        welcomeWindow?.close()
        welcomeWindow = nil
        // The stream stops and its queue drains before anything that holds the core goes.
        files?.close()
        files = nil
        standaloneAccess = nil
        filesPower?.stop()
        filesPower = nil
        if let activeObserver {
            NotificationCenter.default.removeObserver(activeObserver)
            self.activeObserver = nil
        }
        shutdownErgonomics()
        // Before the core and the paster go: the key thread ends, the injector drains, and a pending
        // clipboard restore runs.
        hub?.stop()
        hub = nil
        paster?.finishPendingRestore()
        secretClearer?.clearOnQuit()
        secretClearer = nil
        teardownPasswords()
        colorPicker = nil
        captureRunCoordinator?.shutdown()
        captureRunCoordinator = nil
        pluginHostCallCoordinator?.cleanupTempFiles()
        pluginHostCallCoordinator = nil
        appObjectReader = nil
        selectionEntry?.cancel()
        selectionEntry = nil
        axProbeReader = nil
        commandHotKeys?.stop()
        hotkeys?.commands = nil
        commandHotKeys = nil
        controller?.executor = nil
        teardownSmallWinsAndTransientScopes()
        teardownMonitor()
        menuPress?.cancelPending()
        menuReader?.leave()
        menuPress = nil
        menuReader = nil
        controller?.core = nil
        executor = nil
        windowActions?.cancelPending()
        windowList?.leave()
        windowList = nil
        windowFocus = nil
        windowActions = nil
        windowMover = nil
        layoutApplier = nil
        paster = nil
        recorder = nil
        hotkeys?.stop()
        (services.registrar as? CarbonRegistrar)?.removeHandler()
        appleShortcutsWatcher?.stop()
        appleShortcutsWatcher = nil
        discovery?.stop(workspaceCenter: services.workspaceCenter)
        personalSession?.hide()
        personalSession = nil
        controller?.stop()
        controller?.hide(.system)
        controller?.session.clear()
        // Every holder of the core goes first, so this is its last reference and its deinit
        // (flash_core_free, which joins the core threads) runs here, before the log stops.
        controller = nil
        discovery = nil
        hotkeys = nil
        core = nil
    }
}

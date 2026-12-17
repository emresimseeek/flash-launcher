import AppKit
import FlashCore

/// Everything the app delegate reaches the OS and the core through; the logic tests replace parts.
@MainActor
public struct AppServices {
    public var arguments: [String]
    public var defaultPaths: DataPaths
    public var log: LogSink
    public var initializeLog: (URL) -> Bool
    public var shutdownLog: () -> Void
    public var abiVersion: () -> UInt32?
    public var buildVersion: () -> String
    public var makeCore: (URL, @escaping @MainActor @Sendable (FlashEvent) -> Void) throws(FlashError) -> CoreClient
    public var registrar: HotKeyRegistrar
    public var workspaceCenter: NotificationCenter
    public var scheduler: Scheduler
    public var performer: ActionPerformer
    public var announcer: Announcer
    public var roots: AppRoots
    public var fileSystem: BundleFileSystem
    public var applicationQuery: () -> ApplicationQuery
    public var makeWatcher: ([String], @escaping @Sendable ([FolderEvent]) -> Void) -> FolderWatcher
    public var iconDrawer: IconDrawer
    public var processes: () -> [ProcessEntry]
    public var presenter: () -> PanelPresenter
    public var terminate: @MainActor () -> Void
    public var systemPlatform: SystemPlatform
    public var appleEventPlatform: AppleEventPlatform = MacAppleEventPlatform()
    public var postEventAccess: PostEventAccess
    public var poster: EventPoster
    public var pasteboard: PasteboardAccess
    public var activator: AppActivator
    /// Puts a hosted window in front and makes it key.
    public var orderWindow: @MainActor (NSWindow) -> Void
    public var makeLoginItem: @MainActor (_ fake: Bool) -> LoginItem
    public var makeStore: @MainActor (_ memory: Bool) -> KeyValueStore
    public var makeSecretStore: @MainActor (_ memory: Bool) -> PluginSecretStore = {
        $0 ? PluginMemorySecretStore() : PluginKeychainSecretStore()
    }
    public var keyMonitor: @MainActor () -> KeyPressMonitor
    public var symbolicHotKeys: @MainActor () -> [SymbolicHotKey]
    /// The bundle's short version and its release notes.
    public var bundleVersion: String
    public var releaseNotes: String
    /// `NSPasteboard.AccessBehavior` as its raw number for the timing probe, read off the main
    /// thread: the class carries no main-thread rule, and the probe must never block the start.
    public var pasteboardBehavior: @Sendable () -> Int = { NSPasteboard.general.accessBehavior.rawValue }
    /// The watchers' OS seams; nil builds the live ones around `pasteboard`.
    public var watcherServices: WatcherServices?
    /// File search's OS seams; nil leaves file search off (the logic tests that do not test it).
    public var fileServices: FileServices?
    /// The launcher's frame signal (a root query's files block waits for the fast rows' frame); nil
    /// loads each block at once (the logic tests, which put no window on screen).
    public var makeFrames: (@MainActor () -> FrameSignal)?
    /// The keyboard input source API for `[launcher] input_source_macos`; nil keeps layout
    /// switching inert in logic tests that do not test it.
    public var makeInputSourceAPI: (@MainActor () -> InputSourceAPI)?
    /// Live host services passed to `Core` (for reading call counters in timing mode).
    public var hostServices: AppHostServices?
    /// Optional screenshot listing/mark/location seams injected in logic tests.
    public var screenshotListing: (any ScreenshotListing)?
    public var screenshotMark: (any ScreenshotMark)?
    public var screenshotLocation: (@Sendable () -> String?)?
    /// Optional Screen Recording access and OCR seams injected in logic tests.
    public var screenCaptureAccess: (any ScreenCaptureAccess)?
    public var textRecognizer: (any TextRecognizing)?
    public var captureRequiresPreflight: Bool = CapturePreflightSwitch.defaultRequiresPreflight
    /// Optional Contacts source seam injected in logic tests; live app uses `MacContactSource` or
    /// timing-mode `FixtureContactSource`.
    public var contactSource: (@MainActor (_ paths: DataPaths?) -> any ContactSource)?
    /// Optional Reminders store seam injected in logic tests; live app uses `MacReminderStore` or
    /// timing-mode `FixtureReminderStore`.
    public var reminderStore: (@MainActor (_ paths: DataPaths?, _ probe: TimingProbe?) -> any ReminderStore)?
    /// Optional Apple Notes source seam injected in logic tests; live app uses
    /// `MacAppleNotesSource` or timing-mode `FixtureNotesSource`.
    public var notesSource:
        (@MainActor (_ paths: DataPaths?, _ probe: TimingProbe?, _ channel: AppleEventChannel) -> any NotesSource)?

    /// The real app.
    public static func live() -> AppServices {
        let pasteboard = SystemPasteboard()
        let hostServices = AppHostServices.fromLaunchArguments(ProcessInfo.processInfo.arguments)
        var services = AppServices(
            arguments: ProcessInfo.processInfo.arguments,
            defaultPaths: .defaults(),
            log: CoreLogSink(),
            initializeLog: { directory in (try? Log.initialize(directory: directory, level: .info)) != nil },
            shutdownLog: { Log.shutdown() },
            abiVersion: { try? Flash.abiVersion() },
            buildVersion: { (try? Flash.buildVersion()) ?? "unknown" },
            makeCore: { (directory, handler) throws(FlashError) -> CoreClient in
                let helper = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/flash-box")
                let boxHelper =
                    FileManager.default.isExecutableFile(atPath: helper.path(percentEncoded: false)) ? helper : nil
                let args = ProcessInfo.processInfo.arguments
                let isTiming = args.contains("--timing-file")
                let hasAppleShortcutsList = args.contains("--apple-shortcuts-list")
                let hasShellFake = args.contains("--shell-fake")
                let hasPackagesFake = args.contains("--packages-fake")
                let hasOnePasswordProgram = args.contains("--onepassword-program")
                let hasBitwardenProgram = args.contains("--bitwarden-program")
                let hasBluetoothFixture = args.contains("--bluetooth-fixture")
                let hasWifiFixture = args.contains("--wifi-fixture")
                var features: Core.Features = [
                    .fallbacks, .seedWebSearches, .appActions, .fileActions, .clipActions,
                    .mediaCommands, .appCommands, .hiddenFilesCommand, .darkModeCommand, .sync, .settingsPanes,
                    .processes, .audioDevices, .timers, .selectedText, .windows, .windowLayouts,
                    .rowControls, .colorPicker, .openWindows, .tertiaryKey, .menuItems, .linkEntries,
                    .calculatorHistory, .integrations, .terminals, .monitor, .ipAddresses,
                    .textRecords, .snippetExpansionModes, .clipTools, .qrDecode, .qrCodes,
                    .pluginSecrets, .store, .pluginViews, .fileSelection, .rates, .pluginMenuBar, .createPlugin,
                    .frontTab, .nowPlaying, .browsers, .browserTabs, .webPanel, .pluginOAuth, .screenshots,
                    .capture, .textInImages, .contacts, .calendar, .reminders, .appNotes, .appNoteCreate, .emoji,
                    .smallWins,
                    .notes,
                    .pack16A,
                    .pack16C,
                    .pack16D,
                    .pack16F,
                    .pack16G,
                    .pack36A,
                    .pack36B,
                    .pack36C,
                    .pack30A,
                    .pack36D,
                    .pack36E,
                    .pack30B,
                    .pack36F,
                    .pack30C,
                    .pack30D,
                    .hostTools,
                    .agents,
                    .pluginCoreCaps,
                    .pluginCommands,
                    .pluginRichUI,
                    .pluginVisuals,
                    .pack16B,
                    .pack16E,
                ]
                if !isTiming || hasAppleShortcutsList {
                    features.insert(.appleShortcuts)
                }
                if !isTiming || hasShellFake {
                    features.insert(.shell)
                }
                if !isTiming || hasPackagesFake {
                    features.insert(.packages)
                }
                if !isTiming || hasOnePasswordProgram {
                    features.insert(.onePassword)
                }
                if !isTiming || hasBitwardenProgram {
                    features.insert(.bitwarden)
                }
                if !isTiming || hasBluetoothFixture {
                    features.insert(.bluetooth)
                }
                if !isTiming || hasWifiFixture {
                    features.insert(.wifi)
                }
                var randomKey: [UInt8] = []
                switch generateRandomKey() {
                case .success(let key):
                    randomKey = key
                    features.insert(.devTools)
                    features.insert(.snippetTemplates)
                    features.insert(.arguments)
                case .failure(let status):
                    CoreLogSink().write(.error, "devtools random key unavailable: OSStatus \(status)")
                }
                defer { zeroBuffer(&randomKey) }
                let core = try Core(
                    dataDirectory: directory, decimalSeparator: .current,
                    features: features,
                    boxHelper: boxHelper, randomKey: randomKey, hostServices: hostServices,
                    onEvent: handler)
                if isTiming, let idx = args.firstIndex(of: "--oauth-source"), idx + 1 < args.count {
                    try? core.testSetOAuthSource(args[idx + 1])
                }
                return core
            },
            registrar: CarbonRegistrar(),
            workspaceCenter: NSWorkspace.shared.notificationCenter,
            scheduler: MainScheduler(),
            performer: WorkspacePerformer(),
            announcer: AccessibilityAnnouncer(),
            roots: .standard(),
            fileSystem: DiskBundleFileSystem(),
            applicationQuery: { MetadataApplicationQuery() },
            makeWatcher: { paths, onEvents in FolderWatcher(paths: paths, onEvents: onEvents) },
            iconDrawer: WorkspaceIconDrawer(),
            processes: liveProcesses,
            presenter: { makePresenter(shippedStrategy) },
            terminate: { NSApp.terminate(nil) },
            systemPlatform: MacSystemPlatform(),
            postEventAccess: SystemPostEventAccess(),
            poster: SystemEventPoster(),
            pasteboard: pasteboard,
            activator: SystemActivator(),
            orderWindow: { $0.makeKeyAndOrderFront(nil) },
            makeLoginItem: { fake -> LoginItem in fake ? FakeLoginItem() : MainAppLoginItem() },
            makeStore: { memory -> KeyValueStore in memory ? MemoryStore() : DefaultsStore() },
            keyMonitor: { LocalKeyMonitor() },
            symbolicHotKeys: SymbolicHotKey.enabled,
            bundleVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev",
            releaseNotes: WhatsNew.bundledNotes())
        services.watcherServices = .live(pasteboard: pasteboard)
        services.fileServices = .live()
        services.makeInputSourceAPI = { SystemInputSourceAPI() }
        services.makeFrames = { DisplayLinkFrames() }
        services.hostServices = hostServices
        return services
    }
}

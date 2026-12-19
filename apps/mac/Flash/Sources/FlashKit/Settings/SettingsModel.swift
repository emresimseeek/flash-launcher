import AppKit
import FlashCore
import Foundation
import Observation

/// Live app-catalog and hotkey-problem lookups injected into `SettingsModel`.
@MainActor
public struct SettingsSources {
    public var appTitle: @MainActor (String) -> String?
    public var hotkeyProblems: @MainActor () -> [String: CommandHotKeyProblem]
    public var inputSources: @MainActor () -> [KeyboardInputSource]
    public var secretsResponder: SecretsResponder?
    public var onPluginsChanged: @MainActor () -> Void
    public var pluginOpenURL: PluginSignInModel.URLOpener
    /// When true, the Carbon input-source list is read on first use instead of during the
    /// initial reload, so opening Settings does not pay for a page that may not be shown.
    public var deferInputSources: Bool

    public init(
        appTitle: @escaping @MainActor (String) -> String? = { _ in nil },
        hotkeyProblems: @escaping @MainActor () -> [String: CommandHotKeyProblem] = { [:] },
        inputSources: @escaping @MainActor () -> [KeyboardInputSource] = { [] },
        secretsResponder: SecretsResponder? = nil,
        onPluginsChanged: @escaping @MainActor () -> Void = {},
        pluginOpenURL: @escaping PluginSignInModel.URLOpener = AccountModel.liveOpenURL,
        deferInputSources: Bool = false
    ) {
        self.appTitle = appTitle
        self.hotkeyProblems = hotkeyProblems
        self.inputSources = inputSources
        self.secretsResponder = secretsResponder
        self.onPluginsChanged = onPluginsChanged
        self.pluginOpenURL = pluginOpenURL
        self.deferInputSources = deferInputSources
    }
}

/// One pin as the settings window lists it.
public struct PinnedEntry: Equatable, Identifiable, Sendable {
    public var id: String { key }
    public let key: String
    public let title: String
    /// No installed app, command or quicklink has this key now.
    public let isMissing: Bool
    /// Listed in `[root] disabled`; stays in `[home] pins` and shows again when re-enabled.
    public let isDisabled: Bool

    public init(key: String, title: String, isMissing: Bool, isDisabled: Bool = false) {
        self.key = key
        self.title = title
        self.isMissing = isMissing
        self.isDisabled = isDisabled
    }
}

/// One line of the Commands table.
public struct CommandsRow: Equatable, Identifiable, Sendable {
    public var id: String { key }
    public let key: String
    public let title: String
    public let symbol: String?
    public var aliases: [String]
    public var hotkey: String?
    /// Why its hotkey is not registered, if it is not.
    public var problem: String?
    /// Neither a command, a quicklink nor a known app: shown greyed with its key.
    public var isUnknown: Bool
}

/// What the settings window shows and changes. It reads everything through the core when the
/// window opens, writes each change at once, and lives only while the window is open. It never
/// asks for an empty-window block: that would replace the one the panel holds.
@MainActor
@Observable
public final class SettingsModel {
    /// Key under which the last-open settings page is persisted in `KeyValueStore`.
    public static let pageStoreKey = "settingsPage"
    /// Upper bound of `ui.suggestion_count`; pinned to the core's `MAX_SUGGESTIONS` in logic tests.
    public static let maxSuggestionCount = 12
    /// Preset delays offered for `launcher.pop_to_root_seconds` (in seconds).
    public static let popToRootChoices = [0, 15, 30, 60, 90, 180]

    @ObservationIgnored var core: CoreClient
    @ObservationIgnored private let loginItem: LoginItem
    @ObservationIgnored private let store: KeyValueStore
    @ObservationIgnored public let recorder: ShortcutRecorder?
    /// The title of an installed app by its stable id.
    @ObservationIgnored let appTitle: @MainActor (String) -> String?
    /// Why command hotkeys failed to register, by item key.
    @ObservationIgnored let hotkeyProblems: @MainActor () -> [String: CommandHotKeyProblem]
    /// Enabled select-capable keyboard sources on this Mac.
    @ObservationIgnored let inputSourcesProvider: @MainActor () -> [KeyboardInputSource]
    @ObservationIgnored let deferInputSources: Bool
    @ObservationIgnored var inputSourcesLoaded = false
    // During `reloadAll`, derived lists are rebuilt once at the end, not per section.
    @ObservationIgnored var isBatchReload = false
    @ObservationIgnored var batchNeedsPins = false
    @ObservationIgnored var batchNeedsCommands = false
    @ObservationIgnored var batchNeedsWindows = false
    @ObservationIgnored var batchNeedsFallbacks = false
    // Plugin titles/entries for `title(of:)`: one core read serves every pin and row.
    @ObservationIgnored var cachedPlugins: [InstalledPlugin]?
    @ObservationIgnored var cachedPluginEntries: [String: [PluginEntry]] = [:]
    /// Default TOML fragments read once from the core's setting descriptors.
    @ObservationIgnored private let defaults: [String: String]
    @ObservationIgnored public var onOpenLogFolder: (@MainActor () -> Void)?
    @ObservationIgnored public var onOpenConfig: (@MainActor () -> Void)?
    /// A write succeeded and the empty window may show something else now.
    @ObservationIgnored public var onHomeChanged: (@MainActor () -> Void)?
    @ObservationIgnored public var onAppearance: (@MainActor (String) -> Void)?
    @ObservationIgnored public var onHotkeysChanged: (@MainActor () -> Void)?
    @ObservationIgnored public var onUpdateTrackChanged: (@MainActor (AppReleaseChannel) -> Void)?
    @ObservationIgnored public var onCheckForUpdates: (@MainActor () -> Void)?
    @ObservationIgnored public var onInstallReadyUpdate: (@MainActor () -> Void)?
    @ObservationIgnored public var onSwitchToNightly: (@MainActor () -> Void)?

    /// The Snippets page's list and form, and the Clipboard page; both live with the window.
    @ObservationIgnored public let snippetEditor: SnippetEditorModel
    @ObservationIgnored public let clipboard: ClipboardSettingsModel
    @ObservationIgnored public let files: FilesSettingsModel
    @ObservationIgnored public let integrations: IntegrationsSettingsModel
    @ObservationIgnored public let timers: TimersSettingsModel
    @ObservationIgnored public let calendar: CalendarSettingsModel
    @ObservationIgnored public let windows: WindowSettingsModel
    @ObservationIgnored public let search: SearchSettingsModel
    @ObservationIgnored public let importExport: ImportExportModel
    @ObservationIgnored public let migrator: MigratorModel
    @ObservationIgnored public let account: AccountModel
    @ObservationIgnored let proxyReader: SystemProxyReader
    @ObservationIgnored public let plugins: PluginsSettingsModel
    @ObservationIgnored public let rates: RatesSettingsModel
    @ObservationIgnored public let web: WebSettingsModel
    @ObservationIgnored public let ergonomics: ErgonomicsSettingsModel
    @ObservationIgnored public let dictationSettings: DictationSettingsModel
    @ObservationIgnored public let aiSettings: AiSettingsModel
    @ObservationIgnored public let mcpSettings: McpSettingsModel
    @ObservationIgnored public let themeStudio: ThemeStudioModel
    @ObservationIgnored public let backupSync: BackupSyncSettingsModel
    public var pendingQuicklinkDraft: QuicklinkDraft?
    public var appActions: AppActionsSettingsModel?
    public var snippetStatus: SnippetStatus = .noSnippets
    public var pasteboardState: PasteboardAccessState = .recording {
        didSet { clipboard.state = pasteboardState }
    }
    public var isPasteRefused = false

    /// The page shown changed (the Files page re-probes access only while it is shown).
    @ObservationIgnored public var onPageChange: (@MainActor (SettingsPage) -> Void)?

    public var page: SettingsPage = .general {
        didSet {
            ensurePageLoaded(page)
            onPageChange?(page)
            store.set(page.rawValue, forKey: Self.pageStoreKey)
            recorder?.cancel()
            recordingTarget = nil
        }
    }

    private func ensurePageLoaded(_ target: SettingsPage) {
        switch target {
        case .ai:
            aiSettings.ensureLoaded()
        case .themeStudio, .widgets:
            themeStudio.ensureLoaded()
        case .importExport:
            backupSync.ensureLoaded()
        case .plugins:
            plugins.ensureLoaded()
        default:
            break
        }
    }
    public var errors: [SettingsControl: String] = [:]
    public var warnings: [SettingsControl: String] = [:]
    /// The control that records a shortcut right now.
    public var recordingTarget: SettingsControl?

    public let installedReleaseChannel: AppReleaseChannel
    public let installedVersion: String
    public let installedBuildCommit: String?
    public var updateTrack: AppReleaseChannel
    public var updateState: UpdateState = .idle
    public var isCoreUnavailable = false
    public var coreStartError: String?
    public var isDatabaseTooNew = false
    public var launcherCombo = ""
    public var loginState = LoginItemState.off
    public var appearance = ""
    public var windowMode = ""
    public var theme = "default"
    public var accent = "default"
    public var windowSize = "default"
    public var emojiSkinTone = "default"
    public var navigationKeys = "standard"
    public var projectsEnabled = false
    public var obsidianEnabled = false
    public var browsersEnabled = false
    public var showOn = "mouse"
    public var popToRootSeconds = 0
    public var inputSourceMacOS = ""
    public var availableInputSources: [KeyboardInputSource] = []
    public var showsSuggestions = true
    public var suggestionCount = 0
    public var pins: [PinnedEntry] = []
    public var hasHidden = false
    public var isAskingToClear = false
    public var commandRows: [CommandsRow] = []
    /// The core's built-in commands in its table order, read once per full reload; empty when the
    /// core could not list them.
    public internal(set) var commands: [CommandEntry] = []
    public var danglingText: String?
    public var quicklinks: [Quicklink] = []
    /// Every eligible fallback entry, the shown ones first in shown order, then the hidden ones.
    public var fallbackEntries: [FallbackEntry] = []
    /// Says a moved entry's new place to VoiceOver ("Google Search, 2 of 14").
    public var announcer: Announcer?
    public static let minRemPx = 1
    public static let maxRemPx = 1000
    public static let minPasswordLength = 8
    public static let maxPasswordLength = 128
    public static let clearCalcHistoryQuestion = "Delete all calculator history? This cannot be undone."

    public var isLearning = true
    public var decimalSeparator = ""
    public var calcHistory = true
    public var remPx = 16
    public var isAskingToClearCalcHistory = false
    public var calcHistoryClearedText: String?
    public var isDeveloperMode = false
    public var pluginCreateFolder = ""
    public var pluginAuthor = ""
    public var pluginEditor = ""
    public var passwordLength = 20
    public var passwordSymbols = true
    public var proxyMode = "system"
    public var manualProxy = ""
    public var systemProxySummary = "System proxy: none"
    /// The row selected on the Commands or Quicklinks page (from the panel's action list).
    public var selectedKey: String?
    /// An item opened from the action list that has no row yet; kept only once it has an alias
    /// or a hotkey.
    public var transientKey: String?

    public init(
        core: CoreClient, loginItem: LoginItem, store: KeyValueStore, recorder: ShortcutRecorder?,
        sources: SettingsSources = SettingsSources(),
        account: AccountModel? = nil,
        proxyReader: SystemProxyReader = SystemProxyReader(),
        installedReleaseChannel: AppReleaseChannel = .current,
        installedVersion: String = AppReleaseChannel.appVersion(),
        installedBuildCommit: String? = AppReleaseChannel.buildCommit()
    ) {
        self.core = core
        self.loginItem = loginItem
        self.store = store
        self.recorder = recorder
        self.installedReleaseChannel = installedReleaseChannel
        self.installedVersion = installedVersion
        self.installedBuildCommit = installedBuildCommit
        self.updateTrack = AppReleaseChannel.selectedTrack(store: store, installed: installedReleaseChannel)
        self.appTitle = sources.appTitle
        self.hotkeyProblems = sources.hotkeyProblems
        self.inputSourcesProvider = sources.inputSources
        self.deferInputSources = sources.deferInputSources
        self.proxyReader = proxyReader
        let described = (try? core.settingDescriptors()) ?? []
        self.defaults = Dictionary(uniqueKeysWithValues: described.map { ($0.key, $0.defaultValue) })
        snippetEditor = SnippetEditorModel(core: core)
        clipboard = ClipboardSettingsModel(core: core, appName: sources.appTitle)
        files = FilesSettingsModel(core: core, home: NSHomeDirectory())
        integrations = IntegrationsSettingsModel(core: core)
        timers = TimersSettingsModel(core: core, descriptors: described)
        calendar = CalendarSettingsModel(core: core, openURL: sources.pluginOpenURL)
        windows = WindowSettingsModel(core: core, hotkeyProblems: sources.hotkeyProblems)
        search = SearchSettingsModel(core: core)
        importExport = ImportExportModel(core: core)
        migrator = MigratorModel(core: core)
        rates = RatesSettingsModel(core: core)
        web = WebSettingsModel(core: core)
        ergonomics = ErgonomicsSettingsModel(core: core)
        dictationSettings = DictationSettingsModel(core: core)
        aiSettings = AiSettingsModel(core: core, deferLoad: true)
        mcpSettings = McpSettingsModel(core: core)
        themeStudio = ThemeStudioModel(core: core, deferLoad: true)
        backupSync = BackupSyncSettingsModel(core: core, deferLoad: true)
        self.account = account ?? AccountModel(core: core)
        plugins = PluginsSettingsModel(
            core: core,
            secretsResponder: sources.secretsResponder,
            openURL: sources.pluginOpenURL,
            onPluginsChanged: sources.onPluginsChanged
        )
        wireStudioCallbacks()
        importExport.onDataChanged = { [weak self] in
            self?.reloadAll()
            if let list = try? self?.core.snippetList() {
                self?.snippetEditor.replace(list)
            }
        }
        migrator.onDataChanged = { [weak self] in
            self?.reloadAll()
            if let list = try? self?.core.snippetList() {
                self?.snippetEditor.replace(list)
            }
            self?.windows.reload()
            self?.onHomeChanged?()
            self?.onHotkeysChanged?()
        }
        if let saved = store.string(forKey: Self.pageStoreKey), let page = SettingsPage(rawValue: saved) {
            self.page = page
        }
        reloadAll()
        if self.page == .account && !self.account.isServerConfigured {
            self.page = .general
        }
        ensurePageLoaded(self.page)
    }

    /// Sidebar pages visible now (Account is listed only when an account server is configured).
    public var visiblePages: [SettingsPage] {
        SettingsPage.allCases.filter { $0 != .account || account.isServerConfigured }
    }

    // MARK: reading

    public func reloadAll() {
        invalidatePluginTitleCache()
        commands = (try? core.commandList()) ?? []
        isBatchReload = true
        batchNeedsPins = false
        batchNeedsCommands = false
        batchNeedsWindows = false
        batchNeedsFallbacks = false
        for section in [
            "commands", "ui", "emoji", "home", "core", "calculator", "root", "devtools", "launcher",
            "projects", "obsidian", "browsers", "calendar", "network", "cloud", "plugins",
        ] {
            reload(section: section)
        }
        loginState = loginItem.state
        reloadQuicklinks()
        reloadDangling()
        isBatchReload = false
        if batchNeedsPins {
            batchNeedsPins = false
            reloadPins()
        }
        if batchNeedsCommands {
            batchNeedsCommands = false
            reloadCommands()
        }
        if batchNeedsWindows {
            batchNeedsWindows = false
            windows.reload()
        }
        if batchNeedsFallbacks {
            batchNeedsFallbacks = false
            reloadFallbacks()
        }
    }

    /// A section changed (a write here, or a hand edit of config.toml): read it again.
    public func reload(section: String) {
        switch section {
        case "snippets":
            snippetEditor.reloadSettings()
        case "clipboard", "clipboard_history", "text", "text_in_images":
            clipboard.reload()
        case "files":
            files.reload()
        case "projects":
            projectsEnabled = core.boolSetting("projects.enabled") ?? defaultBool("projects.enabled")
            reloadCommandList()
        case "obsidian":
            obsidianEnabled = core.boolSetting("obsidian.enabled") ?? defaultBool("obsidian.enabled")
            reloadCommandList()
        case "browsers":
            browsersEnabled = core.boolSetting("browsers.enabled") ?? defaultBool("browsers.enabled")
            reloadCommandList()
        case "contacts", "shell", "terminals", "packages", "onepassword", "bitwarden":
            integrations.reload(section: section)
            reloadCommands()
        case "timers":
            timers.reload()
        case "calendar":
            calendar.reload()
            reloadCommandList()
        case "commands":
            launcherCombo = core.stringSetting("commands.launcher_hotkey") ?? defaultString("commands.launcher_hotkey")
            reloadCommands()
            reloadWindowsOnce()
        case "windows":
            reloadWindowsOnce()
        case "ui":
            reloadUIVisualSettings()
        case "emoji":
            reloadEmojiSettings()
        case "home":
            reloadPins()
            hasHidden = (try? core.setting("home.hidden")).map { $0 != "[]" } ?? false
        case "core":
            isLearning = core.boolSetting("core.learning") ?? defaultBool("core.learning")
            isDeveloperMode = core.boolSetting("core.developer_mode") ?? defaultBool("core.developer_mode")
            accountChanged()
        case "plugins":
            invalidatePluginTitleCache()
            pluginCreateFolder = core.stringSetting("plugins.create_folder") ?? ""
            pluginAuthor = core.stringSetting("plugins.author") ?? ""
            pluginEditor = core.stringSetting("plugins.editor") ?? ""
        case "network":
            reloadNetworkProxy()
        case "cloud":
            accountChanged()
        case "calculator":
            decimalSeparator =
                core.stringSetting("calculator.decimal_separator") ?? defaultString("calculator.decimal_separator")
            calcHistory = core.boolSetting("calculator.history") ?? defaultBool("calculator.history")
            remPx = core.intSetting("calculator.rem_px") ?? defaultInt("calculator.rem_px")
            rates.reload()
        case "devtools":
            passwordLength = core.intSetting("devtools.password_length") ?? defaultInt("devtools.password_length")
            passwordSymbols = core.boolSetting("devtools.password_symbols") ?? defaultBool("devtools.password_symbols")
        case "hyperkey", "auto_quit", "quicklinks", "paste":
            ergonomics.reload(section: section)
        case "dictation", "dictation_locale":
            dictationSettings.reload()
        case "ai":
            aiSettings.reload()
        case "mcp":
            mcpSettings.reload()
        case "theme_studio", "widgets", "backup", "byo_sync", "sync_e2ee":
            reloadStudio(section: section)
        case "fallbacks":
            reloadFallbacks()
        case "root":
            search.reload()
            reloadPins()
        case "launcher":
            navigationKeys =
                core.stringSetting("launcher.navigation_keys") ?? defaultString("launcher.navigation_keys")
            showOn = core.stringSetting("launcher.show_on") ?? defaultString("launcher.show_on")
            popToRootSeconds =
                core.intSetting("launcher.pop_to_root_seconds") ?? defaultInt("launcher.pop_to_root_seconds")
            inputSourceMacOS =
                core.stringSetting("launcher.input_source_macos") ?? defaultString("launcher.input_source_macos")
            ergonomics.reload(section: "launcher")
            if !deferInputSources {
                inputSourcesLoaded = true
                availableInputSources = inputSourcesProvider()
            }
        default:
            break
        }
    }

    public func reloadQuicklinks() {
        quicklinks = (try? core.quicklinks()) ?? []
        reloadPins()
        reloadCommands()
        // The core sends no settings change for a quicklink edit, so this page's list is read again
        // after every one the model makes.
        reloadFallbacks()
    }

    func defaultString(_ key: String) -> String {
        defaults[key].flatMap(TomlList.decodeString) ?? ""
    }

    func defaultBool(_ key: String) -> Bool {
        defaults[key].flatMap(TomlList.decodeBool) ?? false
    }

    func defaultInt(_ key: String) -> Int {
        defaults[key].flatMap(TomlList.decodeInt) ?? 0
    }

    // MARK: writing

    /// A TOML basic string: quotes and backslashes escaped, so any text the user types stays
    /// one value.
    public static func tomlString(_ text: String) -> String {
        TomlList.encodeString(text)
    }

    func write(_ control: SettingsControl, _ body: () throws(FlashError) -> Void) {
        do {
            try body()
            errors[control] = nil
        } catch {
            // The core's message only; the user's text is never logged.
            errors[control] =
                error.kind == .configInvalid
                ? LauncherController.text(for: error) : error.message
        }
    }

    public func setAppearance(_ value: String) {
        write(.appearance) { () throws(FlashError) in try core.setSetting("ui.appearance", Self.tomlString(value)) }
        appearance = value
        onAppearance?(value)
    }

    public func setWindowMode(_ value: String) {
        write(.windowMode) { () throws(FlashError) in try core.setSetting("ui.window_mode", Self.tomlString(value)) }
        windowMode = value
    }

    public func setNavigationKeys(_ value: String) {
        write(.navigationKeys) { () throws(FlashError) in
            try core.setSetting("launcher.navigation_keys", Self.tomlString(value))
        }
        navigationKeys = value
    }

    public func setShowOn(_ value: String) {
        write(.showOn) { () throws(FlashError) in
            try core.setSetting("launcher.show_on", Self.tomlString(value))
        }
        showOn = value
    }

    public func setPopToRootSeconds(_ seconds: Int) {
        write(.popToRoot) { () throws(FlashError) in
            try core.setSetting("launcher.pop_to_root_seconds", String(seconds))
        }
        popToRootSeconds = seconds
    }

    public func setInputSourceMacOS(_ id: String) {
        write(.inputSourceMacOS) { () throws(FlashError) in
            try core.setSetting("launcher.input_source_macos", Self.tomlString(id))
        }
        inputSourceMacOS = id
    }

    public func setSuggestions(_ on: Bool) {
        write(.suggestions) { () throws(FlashError) in try core.setSetting("ui.suggestions", TomlList.encodeBool(on)) }
        showsSuggestions = on
    }

    public func setSuggestionCount(_ count: Int) {
        let clamped = min(max(count, 1), Self.maxSuggestionCount)
        write(.suggestions) { () throws(FlashError) in try core.setSetting("ui.suggestion_count", String(clamped)) }
        suggestionCount = clamped
    }

    public func setLearning(_ on: Bool) {
        write(.learning) { () throws(FlashError) in try core.setSetting("core.learning", TomlList.encodeBool(on)) }
        isLearning = on
    }

    public func setProjectsEnabled(_ on: Bool) {
        write(.projectsEnabled) { () throws(FlashError) in
            try core.setSetting("projects.enabled", TomlList.encodeBool(on))
        }
        projectsEnabled = on
    }

    public func setObsidianEnabled(_ on: Bool) {
        write(.obsidianEnabled) { () throws(FlashError) in
            try core.setSetting("obsidian.enabled", TomlList.encodeBool(on))
        }
        obsidianEnabled = on
    }

    public func setBrowsersEnabled(_ on: Bool) {
        write(.browsersEnabled) { () throws(FlashError) in
            try core.setSetting("browsers.enabled", TomlList.encodeBool(on))
        }
        browsersEnabled = on
    }

    public func setDecimalSeparator(_ value: String) {
        write(.decimalSeparator) { () throws(FlashError) in
            try core.setSetting("calculator.decimal_separator", Self.tomlString(value))
        }
        decimalSeparator = value
    }

    public func setCalcHistory(_ on: Bool) {
        write(.calcHistory) { () throws(FlashError) in
            try core.setSetting("calculator.history", TomlList.encodeBool(on))
        }
        calcHistory = on
    }

    public func setRemPx(_ value: Int) {
        let clamped = min(max(value, Self.minRemPx), Self.maxRemPx)
        write(.remPx) { () throws(FlashError) in
            try core.setSetting("calculator.rem_px", "\(clamped)")
        }
        remPx = clamped
    }

    public func confirmClearCalcHistory() {
        isAskingToClearCalcHistory = false
        do {
            let removed = try core.clearCalcHistory()
            errors[.clearCalcHistory] = nil
            calcHistoryClearedText =
                removed == 1 ? "Deleted 1 calculation" : "Deleted \(removed) calculations"
        } catch {
            errors[.clearCalcHistory] = error.message
        }
    }

    public func setDeveloperMode(_ on: Bool) {
        write(.developerMode) { () throws(FlashError) in
            try core.setSetting("core.developer_mode", TomlList.encodeBool(on))
        }
        isDeveloperMode = on
    }

    public func setPluginCreateFolder(_ path: String) {
        write(.developerMode) { () throws(FlashError) in
            try core.setSetting("plugins.create_folder", Self.tomlString(path))
        }
        pluginCreateFolder = path
    }

    public func setPluginAuthor(_ author: String) {
        write(.developerMode) { () throws(FlashError) in
            try core.setSetting("plugins.author", Self.tomlString(author))
        }
        pluginAuthor = author
    }

    public func setPluginEditor(_ editor: String) {
        write(.developerMode) { () throws(FlashError) in
            try core.setSetting("plugins.editor", Self.tomlString(editor))
        }
        pluginEditor = editor
    }

    public func choosePluginCreateFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url {
            setPluginCreateFolder(url.path(percentEncoded: false))
        }
    }

    public func setPasswordLength(_ length: Int) {
        let clamped = min(max(length, Self.minPasswordLength), Self.maxPasswordLength)
        write(.passwordLength) { () throws(FlashError) in
            try core.setSetting("devtools.password_length", "\(clamped)")
        }
        passwordLength = clamped
    }

    public func setPasswordSymbols(_ on: Bool) {
        write(.passwordSymbols) { () throws(FlashError) in
            try core.setSetting("devtools.password_symbols", TomlList.encodeBool(on))
        }
        passwordSymbols = on
    }

    public func setLoginItem(_ on: Bool) {
        errors[.loginItem] = loginItem.set(on)
        loginState = loginItem.state
    }

    public func openLoginItemSettings() {
        loginItem.openSystemSettings()
    }

    public func setUpdateTrack(_ track: AppReleaseChannel) {
        AppReleaseChannel.setSelectedTrack(track, store: store)
        guard updateTrack != track else { return }
        updateTrack = track
        onUpdateTrackChanged?(track)
    }

    public func checkForUpdates() {
        onCheckForUpdates?()
    }

    public func installReadyUpdate() {
        onInstallReadyUpdate?()
    }

    public func switchToNightlyToRecover() {
        onSwitchToNightly?()
    }

    /// File search's live state changed.
    public func filesChanged() {
        files.refresh()
    }

    /// Lets go of the core. SwiftUI frees a closed window's view graph, and the model with it, a
    /// main-loop turn later; at quit that turn never comes before the log stops, so the core
    /// would outlive it.
    public func detach() {
        core = UnavailableCore()
        snippetEditor.detach()
        clipboard.detach()
        files.detach()
        timers.detach()
        calendar.detach()
        windows.detach()
        search.detach()
        integrations.detach()
        plugins.detach()
        importExport.detach()
        migrator.detach()
        rates.detach()
        appActions?.onDisappear()
        ergonomics.detach()
        dictationSettings.detach()
        aiSettings.detach()
        mcpSettings.detach()
        detachStudio()
        web.detach()
        account.detach()
    }
}

extension SettingsModel {
    /// A fresh snippet list from the core or the watcher.
    public func snippetsLoaded(_ list: [Snippet]) {
        snippetEditor.replace(list)
    }
}

import CFlash

/// Where a search looks; same numbers as `FlashScope`.
public enum SearchScope: UInt32, Sendable {
    case root = 0
    /// Clipboard history; the app opens it for a `showList("clipboard")` action.
    case clipboard = 1
    /// Files and folders only, up to 50 rows.
    case files = 2
    /// One installed plugin's rows; `search`'s `plugin` names it.
    case plugin = 3
    /// Running processes and listening TCP ports.
    case processes = 4
    /// Audio output devices.
    case audioOutput = 5
    /// Audio input devices.
    case audioInput = 6
    /// Running and paused timers, pomodoro and keep awake.
    case timers = 7
    /// Actions on the held text input; the query filters them by title.
    case text = 8
    /// Open windows of running apps.
    case openWindows = 9
    /// Menu bar items of the frontmost app.
    case menuItems = 10
    /// Text translation scope.
    case translate = 11
    /// System dictionary definition scope.
    case define = 12
    /// Calculator history entries.
    case calculator = 13
    /// Recent projects of installed editors.
    case projects = 14
    /// Obsidian vaults, daily notes, and notes.
    case obsidian = 15
    /// Live shell output scope.
    case output = 16
    /// OS package manager catalog scope.
    case packages = 17
    /// 1Password items.
    case onePassword = 18
    /// Bitwarden items.
    case bitwarden = 19
    /// Snippets scope with optional tag filter.
    case snippets = 20
    /// Quicklinks scope with optional tag filter.
    case quicklinks = 21
    /// Live System Monitor scope.
    case monitor = 22
    /// Local IP Addresses scope.
    case ipAddresses = 23
    /// macOS Speed Test scope.
    case speedTest = 24
    /// Paired Bluetooth Devices scope.
    case bluetooth = 25
    /// Wi-Fi networks scope.
    case wifi = 26
    /// In-app plugin store entries.
    case store = 27
    /// Source files of a store plugin.
    case storeSource = 28
    /// Publish draft findings or author submissions.
    case storePublish = 29
    /// Top list page of the plugin named in `plugin`.
    case pluginPage = 30
    case fileSelection = 31
    /// Built-in plugin templates for Create Plugin.
    case pluginTemplates = 32
    case frontTab = 33
    case nowPlaying = 34
    /// Browser history pages across installed browsers.
    case browserHistory = 35
    /// Browser bookmarks across installed browsers.
    case bookmarks = 36
    /// Pages visited in Flash's web panel.
    case webHistory = 37
    /// Live tabs across running browsers.
    case browserTabs = 38
    /// Screenshots in configured or system screenshot folders.
    case screenshots = 39
    /// Upcoming calendar events in My Schedule.
    case calendar = 40
    /// macOS Contacts emails and phone numbers (`SearchScope.contacts`).
    case contacts = 41
    /// macOS Reminders open/session-completed items and Add Reminder tail (`SearchScope.reminders`).
    case reminders = 42
    /// Dedicated Add Reminder scope (`SearchScope.reminderAdd`).
    case reminderAdd = 43
    /// OS notes search scope (`SearchScope.appNotes`).
    case appNotes = 44
    /// Dedicated Create Note scope (`SearchScope.appNoteCreate`).
    case appNoteCreate = 45
    /// Static Unicode CLDR emoji catalog scope (`SearchScope.emoji`).
    case emoji = 46
    /// Indexed Downloads folder files sorted newest first (`SearchScope.downloads`).
    case downloads = 47
    /// Recently modified indexed non-system files sorted newest first (`SearchScope.recentFiles`).
    case recentFiles = 48
    /// First-party local Markdown notes scope (`SearchScope.flashNotes`).
    case flashNotes = 49
    /// First-party local Flash tasks scope (`SearchScope.flashTasks`).
    case flashTasks = 50
    /// In-RAM hierarchical folder navigator (`SearchScope.folderBrowse`).
    case folderBrowse = 51
    /// In-RAM largest and oldest file finder (`SearchScope.largeFiles`).
    case largeFiles = 52
    /// Indexed local Git repositories with branch resolution (`SearchScope.gitRepos`).
    case gitRepos = 53
    /// Parsed SSH hosts from `~/.ssh/config` (`SearchScope.sshHosts`).
    case sshHosts = 54
    /// Offline Cron explainer and linear-time Regex tester (`SearchScope.devTester`).
    case devTester = 55
    /// RAM-only multi-file buffer and bulk file actions (`SearchScope.fileBuffer`).
    case fileBuffer = 56
    /// Live-preview batch renamer with atomic rename and undo (`SearchScope.batchRename`).
    case batchRename = 57
    /// Local Docker container control (`SearchScope.docker`).
    case docker = 58
    /// RAM-only FIFO / LIFO paste stack (`SearchScope.pasteStack`).
    case pasteStack = 59
    /// Persistent workspace scenes launcher (`SearchScope.workspaces`).
    case workspaces = 60
    /// Frontmost app keyboard shortcut cheatsheet (`SearchScope.shortcutCheatsheet`).
    case shortcutCheatsheet = 61
    /// Offline 2FA / TOTP generator and verification code extractor (`SearchScope.otp`).
    case otp = 62
    /// Pinned floating documentation and web URLs (`SearchScope.floatingWebDocs`).
    case floatingWebDocs = 63
    /// Hyper Key chord-to-target mappings (`SearchScope.hyperKey`).
    case hyperKey = 64
    /// Fast Image Tools (resize, compress, convert, remove background; `SearchScope.imageTools`).
    case imageTools = 65
    /// Disk Space Map & Dev Cache Hunter (`SearchScope.diskCacheHunter`).
    case diskCacheHunter = 66
    /// File Integrity & Hash Verifier (`SearchScope.fileHash`).
    case fileHash = 67
    /// Rule-based folder automation (`SearchScope.folderRules`).
    case folderRules = 68
    /// One-click PIN-protected LAN file share (`SearchScope.lanDrop`).
    case lanDrop = 69
    /// Hosts & Local DNS Profiles (`SearchScope.hostsProfiles`).
    case hostsProfiles = 70
    /// Environment Variables & PATH Inspector (`SearchScope.envManager`).
    case envManager = 71
    /// Duplicate File & Photo Finder (`SearchScope.duplicateFinder`).
    case duplicateFinder = 72
    /// One-Click Desktop Tidy (`SearchScope.desktopTidy`).
    case desktopTidy = 73
    /// Startup & Background Services Inspector (`SearchScope.startupServices`).
    case startupServices = 74
    /// Universal Archive Inspector & Safe Extractor (`SearchScope.archiveInspector`).
    case archiveInspector = 75
    /// App Leftover & Data Inspector (`SearchScope.appLeftovers`).
    case appLeftovers = 76
    /// Local X.509 PEM/DER Certificate Inspector (`SearchScope.certInspector`).
    case certInspector = 77
    /// Project Folder Template Scaffolder (`SearchScope.folderTemplates`).
    case folderTemplates = 78
    /// Offline Password Strength & Entropy Auditor (`SearchScope.passwordAudit`).
    case passwordAudit = 79
    /// Folder Diff & BLAKE3 Content Compare (`SearchScope.dirCompare`).
    case dirCompare = 80
    /// Composable Offline `.gitignore` Generator & Matcher (`SearchScope.gitignoreGen`).
    case gitignoreGen = 81
    /// Offline Markdown Table, TOC & Link Formatter (`SearchScope.markdownTools`).
    case markdownTools = 82
    /// Offline IPv4 / IPv6 CIDR Subnet Calculator (`SearchScope.subnetCalc`).
    case subnetCalc = 83
    /// Offline `.env` Diff & Template Validator (`SearchScope.envDiff`).
    case envDiff = 84
    /// Offline HTTP/cURL & Query-String Inspector (`SearchScope.httpInspector`).
    case httpInspector = 85
}

/// App-supplied project source for `Core.projectsSupply`; same numbers as `FlashProjectSource`.
public enum ProjectSource: UInt32, Sendable {
    /// Xcode recent projects supplied by the macOS app.
    case xcode = 1
}

/// App-supplied bookmark source for `Core.bookmarksSupply`; same numbers as `FlashBookmarkSource`.
public enum BookmarkSource: UInt32, Sendable {
    /// Safari bookmarks and Reading List supplied by the macOS app.
    case safari = 1
}

/// One bookmark record supplied to `Core.bookmarksSupply`.
public struct BookmarkRecord: Sendable, Equatable {
    public let id: String
    public let title: String
    public let url: String
    public let folder: String

    public init(id: String, title: String, url: String, folder: String) {
        self.id = id
        self.title = title
        self.url = url
        self.folder = folder
    }
}

/// How `openInApp` opens its target paths in the named application.
public enum OpenInAppMode: String, Sendable, Equatable {
    case documents
    case arguments
}

/// How a row was picked; same numbers as `FlashPick`.
public enum Pick: UInt32, Sendable {
    case primary = 0
    case alternate = 1
    /// The third to the eighth action of a plugin row (`FLASH_RECORD_KIND_PLUGIN_ITEM`); every
    /// other row refuses them with `.invalidArgument`.
    case action3 = 2
    case action4 = 3
    case action5 = 4
    case action6 = 5
    case action7 = 6
    case action8 = 7
    /// A text clip pasted without its rich formats.
    case plainText = 8
    /// A password row's username, answered with `.copyText`.
    case username = 9
    /// Paste a text clip's RTF representation.
    case pasteRtf = 10
    /// Paste a text clip's HTML representation.
    case pasteHtml = 11
    /// Paste a text clip's HTML source as plain text.
    case pasteHtmlSource = 12
    /// Paste a file-list clip's paths as plain text.
    case pastePaths = 13
    case imageText = 14
}

/// Bitmask narrowing `.clipboard` searches (`FLASH_CLIP_KINDS_*`); empty means every kind.
public struct ClipKinds: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let text = ClipKinds(rawValue: UInt32(FLASH_CLIP_KINDS_TEXT))
    public static let image = ClipKinds(rawValue: UInt32(FLASH_CLIP_KINDS_IMAGE))
    public static let files = ClipKinds(rawValue: UInt32(FLASH_CLIP_KINDS_FILES))
}

/// What the app does for a picked row. The app performs it; the core only decides.
public enum FlashAction: Sendable, Equatable {
    case none
    case openApp(String)
    case openFile(String)
    case openURL(String)
    case copyText(String)
    case pasteText(String)
    case system(String)
    case showList(String)
    /// Paste the clip with this id in all its formats; read it with `clip(id:)`.
    case pasteClip(String)
    /// Paste a calculator result into the front app: the copied form, not the grouped title.
    case pasteCalcResult(String)
    /// Show this absolute path selected in Finder; do not open it.
    case revealFile(String)
    /// Run one of Flash's own commands by name (`settings`, `whats_new`, `quit`, `reload_apps`).
    case flashCommand(String)
    /// Copy the clip with this 64-char hex id in all its formats, without pasting (âŒ˜Enter on a
    /// clip); read it with `clip(id:)`.
    case copyClip(String)
    /// Open the sub-list `list` (`files`, `clipboard`) with its field holding `text` (may be
    /// empty), and search it; the panel stays.
    case searchList(list: String, text: String)
    /// Open the scope of the installed plugin `plugin` with its field holding `text` (may be
    /// empty), and search it with `.plugin`; the panel stays.
    case openPlugin(plugin: String, text: String)
    /// Replace the field's text with this in the current scope and search it; the panel stays.
    case setQuery(String)
    /// The plugin performs it: keep the panel and do nothing else. A `.pluginAction` event may
    /// follow; no block of its own does.
    case pending
    /// Show one line in the panel's status line while the panel stays; arrives only in `.pluginAction`.
    case showMessage(String)
    /// Copy an image file to the clipboard (`kind` is `"png"`, `"gif"`, or `"jpeg"`, `path` is absolute).
    case copyImage(kind: String, path: String)
    /// Copy the file at this absolute path to the clipboard as a file reference.
    case copyFile(String)
    /// Paste only the plain text of the clip with this id; HTML and RTF are left out.
    case pasteClipPlain(String)
    /// Run a core-managed program for this item key through `runProgram(_:)` after hiding the panel.
    case runProgram(String)
    /// Ask the process identified by `"<pid>.<start_us>"` to quit cleanly.
    case quitProcess(String)
    /// Force-quit the process identified by `"<pid>.<start_us>"` at once.
    case forceQuitProcess(String)
    /// Set the default audio device; `direction` is `"output"` or `"input"`, `uid` is the device UID.
    case setAudioDevice(direction: String, uid: String)
    /// A timer, pomodoro, or keep-awake entry changed; reconcile from `timerList()`.
    case timersChanged
    /// Place the front window with the built-in or custom command id (`left_half`, `7`).
    case window(String)
    /// Apply the saved window layout whose database id is this decimal string.
    case windowLayout(String)
    /// Copy text marked confidential and restricted to this Mac; cleared after a timeout.
    case copyConcealed(String)
    /// Show the system colour sampler with the panel hidden and report the picked colour to `colorPicked(rgba:)`.
    case pickColor
    /// Paste a generated or transformed result into the front app with temporary-paste markers.
    case pasteResult(String)
    /// Bring the open window identified by this opaque token to the front.
    case focusWindow(String)
    /// Render the snippet template with `renderSnippet`, paste it, and place the caret at `cursorAt`.
    case pasteSnippet(String)
    /// Render the snippet template with `renderSnippet` and copy it; `cursorAt` is ignored.
    case copySnippet(String)
    /// Press the menu bar item identified by this opaque token in the target app.
    case pressMenuItem(String)
    /// Open the system's dictionary app at this word or phrase.
    case showDefinition(String)
    /// Open one or more paths with a named application (`.app` bundle path on macOS).
    case openInApp(mode: OpenInAppMode, app: String, paths: [String])
    /// Switch to `.output` scope and start `runKey` via `runProgram(_:)`, remembering `command`.
    case runWithOutput(runKey: String, command: String)
    /// Open a terminal tab, window, profile, or command; the panel hides first.
    case openTerminal(terminalID: String, kind: String, folder: String, profile: String, command: String)
    /// Hide the panel, then call `fetchSecret(arg:)` with this decimal request id.
    case copySecret(String)
    /// Turn the search field into a password field for this provider (`"bitwarden"`).
    case askMasterPassword(String)
    /// Open a URL or path with a named application (`app` is the launch path, `target` is URL/path).
    case openWith(app: String, target: String)
    /// Render quicklink `id` with `renderQuicklink` and open the result (`inlineArg` may be empty).
    case openQuicklink(id: Int64, inlineArg: String, alternate: Bool)
    /// Paste clipboard item `id` in `format` (`"rtf"`, `"html"`, `"html_source"`, `"paths"`).
    case pasteClipAs(id: String, format: String)
    /// Paste clipboard item `id` with temporary-paste markers (Paste Sequentially).
    case pasteClipUnrecorded(String)
    /// Show the QR code view in the panel for UTF-8 text.
    case showQrCode(String)
    /// Connect or disconnect a paired Bluetooth device; the panel stays.
    case setBluetoothConnection(op: String, address: String)
    /// Join a Wi-Fi network by SSID using OS-held credentials; the panel stays.
    case joinWifiNetwork(String)
    /// Ask the OS once for Location access so Wi-Fi network names become visible; the panel stays.
    case allowWifiNames
    /// Open Settings directly to the Plugins page for the named plugin id.
    case openPluginSettings(String)
    /// The core queued a store task (`install`, `update`, `uninstall`, `remove`, `dismiss`,
    /// `check`, `publish`, `refresh`).
    case storeTask(String)
    /// Enter `.storeSource` scope for the plugin id.
    case openStoreSource(String)
    /// Ask the user for a plugin folder, prepare a publish draft off main, and open `"store-publish"`.
    case publishPlugin
    /// Show page number for plugin (`pageNo == 0` returns to scope rows).
    case showPage(plugin: String, pageNo: UInt32)
    /// Hide the launcher panel.
    case hidePanel
    /// Save file at `sourcePath` with suggested `name`, marking it downloaded.
    case saveFile(sourcePath: String, name: String)
    case openAppObjects(list: String, route: String)
    /// Create a plugin from template id and name via `Core.createPlugin(template:name:)`.
    case createPlugin(template: String, name: String)
    /// Toggle play/pause on the player identified by `token`; the panel hides first.
    case togglePlayback(token: String)
    /// Open `url` inside Flash's web panel; the launcher stays.
    case openWebPanel(String)
    /// Switch to, reload, close, or allow listing for a browser tab; arg is LF-delimited fields.
    case browserTab(String)
    /// Write the image at `path` transiently (`kind` = `"png"|"gif"|"jpeg"|"tiff"|"heic"`), paste, and restore; panel hides first.
    case pasteImage(kind: String, path: String)
    /// Resolve the newest screenshot off-main (`"paste"` or `"copy"`) and perform its action.
    case latestScreenshot(String)
    /// Core runs a calendar task (`"refresh"`). Panel stays open.
    case calendarTask(String)
    /// Open the native Calendar day/week window (`arg` is an optional event item key or empty).
    case openCalendarWindow(String)
    /// Mark the reminder identified by `token` complete; panel remains open.
    case completeReminder(token: String)
    /// Mark the session-completed reminder identified by `token` open again; panel remains open.
    case reopenReminder(token: String)
    /// Create a new reminder with trimmed `title` in the default list and hide the panel.
    case addReminder(title: String)
    /// Open the note identified by `token` in the notes app and bring it forward; panel hides first.
    case showAppNote(token: String)
    /// Create a new note with `text` in the default folder and open it; panel hides first.
    case createAppNote(text: String)
    /// Lock the keyboard behind the floating Clean Keyboard overlay; panel hides first.
    case cleanKeyboard
    /// Open the floating Notes & Tasks window (`arg`: note id, `"new"`, `"tab:tasks"`, `"task:<id>"`, or empty).
    case openFlashNotesWindow(String)
    /// Quick-added a local Flash task (`arg`: created task id); panel stays open and refreshes.
    case quickAddFlashTask(taskID: String)
}

extension Core {
    /// Queues a search and returns its query number at once; the block arrives as `.results`.
    /// Text over 1024 UTF-8 bytes (16 KiB in a plugin scope whose latest reply asked for multiline
    /// input) is cut at the last whole character and searched. `plugin` is
    /// the id of the installed plugin a `.plugin` search looks in, and is ignored in every other
    /// scope; an empty one with `.plugin` throws `.invalidArgument`.
    @discardableResult
    public func search(
        _ text: String, scope: SearchScope = .root, limit: UInt32 = 0, offset: UInt32 = 0,
        plugin: String = "", clipKinds: ClipKinds = [], tag: String = "",
        filter: String = "", cursor: String = ""
    ) throws(FlashError) -> UInt64 {
        var text = text
        var plugin = plugin
        var tag = tag
        var filter = filter
        var cursor = cursor
        var queryNo: UInt64 = 0
        try text.withTypedUTF8 { (bytes) throws(FlashError) in
            try plugin.withTypedUTF8 { (id) throws(FlashError) in
                try tag.withTypedUTF8 { (tagBytes) throws(FlashError) in
                    try filter.withTypedUTF8 { (filterBytes) throws(FlashError) in
                        try cursor.withTypedUTF8 { (cursorBytes) throws(FlashError) in
                            var request = FlashSearchRequest(
                                struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size),
                                text: FlashStr(ptr: bytes.baseAddress, len: bytes.count),
                                scope: scope.rawValue,
                                limit: limit,
                                offset: offset,
                                plugin: FlashStr(ptr: id.baseAddress, len: id.count),
                                clip_kinds: clipKinds.rawValue,
                                reserved: 0,
                                tag: FlashStr(ptr: tagBytes.baseAddress, len: tagBytes.count),
                                filter: FlashStr(ptr: filterBytes.baseAddress, len: filterBytes.count),
                                cursor: FlashStr(ptr: cursorBytes.baseAddress, len: cursorBytes.count)
                            )
                            try check { flash_search(handle, &request, &queryNo, $0) }
                        }
                    }
                }
            }
        }
        return queryNo
    }

    /// The action for `row` of block `blockNo` of `queryNo`, the latest delivered query. Pass the
    /// `blockNo` of the block the row was read from.
    public func activate(queryNo: UInt64, blockNo: UInt64, row: UInt32, pick: Pick = .primary) throws(FlashError)
        -> FlashAction
    {
        var action = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try check { flash_activate(handle, queryNo, blockNo, row, pick.rawValue, &action, $0) }
        return try FlashAction(taking: action)
    }

    /// Tells the core that the panel left `scope` so any plugin holding an on-demand list for that
    /// scope releases it and cancels any running load.
    public func scopeLeft(_ scope: SearchScope) throws(FlashError) {
        try check { flash_scope_left(handle, scope.rawValue, $0) }
    }
}

extension FlashAction {
    /// A `SEARCH_LIST` argument as the list and the text.
    static func searchList(arg: String) -> FlashAction {
        let (list, text) = nameAndText(arg)
        return .searchList(list: list, text: text)
    }

    /// An `OPEN_PLUGIN` argument as the plugin id and the text.
    static func openPlugin(arg: String) -> FlashAction {
        let (plugin, text) = nameAndText(arg)
        return .openPlugin(plugin: plugin, text: text)
    }

    /// A list name or a plugin id never holds an LF, so the first one splits it from the text, and
    /// the text keeps any later ones.
    private static func nameAndText(_ arg: String) -> (String, String) {
        let parts = arg.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
        return (String(parts.first ?? ""), parts.count > 1 ? String(parts[1]) : "")
    }

    /// Copies a native action and frees its argument at once: the app owns it.
    init(taking action: CFlash.FlashAction) throws(FlashError) {
        let arg = string(action.arg)
        flash_string_free(action.arg)
        try self.init(kind: action.kind, arg: arg)
    }

    /// Copies a borrowed native action (a `PLUGIN_ACTION` event's) without freeing its argument.
    init(copying action: CFlash.FlashAction) throws(FlashError) {
        try self.init(kind: action.kind, arg: string(action.arg))
    }

    private init(kind: UInt32, arg: String) throws(FlashError) {
        switch kind {
        case FLASH_ACTION_KIND_NONE.rawValue: self = .none
        case FLASH_ACTION_KIND_OPEN_APP.rawValue: self = .openApp(arg)
        case FLASH_ACTION_KIND_OPEN_FILE.rawValue: self = .openFile(arg)
        case FLASH_ACTION_KIND_OPEN_URL.rawValue: self = .openURL(arg)
        case FLASH_ACTION_KIND_COPY_TEXT.rawValue: self = .copyText(arg)
        case FLASH_ACTION_KIND_PASTE_TEXT.rawValue: self = .pasteText(arg)
        case FLASH_ACTION_KIND_SYSTEM.rawValue: self = .system(arg)
        case FLASH_ACTION_KIND_SHOW_LIST.rawValue: self = .showList(arg)
        case FLASH_ACTION_KIND_PASTE_CLIP.rawValue: self = .pasteClip(arg)
        case FLASH_ACTION_KIND_PASTE_CALC_RESULT.rawValue: self = .pasteCalcResult(arg)
        case FLASH_ACTION_KIND_REVEAL_FILE.rawValue: self = .revealFile(arg)
        case FLASH_ACTION_KIND_FLASH_COMMAND.rawValue: self = .flashCommand(arg)
        case FLASH_ACTION_KIND_COPY_CLIP.rawValue: self = .copyClip(arg)
        case FLASH_ACTION_KIND_SEARCH_LIST.rawValue: self = Self.searchList(arg: arg)
        case FLASH_ACTION_KIND_OPEN_PLUGIN.rawValue: self = Self.openPlugin(arg: arg)
        case FLASH_ACTION_KIND_SET_QUERY.rawValue: self = .setQuery(arg)
        case FLASH_ACTION_KIND_PENDING.rawValue: self = .pending
        case FLASH_ACTION_KIND_SHOW_MESSAGE.rawValue: self = .showMessage(arg)
        case FLASH_ACTION_KIND_COPY_IMAGE.rawValue:
            let (kind, path) = Self.nameAndText(arg)
            self = .copyImage(kind: kind, path: path)
        case FLASH_ACTION_KIND_COPY_FILE.rawValue: self = .copyFile(arg)
        case FLASH_ACTION_KIND_PASTE_CLIP_PLAIN.rawValue: self = .pasteClipPlain(arg)
        case FLASH_ACTION_KIND_RUN_PROGRAM.rawValue: self = .runProgram(arg)
        case FLASH_ACTION_KIND_QUIT_PROCESS.rawValue: self = .quitProcess(arg)
        case FLASH_ACTION_KIND_FORCE_QUIT_PROCESS.rawValue: self = .forceQuitProcess(arg)
        case FLASH_ACTION_KIND_SET_AUDIO_DEVICE.rawValue:
            let (direction, uid) = Self.nameAndText(arg)
            self = .setAudioDevice(direction: direction, uid: uid)
        case FLASH_ACTION_KIND_TIMERS_CHANGED.rawValue: self = .timersChanged
        case FLASH_ACTION_KIND_WINDOW.rawValue: self = .window(arg)
        case FLASH_ACTION_KIND_WINDOW_LAYOUT.rawValue: self = .windowLayout(arg)
        case FLASH_ACTION_KIND_COPY_CONCEALED.rawValue: self = .copyConcealed(arg)
        case FLASH_ACTION_KIND_PICK_COLOR.rawValue: self = .pickColor
        case FLASH_ACTION_KIND_PASTE_RESULT.rawValue: self = .pasteResult(arg)
        case FLASH_ACTION_KIND_FOCUS_WINDOW.rawValue: self = .focusWindow(arg)
        case FLASH_ACTION_KIND_PASTE_SNIPPET.rawValue: self = .pasteSnippet(arg)
        case FLASH_ACTION_KIND_COPY_SNIPPET.rawValue: self = .copySnippet(arg)
        case FLASH_ACTION_KIND_PRESS_MENU_ITEM.rawValue: self = .pressMenuItem(arg)
        case FLASH_ACTION_KIND_SHOW_DEFINITION.rawValue: self = .showDefinition(arg)
        case FLASH_ACTION_KIND_OPEN_IN_APP.rawValue:
            let parts = arg.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
            let mode = parts.first.flatMap(OpenInAppMode.init(rawValue:)) ?? .documents
            let app = parts.count > 1 ? parts[1] : ""
            let paths = parts.count > 2 ? Array(parts[2...]) : []
            self = .openInApp(mode: mode, app: app, paths: paths)
        case FLASH_ACTION_KIND_RUN_WITH_OUTPUT.rawValue:
            let (runKey, command) = Self.nameAndText(arg)
            self = .runWithOutput(runKey: runKey, command: command)
        case FLASH_ACTION_KIND_OPEN_TERMINAL.rawValue:
            let parts = arg.split(separator: "\n", maxSplits: 4, omittingEmptySubsequences: false)
            self = .openTerminal(
                terminalID: parts.count > 0 ? String(parts[0]) : "",
                kind: parts.count > 1 ? String(parts[1]) : "",
                folder: parts.count > 2 ? String(parts[2]) : "",
                profile: parts.count > 3 ? String(parts[3]) : "",
                command: parts.count > 4 ? String(parts[4]) : ""
            )
        case FLASH_ACTION_KIND_COPY_SECRET.rawValue: self = .copySecret(arg)
        case FLASH_ACTION_KIND_ASK_MASTER_PASSWORD.rawValue: self = .askMasterPassword(arg)
        case FLASH_ACTION_KIND_OPEN_WITH.rawValue:
            let (app, target) = Self.nameAndText(arg)
            self = .openWith(app: app, target: target)
        case FLASH_ACTION_KIND_OPEN_QUICKLINK.rawValue:
            let (idStr, inlineArg) = Self.nameAndText(arg)
            let isAlt = idStr.hasSuffix(":alt")
            let rawId = isAlt ? String(idStr.dropLast(4)) : idStr
            guard let id = Int64(rawId) else {
                throw FlashError(kind: .internal, message: "invalid quicklink id in OPEN_QUICKLINK")
            }
            self = .openQuicklink(id: id, inlineArg: inlineArg, alternate: isAlt)
        case FLASH_ACTION_KIND_PASTE_CLIP_AS.rawValue:
            let (id, format) = Self.nameAndText(arg)
            self = .pasteClipAs(id: id, format: format)
        case FLASH_ACTION_KIND_PASTE_CLIP_UNRECORDED.rawValue:
            self = .pasteClipUnrecorded(arg)
        case FLASH_ACTION_KIND_SHOW_QR_CODE.rawValue:
            self = .showQrCode(arg)
        case FLASH_ACTION_KIND_SET_BLUETOOTH_CONNECTION.rawValue:
            let (op, address) = Self.nameAndText(arg)
            self = .setBluetoothConnection(op: op, address: address)
        case FLASH_ACTION_KIND_JOIN_WIFI_NETWORK.rawValue:
            self = .joinWifiNetwork(arg)
        case FLASH_ACTION_KIND_ALLOW_WIFI_NAMES.rawValue:
            self = .allowWifiNames
        case FLASH_ACTION_KIND_OPEN_PLUGIN_SETTINGS.rawValue:
            self = .openPluginSettings(arg)
        case FLASH_ACTION_KIND_STORE_TASK.rawValue:
            self = .storeTask(arg)
        case FLASH_ACTION_KIND_OPEN_STORE_SOURCE.rawValue:
            self = .openStoreSource(arg)
        case FLASH_ACTION_KIND_PUBLISH_PLUGIN.rawValue:
            self = .publishPlugin
        case FLASH_ACTION_KIND_SHOW_PAGE.rawValue:
            let (plugin, pageStr) = Self.nameAndText(arg)
            self = .showPage(plugin: plugin, pageNo: UInt32(pageStr) ?? 0)
        case FLASH_ACTION_KIND_HIDE_PANEL.rawValue:
            self = .hidePanel
        case FLASH_ACTION_KIND_SAVE_FILE.rawValue:
            let (sourcePath, name) = Self.nameAndText(arg)
            self = .saveFile(sourcePath: sourcePath, name: name)
        case FLASH_ACTION_KIND_OPEN_APP_OBJECTS.rawValue:
            let (list, route) = Self.nameAndText(arg)
            self = .openAppObjects(list: list, route: route)
        case FLASH_ACTION_KIND_CREATE_PLUGIN.rawValue:
            let (template, name) = Self.nameAndText(arg)
            self = .createPlugin(template: template, name: name)
        case FLASH_ACTION_KIND_TOGGLE_PLAYBACK.rawValue:
            self = .togglePlayback(token: arg)
        case FLASH_ACTION_KIND_OPEN_WEB_PANEL.rawValue:
            self = .openWebPanel(arg)
        case FLASH_ACTION_KIND_BROWSER_TAB.rawValue:
            self = .browserTab(arg)
        case FLASH_ACTION_KIND_PASTE_IMAGE.rawValue:
            let (kind, path) = Self.nameAndText(arg)
            self = .pasteImage(kind: kind, path: path)
        case FLASH_ACTION_KIND_LATEST_SCREENSHOT.rawValue:
            self = .latestScreenshot(arg)
        case FLASH_ACTION_KIND_CALENDAR_TASK.rawValue:
            self = .calendarTask(arg)
        case FLASH_ACTION_KIND_OPEN_CALENDAR_WINDOW.rawValue:
            self = .openCalendarWindow(arg)
        case FLASH_ACTION_KIND_COMPLETE_REMINDER.rawValue:
            self = .completeReminder(token: arg)
        case FLASH_ACTION_KIND_REOPEN_REMINDER.rawValue:
            self = .reopenReminder(token: arg)
        case FLASH_ACTION_KIND_ADD_REMINDER.rawValue:
            self = .addReminder(title: arg)
        case FLASH_ACTION_KIND_SHOW_APP_NOTE.rawValue:
            self = .showAppNote(token: arg)
        case FLASH_ACTION_KIND_CREATE_APP_NOTE.rawValue:
            self = .createAppNote(text: arg)
        case FLASH_ACTION_KIND_CLEAN_KEYBOARD.rawValue:
            self = .cleanKeyboard
        case FLASH_ACTION_KIND_OPEN_FLASH_NOTES_WINDOW.rawValue:
            self = .openFlashNotesWindow(arg)
        case FLASH_ACTION_KIND_QUICK_ADD_FLASH_TASK.rawValue:
            self = .quickAddFlashTask(taskID: arg)
        default: throw FlashError(kind: .internal, message: "unknown action kind \(kind)")
        }
    }
}

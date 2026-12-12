import AppKit
import FlashCore
import UniformTypeIdentifiers

/// Where an action came from: the panel shows its own failures again; a command hotkey's go to
/// the menu and the next show.
public enum ActionOrigin: Equatable, Sendable {
    case panel
    case hotkey
}

/// What a failed action belongs to, so the next success of the same kind clears its line.
public enum ActionFailureKind: Equatable, Sendable {
    case system
    case paste
    case link
    case hotkey
    case pins
    /// Opening a file or folder.
    case file
    /// App-object scope reads and actions (Finder Selection, Show Info).
    case appObject
    /// An application row action (Quit, Force Quit, Hide, Restart, Package Contents).
    case app
    /// A core-managed program run (such as an Apple Shortcut).
    case program
    /// Window management placement or layout apply.
    case window
    /// Not a failure: the count after Reload Apps, shown until the panel next hides.
    case reload
    /// Ending a process.
    case process
    /// Switching an audio device.
    case audio
    /// Timers, pomodoro, or keep awake.
    case timers
    /// Opening a project in its editor.
    case project
    /// Password-manager secret fetch failure.
    case password
    /// Connecting or disconnecting a Bluetooth device.
    case bluetooth
    /// Turning Wi-Fi on/off or joining a network.
    case wifi
    /// macOS refused an Apple event because Automation permission is denied.
    case automationDenied
    /// Completing, reopening, or creating a macOS Reminder.
    case reminders
    /// Opening or creating an Apple Note.
    case appNotes
}

/// Performs a `FlashAction` after the panel hid. The one place every kind is routed, so the
/// panel, the ⌘K list and the per-command hotkeys behave the same.
@MainActor
public final class ActionExecutor {
    private let performer: ActionPerformer
    private let runner: SystemCommandRunner
    private let paster: Paster
    private let pasteboard: PasteboardAccess
    private let log: LogSink

    /// Known sub-list names shared by the launcher, executor and hotkeys.
    public static let knownListNames: Set<String> = [
        "clipboard", "files", "processes", "audio_output", "audio_input", "timers", "open_windows", "menu_items",
        "packages", "onepassword", "bitwarden", "snippets", "quicklinks",
        "monitor", "ip_addresses", "bluetooth", "wifi", "now_playing",
        "browser-history", "bookmarks", "browser-tabs", "web-history", "screenshots", "contacts", "calendar",
        "reminders", "reminder_add", "app_notes", "app_note_create", "downloads", "recent_files",
        "folder_browse", "large_files", "git_repos", "ssh_hosts", "dev_tester",
        "file_buffer", "batch_rename", "docker", "paste_stack",
        "shortcut_cheatsheet", "otp", "image_tools", "disk_cache", "file_hash", "folder_rules", "lan_drop",
        "hosts_profiles", "env_manager", "duplicate_finder", "desktop_tidy",
        "startup_services", "archive_inspector", "app_leftovers", "cert_inspector",
        "folder_templates", "password_audit", "dir_compare", "gitignore_gen",
        "markdown_tools", "subnet_calc", "env_diff", "http_inspector",
    ]

    /// Flash's own commands (`settings`, `whats_new`, `quit`, `reload_apps`).
    public var onFlashCommand: (@MainActor (String) -> Void)?
    /// Where the last Flash command came from, read by commands that act differently on a hotkey.
    public private(set) var lastFlashCommandOrigin: ActionOrigin?
    /// `SHOW_LIST`: the panel switches scope instead of hiding.
    public var onShowList: (@MainActor (String, ActionOrigin) -> Void)?
    public var onOpenAppObjects: (@MainActor (String, String, ActionOrigin) -> Void)?
    /// `TOGGLE_PLAYBACK`: toggle play/pause on the player identified by its token; hides panel first.
    public var onTogglePlayback: (@MainActor (String) -> Void)?
    public var onBrowserTab: (@MainActor (String, ActionOrigin) -> Void)?
    public var onOpenWebPanel: (@MainActor (String, String, ActionOrigin) -> Void)?
    /// `LATEST_SCREENSHOT`: reads screenshots off-main, resolves latest via core, runs action.
    public var onLatestScreenshot: (@MainActor (String, ActionOrigin) -> Void)?
    /// `CALENDAR_TASK`: core queued a calendar task (`"refresh"`). Panel stays open.
    public var onCalendarTask: (@MainActor (String, ActionOrigin) -> Void)?
    /// `OPEN_CALENDAR_WINDOW`: open the native Calendar day/week window, optionally focusing an event item key.
    public var onOpenCalendarWindow: (@MainActor (String) -> Void)?
    /// `COMPLETE_REMINDER`: marks the reminder identified by token complete; keeps panel open.
    public var onCompleteReminder: (@MainActor (String) -> Void)?
    /// `REOPEN_REMINDER`: reopens the session-completed reminder identified by token; keeps panel open.
    public var onReopenReminder: (@MainActor (String) -> Void)?
    /// `ADD_REMINDER`: creates a new reminder in the default list after panel hides.
    public var onAddReminder: (@MainActor (String, ActionOrigin) -> Void)?
    /// `SHOW_APP_NOTE`: reveals an Apple Note by token after panel hides.
    public var onShowAppNote: (@MainActor (String) -> Void)?
    /// `CREATE_APP_NOTE`: creates an Apple Note in the default folder after panel hides.
    public var onCreateAppNote: (@MainActor (String, ActionOrigin) -> Void)?
    /// Returns true when reading a screenshot `path` is refused due to Full Disk Access protection.
    public var isPathBlocked: (@Sendable (String) -> Bool)?
    /// `FOCUS_WINDOW`: bring the listed window with this token to the front.
    public var onFocusWindow: (@MainActor (String) -> Void)?
    /// `PRESS_MENU_ITEM`: press the listed menu bar item with this token.
    public var onPressMenuItem: (@MainActor (String) -> Void)?
    /// `OPEN_TERMINAL`: open the resolved terminal app with the core's structured fields.
    public var onOpenTerminal:
        (
            @MainActor (
                _ terminalID: String, _ kind: String, _ folder: String, _ profile: String, _ command: String,
                _ origin: ActionOrigin
            ) -> Void
        )?
    /// Called when a core-managed program run finishes; returns true if the handler consumed it.
    public var onProgramFinished: (@MainActor (_ itemKey: String, _ done: ProgramDone, _ origin: ActionOrigin) -> Bool)?
    /// Intercepts `capture:*` runs (hide panel, next-turn launch, preflight).
    public var onRunCapture: (@MainActor (_ itemKey: String, _ origin: ActionOrigin) -> Void)?
    /// Called when a `capture:*` program run finishes; returns true if the handler consumed it.
    public var onCaptureFinished: (@MainActor (_ itemKey: String, _ done: ProgramDone, _ origin: ActionOrigin) -> Bool)?
    /// `QUIT_PROCESS` / `FORCE_QUIT_PROCESS`: end the process identified by `arg`.
    public var onEndProcess:
        (@MainActor (_ identity: String, _ name: String, _ force: Bool, _ origin: ActionOrigin) -> Void)?
    /// `SET_AUDIO_DEVICE`: switch default output or input device.
    public var onSetAudioDevice:
        (@MainActor (_ direction: String, _ uid: String, _ name: String, _ origin: ActionOrigin) -> Void)?
    /// `SET_BLUETOOTH_CONNECTION`: connect or disconnect a paired Bluetooth device.
    public var onSetBluetoothConnection:
        (@MainActor (_ connect: Bool, _ address: String, _ name: String, _ origin: ActionOrigin) -> Void)?
    /// `JOIN_WIFI_NETWORK`: join a Wi-Fi network by SSID.
    public var onJoinWifiNetwork: (@MainActor (_ ssid: String, _ origin: ActionOrigin) -> Void)?
    /// `ALLOW_WIFI_NAMES`: request Location authorization for Wi-Fi SSIDs.
    public var onAllowWifiNames: (@MainActor (_ origin: ActionOrigin) -> Void)?
    /// `OPEN_PLUGIN_SETTINGS`: hide the panel and open Settings > Plugins for the plugin id.
    public var onOpenPluginSettings: (@MainActor (_ pluginId: String) -> Void)?
    /// `OPEN_FLASH_NOTES_WINDOW`: open or focus the floating Markdown Notes & Tasks window.
    public var onOpenFlashNotesWindow: (@MainActor (_ target: String) -> Void)?
    public var onCreatePlugin: (@MainActor (_ template: String, _ name: String) -> Void)?
    /// `TIMERS_CHANGED`: reconcile notifications, keep awake, status item and wake.
    public var onTimersChanged: (@MainActor (ActionOrigin) -> Void)?
    /// `OPEN_PLUGIN`: a hotkey or entry row opens the plugin's scope with its optional text.
    public var onOpenPlugin: (@MainActor (String, String) -> Void)?
    /// `WINDOW`: place the front window with the built-in or custom command id.
    public var onWindowCommand: (@MainActor (String, ActionOrigin) -> Void)?
    /// `WINDOW_LAYOUT`: apply the saved layout with this database id.
    public var onWindowLayout: (@MainActor (Int64, ActionOrigin) -> Void)?
    /// `PICK_COLOR`: open the system colour sampler after hiding the panel.
    public var onPickColor: (@MainActor () -> Void)?
    /// `OPEN_QUICKLINK`: renders a quicklink with OS facts and opens its target (and optional app).
    public var onOpenQuicklink:
        (@MainActor (_ id: Int64, _ inlineArg: String, _ alternate: Bool, _ origin: ActionOrigin) -> Void)?
    /// `SHOW_QR_CODE`: opens the QR code view for `text`.
    public var onShowQrCode: (@MainActor (_ text: String) -> Void)?
    /// `COPY_CONCEALED`: arm auto-clear for the concealed write's `changeCount`.
    public var onConcealedCopy: (@MainActor (Int) -> Void)?
    /// `PASTE_SNIPPET` / `COPY_SNIPPET`: renders a snippet template off main with OS facts.
    public var renderSnippet:
        (
            @MainActor (
                _ template: String, _ done: @escaping @MainActor @Sendable (Result<RenderedSnippet, FlashError>) -> Void
            ) -> Void
        )?
    /// Posts Left Arrow steps after a pasted template snippet to place the caret.
    public var stepCaretLeft: (@MainActor (Int) -> Void)?
    /// An app opened (nil) or failed to open (the error).
    public var onOpenResult: (@MainActor (_ path: String, _ error: (any Error)?) -> Void)?
    /// A failure line to show (non-nil), or a success that clears the line of its kind (nil).
    public var onStatus: (@MainActor (_ text: String?, _ kind: ActionFailureKind, _ origin: ActionOrigin) -> Void)?
    /// Called on main when a `.system(name)` command finishes.
    public var onSystemCommandCompleted: (@MainActor (_ name: String, _ failure: String?) -> Void)?
    /// macOS refused an Apple event command for the named target id and system command name.
    public var onAutomationDenied: (@MainActor (_ targetID: String, _ commandName: String) -> Void)?
    /// Reads a clip by its id for a paste or copy; nil when the core no longer has it.
    public var loadClip: (@MainActor (String) -> ClipPayload?)?
    /// The blocked-list test: a path there is never opened or statted.
    public var isBlockedPath: @MainActor (String) -> Bool = { _ in false }
    /// Where the index's roots are, so a missing disk can be told from a missing file.
    public var fileRoots: @MainActor () -> [String] = { [] }
    /// A file that failed to open is gone: the feed removes it from the index at once.
    public var onFileGone: (@MainActor (String) -> Void)?
    public var diskStat: DiskStat = SystemDiskStat()
    /// Starts a core-managed program run for an item key and returns its run id.
    public var runProgram: (@MainActor (String) throws(FlashError) -> UInt64)?
    /// When set, `.runProgram` records the plugin prefix instead of starting the program.
    public var onRecordProgram: (@MainActor (String) -> Bool)?
    /// Handles `image_tools:<json>` local image resize/compress/convert/remove-bg jobs.
    public var onRunImageTool: (@MainActor (String, ActionOrigin) -> Void)?
    /// Fetches a password-manager secret for a decimal request id and returns its run id.
    public var fetchSecret: (@MainActor (String) throws(FlashError) -> UInt64)?
    /// Delivers a fetched secret buffer to the concealed clipboard and wipes it.
    public var onSecretCopied: (@MainActor (SecretBuffer, SecretKind, UInt32) -> Void)?
    /// Enters the Bitwarden master-password unlock state inside the launcher.
    public var onAskMasterPassword: (@MainActor (String) -> Void)?
    /// Activates the Clean Keyboard lock overlay after the launcher panel hides.
    public var onCleanKeyboard: (@MainActor (ActionOrigin) -> Void)?
    private var programRuns: [UInt64: (origin: ActionOrigin, itemKey: String)] = [:]
    private var secretOrigins: [UInt64: ActionOrigin] = [:]

    /// The permission sheet answers a missing grant itself, so the panel is not shown again with
    /// the line on top of it.
    public var sheetHandlesMissingAccess = false

    public static let clipGoneText = "That clip's file is gone"

    public init(
        performer: ActionPerformer, runner: SystemCommandRunner, paster: Paster, pasteboard: PasteboardAccess,
        log: LogSink
    ) {
        self.performer = performer
        self.runner = runner
        self.paster = paster
        self.pasteboard = pasteboard
        self.log = log
    }

    /// Runs `action`. `row` is the row it came from, if any.
    public func perform(_ action: FlashAction, row: ResultRow?, origin: ActionOrigin) {
        switch action {
        case .none:
            break
        case .openApp(let path):
            performer.openApplication(at: path) { [weak self] error in
                guard let self else { return }
                if let error {
                    self.log.write(.error, "opening an app failed: \(type(of: error))")
                }
                self.onOpenResult?(path, error)
            }
        case .openFile(let path):
            openFile(path, origin: origin)
        case .revealFile(let path):
            performer.reveal([URL(filePath: path)])
        case .openURL(let text):
            guard let url = URL(string: text), performer.open(url) else {
                onStatus?("That link could not be opened", .link, origin)
                return
            }
            onStatus?(nil, .link, origin)
        case .copyText(let text):
            pasteboard.copy(text)
        case .copyConcealed(let text):
            let count = pasteboard.copyConcealed(text)
            onConcealedCopy?(count)
            log.write(.info, "devtools copy kind=concealed")
        case FlashAction.pickColor:
            onPickColor?()
        case .copyFile(let path):
            pasteboard.copyFile(path)
        case .copyImage(let kind, let path):
            copyImage(kind: kind, path: path, origin: origin)
        case .pasteText(let text), .pasteCalcResult(let text), .pasteResult(let text):
            paste(text, origin: origin)
        case .system(let name):
            runner.run(name) { [weak self] outcome in
                switch outcome {
                case .succeeded:
                    self?.onStatus?(nil, .system, origin)
                case .failed(let text):
                    self?.onStatus?(text, .system, origin)
                case .denied(let text, let target):
                    self?.onStatus?(text, .automationDenied, origin)
                    self?.onAutomationDenied?(target, name)
                }
                self?.onSystemCommandCompleted?(name, outcome.failureText)
            }
        case .showList(let name):
            onShowList?(name, origin)
        case .searchList:
            // Only rows in the panel carry it, and the launcher opens the list itself; a hotkey
            // never names a fallback row.
            log.write(.info, "a list search reached the executor")
        case .openPlugin(let id, let text):
            onOpenPlugin?(id, text)
        case .setQuery, .pending, .showMessage:
            // Handled directly by the launcher while the panel stays open.
            log.write(.info, "a plugin action reached the executor")
        case .flashCommand(let name):
            lastFlashCommandOrigin = origin
            onFlashCommand?(name)
        case .window(let id):
            onWindowCommand?(id, origin)
        case .windowLayout(let rawID):
            if let id = Int64(rawID) {
                onWindowLayout?(id, origin)
            }
        case .pasteClip(let id):
            guard let clip = loadClip?(id) else {
                onStatus?(Self.clipGoneText, .paste, origin)
                return
            }
            // One main run-loop turn after the hide, as for a text paste.
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.report(self.paster.pasteClip(clip), origin: origin)
            }
        case .pasteClipPlain(let id):
            guard var clip = loadClip?(id) else {
                onStatus?(Self.clipGoneText, .paste, origin)
                return
            }
            clip.htmlPath = nil
            clip.rtfPath = nil
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.report(self.paster.pasteClip(clip), origin: origin)
            }
        case .copyClip(let id):
            // A copy never needs the permission: no key is posted.
            guard let clip = loadClip?(id) else {
                onStatus?(Self.clipGoneText, .paste, origin)
                return
            }
            report(paster.copyClip(clip), origin: origin)
        case .runProgram(let itemKey):
            performProgram(itemKey, origin: origin)
        case .quitProcess(let identity):
            onEndProcess?(identity, row?.title ?? "Process", false, origin)
        case .forceQuitProcess(let identity):
            onEndProcess?(identity, row?.title ?? "Process", true, origin)
        case .setAudioDevice(let direction, let uid):
            onSetAudioDevice?(direction, uid, row?.title ?? "Device", origin)
        case .timersChanged:
            onTimersChanged?(origin)
        case .focusWindow(let token):
            onFocusWindow?(token)
        case .pasteSnippet(let template):
            renderSnippetTemplate(template, copyOnly: false, origin: origin)
        case .copySnippet(let template):
            renderSnippetTemplate(template, copyOnly: true, origin: origin)
        case .pressMenuItem(let token):
            onPressMenuItem?(token)
        case .showDefinition:
            break
        case .openInApp(let mode, let app, let paths):
            let appURL = URL(filePath: app, directoryHint: .isDirectory)
            let urls = paths.map { URL(filePath: $0) }
            performer.open(urls, inApplicationAt: appURL, mode: mode) { [weak self] error in
                guard let self else { return }
                if let error {
                    let nsError = error as NSError
                    self.log.write(.error, "opening a project failed: code=\(nsError.code)")
                    self.onStatus?("That project could not be opened", .project, origin)
                } else {
                    self.onStatus?(nil, .project, origin)
                }
            }
        case .runWithOutput:
            // Handled directly by the launcher while the panel stays open.
            log.write(.info, "a shell output action reached the executor")
        case .openTerminal(let id, let kind, let folder, let profile, let command):
            onOpenTerminal?(id, kind, folder, profile, command, origin)
        case .copySecret(let arg):
            performCopySecret(arg, origin: origin)
        case .askMasterPassword(let provider):
            onAskMasterPassword?(provider)
        case .openWith(let app, let target):
            let targetURL: URL? =
                target.hasPrefix("/")
                ? URL(filePath: target)
                : URL(string: target)
            guard let targetURL else {
                onStatus?("That link could not be opened", .link, origin)
                return
            }
            let appURL = URL(filePath: app, directoryHint: .isDirectory)
            performer.open([targetURL], inApplicationAt: appURL, mode: .documents) { [weak self] error in
                guard let self else { return }
                if let error {
                    let nsError = error as NSError
                    self.log.write(.error, "open with failed: code=\(nsError.code)")
                    self.onStatus?("That link could not be opened", .link, origin)
                } else {
                    self.onStatus?(nil, .link, origin)
                }
            }
        case .openQuicklink(let id, let inlineArg, let alternate):
            onOpenQuicklink?(id, inlineArg, alternate, origin)
        case .pasteClipAs(let id, let format):
            guard let clip = loadClip?(id) else {
                onStatus?(Self.clipGoneText, .paste, origin)
                return
            }
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.report(self.paster.pasteClipAs(clip, format: format), origin: origin)
            }
        case .pasteClipUnrecorded(let id):
            guard let clip = loadClip?(id) else {
                onStatus?(Self.clipGoneText, .paste, origin)
                return
            }
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.report(self.paster.pasteClipUnrecorded(clip), origin: origin)
            }
        case .showQrCode(let text):
            onShowQrCode?(text)
        case .setBluetoothConnection(let op, let address):
            onSetBluetoothConnection?(op == "connect", address, row?.title ?? address, origin)
        case .joinWifiNetwork(let ssid):
            onJoinWifiNetwork?(ssid, origin)
        case .allowWifiNames:
            onAllowWifiNames?(origin)
        case .openPluginSettings(let pluginId):
            onOpenPluginSettings?(pluginId)
        case .storeTask, .openStoreSource, .publishPlugin:
            break
        case .showPage, .hidePanel:
            break
        case .saveFile(let sourcePath, let name):
            PluginFileSaver.save(
                sourcePath: sourcePath,
                suggestedName: name,
                window: NSApp.keyWindow,
                saveToDirectory: PluginFileSaver.saveToOverride()
            ) {
                [weak self] ok in
                if !ok {
                    self?.onStatus?("Could not save the file.", .file, origin)
                }
            }
        case .openAppObjects(let list, let route):
            onOpenAppObjects?(list, route, origin)
        case .createPlugin(let template, let name):
            onCreatePlugin?(template, name)
        case .togglePlayback(let token):
            onTogglePlayback?(token)
        case .openWebPanel(let url):
            onOpenWebPanel?(url, row?.title ?? "", origin)
        case .browserTab(let arg):
            onBrowserTab?(arg, origin)
        case .pasteImage(let kind, let path):
            loadImageData(kind: kind, path: path, origin: origin) { [weak self] data, typeIdentifier in
                guard let self else { return }
                let outcome = self.paster.pasteImage(data, typeIdentifier: typeIdentifier)
                self.report(outcome, origin: origin)
            }
        case .latestScreenshot(let arg):
            onLatestScreenshot?(arg, origin)
        case .calendarTask(let task):
            onCalendarTask?(task, origin)
        case .openCalendarWindow(let eventKey):
            onOpenCalendarWindow?(eventKey)
        case .completeReminder(let token):
            onCompleteReminder?(token)
        case .reopenReminder(let token):
            onReopenReminder?(token)
        case .addReminder(let title):
            onAddReminder?(title, origin)
        case .showAppNote(let token):
            onShowAppNote?(token)
        case .createAppNote(let text):
            onCreateAppNote?(text, origin)
        case .cleanKeyboard:
            onCleanKeyboard?(origin)
        case .openFlashNotesWindow(let target):
            onOpenFlashNotesWindow?(target)
        case .quickAddFlashTask:
            break
        }
    }

    private func renderSnippetTemplate(_ template: String, copyOnly: Bool, origin: ActionOrigin) {
        guard let renderSnippet else {
            onStatus?("Snippet could not be rendered", .paste, origin)
            return
        }
        renderSnippet(template) { [weak self] result in
            guard let self else { return }
            switch result {
            case .failure(let error):
                self.log.write(.info, "snippet render failed: \(error.kind)")
                self.onStatus?("Snippet could not be rendered (\(error.kind))", .paste, origin)
            case .success(let rendered):
                if copyOnly {
                    self.pasteboard.copy(rendered.text)
                    self.onStatus?(nil, .paste, origin)
                } else {
                    let steps = KeyInjector.caretStepCount(in: rendered.text, from: rendered.cursorAt)
                    self.paste(rendered.text, origin: origin, caretSteps: steps)
                }
            }
        }
    }

    /// Registers a `runProgram` handle started by a specialized coordinator such as capture.
    public func trackProgramRun(id runID: UInt64, itemKey: String, origin: ActionOrigin) {
        if runID > 0 {
            programRuns[runID] = (origin, itemKey)
        }
    }

    /// Routes a `PROGRAM_DONE` event to the status line of the run's original origin.
    public func handleProgramDone(_ done: ProgramDone) {
        guard let info = programRuns.removeValue(forKey: done.runID) else { return }
        if onCaptureFinished?(info.itemKey, done, info.origin) == true {
            return
        }
        if onProgramFinished?(info.itemKey, done, info.origin) == true {
            return
        }
        let origin = info.origin
        let isCapture = info.itemKey.hasPrefix("capture:")
        if !done.message.isEmpty {
            onStatus?(done.message, .program, origin)
            return
        }
        switch done.outcome {
        case .exited:
            let message = (isCapture || done.exitCode == 0) ? nil : "That shortcut failed"
            onStatus?(message, .program, origin)
        case .signalled:
            onStatus?(isCapture ? CaptureRunCoordinator.failedToolMessage : "That shortcut failed", .program, origin)
        case .timedOut:
            onStatus?(
                isCapture ? CaptureRunCoordinator.failedToolMessage : "That shortcut was stopped after 10 minutes",
                .program, origin)
        case .notStarted:
            onStatus?(
                isCapture ? CaptureRunCoordinator.failedToolMessage : "Shortcuts could not be started", .program, origin
            )
        case .busy:
            onStatus?(CaptureRunCoordinator.busyMessage, .program, origin)
        case .alreadyRunning:
            onStatus?(
                isCapture ? CaptureRunCoordinator.alreadyRunningMessage : "That shortcut is still running", .program,
                origin)
        case .cancelled:
            break
        case .outputCapped:
            onStatus?(isCapture ? CaptureRunCoordinator.failedToolMessage : "Output limit reached", .program, origin)
        }
    }

    /// Routes a `SECRET_READY` event to the concealed clipboard or the status line of its origin.
    public func handleSecretReady(_ ready: SecretReady) {
        guard let origin = secretOrigins.removeValue(forKey: ready.runID) else {
            ready.secret.wipe()
            return
        }
        switch ready.outcome {
        case .copied:
            onSecretCopied?(ready.secret, ready.kind, ready.clearAfterMs)
            onStatus?(nil, .password, origin)
        case .failed:
            ready.secret.wipe()
            let kindLabel = ready.kind == .password ? "password" : "code"
            log.write(.info, "secret copy kind=\(kindLabel) outcome=failed")
            let text = ready.message.isEmpty ? "Could not copy the secret" : ready.message
            onStatus?(text, .password, origin)
        }
    }

    private func performCopySecret(_ arg: String, origin: ActionOrigin) {
        guard let fetchSecret else { return }
        do throws(FlashError) {
            let runID = try fetchSecret(arg)
            if runID > 0 {
                secretOrigins[runID] = origin
            }
        } catch {
            log.write(.error, "secret fetch failed to start: \(error.kind)")
            onStatus?("Could not start secret fetch", .password, origin)
        }
    }

    private func performProgram(_ itemKey: String, origin: ActionOrigin) {
        let isCapture = itemKey.hasPrefix("capture:")
        if isCapture, let onRunCapture {
            onRunCapture(itemKey, origin)
            return
        }
        if let onRecordProgram {
            let prefix = itemKey.split(separator: ":", maxSplits: 1).first.map(String.init) ?? "program"
            if onRecordProgram(prefix) {
                return
            }
        }
        if itemKey.hasPrefix(ImageToolJob.programPrefix), let onRunImageTool {
            onRunImageTool(itemKey, origin)
            return
        }
        guard let runProgram else { return }
        do throws(FlashError) {
            let runID = try runProgram(itemKey)
            if runID > 0 {
                programRuns[runID] = (origin, itemKey)
            }
        } catch {
            log.write(.error, "program run failed to start: \(error.kind)")
            onStatus?(
                isCapture ? CaptureRunCoordinator.failedToolMessage : "Shortcuts could not be started", .program, origin
            )
        }
    }

    private func paste(_ text: String, origin: ActionOrigin, caretSteps: Int = 0) {
        // One main run-loop turn after the hide, so the previous app's window is key again before
        // ⌘V arrives.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            let outcome = self.paster.paste(text, restore: true) { [weak self] in
                if caretSteps > 0 {
                    self?.stepCaretLeft?(caretSteps)
                }
            }
            self.report(outcome, origin: origin)
        }
    }

    // A blocked path is answered before anything on disk is touched; a failed open is explained by
    // what is at the path now. Log lines name the kind only, never the path.
    private func openFile(_ path: String, origin: ActionOrigin) {
        if isBlockedPath(path) {
            onStatus?(FileActionText.blocked, .file, origin)
            return
        }
        if performer.open(URL(filePath: path)) {
            onStatus?(nil, .file, origin)
            return
        }
        if diskStat.lstat(path) == nil {
            let root = fileRoots().first { isAtOrBelow(path, $0) }
            if let root, diskStat.lstat(root) == nil {
                log.write(.info, "opening a file failed: disk")
                onStatus?(FileActionText.diskGone, .file, origin)
            } else {
                log.write(.info, "opening a file failed: missing")
                onStatus?(FileActionText.gone, .file, origin)
                onFileGone?(path)
            }
            return
        }
        log.write(.info, "opening a file failed: other")
        onStatus?(FileActionText.couldNotOpen, .file, origin)
    }

    private static let maxScreenshotBytes = 64 << 20

    private func copyImage(kind: String, path: String, origin: ActionOrigin) {
        loadImageData(kind: kind, path: path, origin: origin) { [weak self] data, typeIdentifier in
            guard let self else { return }
            self.pasteboard.copyImageData(data, typeIdentifier: typeIdentifier)
            self.onStatus?(nil, .file, origin)
        }
    }

    private func loadImageData(
        kind: String,
        path: String,
        origin: ActionOrigin,
        then complete: @escaping @MainActor (Data, String) -> Void
    ) {
        let targetType: String
        let needsPngConvert: Bool
        switch kind {
        case "png":
            targetType = UTType.png.identifier
            needsPngConvert = false
        case "gif":
            targetType = UTType.gif.identifier
            needsPngConvert = false
        case "jpeg":
            targetType = UTType.jpeg.identifier
            needsPngConvert = false
        case "tiff":
            targetType = UTType.tiff.identifier
            needsPngConvert = false
        case "heic":
            targetType = UTType.png.identifier
            needsPngConvert = true
        default:
            log.write(.info, "image action refused: unsupported image kind")
            return
        }
        if isBlockedPath(path) {
            onStatus?(ScreenshotReader.blockedMessage, .file, origin)
            return
        }
        let pathBlocked = isPathBlocked
        let stat = diskStat
        let maxBytes = Self.maxScreenshotBytes
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            if pathBlocked?(path) == true {
                Task { @MainActor in
                    self?.onStatus?(ScreenshotReader.blockedMessage, .file, origin)
                }
                return
            }
            let isDataless = withMaterializationOff { stat.lstat(path)?.isDataless == true }
            if isDataless {
                Task { @MainActor in
                    self?.onStatus?(FileActionText.notDownloaded, .file, origin)
                }
                return
            }
            let payload: Data? = withMaterializationOff {
                let url = URL(filePath: path)
                guard
                    let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey]),
                    values.isRegularFile == true,
                    let size = values.fileSize, size <= maxBytes,
                    let raw = try? Data(contentsOf: url), raw.count <= maxBytes
                else { return nil }
                return needsPngConvert ? ClipCapture.png(fromImageData: raw) : raw
            }
            Task { @MainActor in
                guard let self else { return }
                guard let payload else {
                    self.onStatus?(FileActionText.couldNotOpen, .file, origin)
                    return
                }
                complete(payload, targetType)
            }
        }
    }

    private func report(_ outcome: PasteOutcome, origin: ActionOrigin) {
        switch outcome {
        case .started: onStatus?(nil, .paste, origin)
        case .needsAccess:
            onStatus?(PostEventGate.missingText, .paste, sheetHandlesMissingAccess ? .hotkey : origin)
        case .fileGone:
            log.write(.error, "paste: the clip's file is gone")
            onStatus?(Self.clipGoneText, .paste, origin)
        }
    }
}

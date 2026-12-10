import Foundation

/// Timing-mode override for Contacts/Reminders access (`allowed`, `not_asked`, `denied`).
public enum PersonalAccessOverride: String, Equatable, Sendable {
    case allowed
    case notAsked = "not_asked"
    case denied
}

/// The hotkey registration option. Only the real-app tests' helper instance asks for `.none`, and only
/// with `--timing-file`, so a shipped Flash always registers exclusively.
public enum HotKeyOption: String, Sendable, Equatable {
    case exclusive
    case none
}

/// Where Flash keeps its data, log and caches, and the test-only switches.
public struct DataPaths: Sendable, Equatable {
    /// Launch switches used by probes and real-app tests; applied only when `--timing-file` is set.
    public struct TestSwitches: Sendable, Equatable {
        /// System commands are written to the timing log instead of run, so no test sleeps, locks or
        /// restarts the Mac.
        public var recordsSystemCommands = false
        /// The version whose release notes count as seen, for the release-notes test.
        public var lastSeenVersion: String?
        /// Release notes read from this file instead of the bundle, so the release-notes test always
        /// has notes to show; a build without its own changelog section carries only a placeholder.
        public var releaseNotesFile: URL?
        /// Logs the clipboard's access behaviour at start, without reading the clipboard.
        public var probesPasteboard = false
        /// The login-item switch uses a fake and never calls the system.
        public var usesFakeLoginItem = false
        /// Defaults and window frames stay in memory, so a test never writes the user's settings.
        public var usesMemorySettingsStore = false
        /// Neither the clipboard watcher nor the key watcher starts, for the idle comparison.
        public var areWatchersOff = false
        /// Both permission checks answer false whatever the system says, so the permission sheet can
        /// be tested on a Mac where Flash holds the grant; it never answers true.
        public var isAccessDenied = false
        /// Makes the listen-only tap once at start, writes the mask the system kept, and removes it.
        public var probesTap = false
        /// Shows the welcome window at this launch whatever was stored.
        public var showsWelcome = false
        /// Does the welcome window's one clipboard read at start and records the access behaviour
        /// for 30 s.
        public var probesPasteboardRead = false
        /// File search runs: the stream and the scans. A test launch has it off unless it asks with
        /// `--files on`, so no test instance ever walks the default roots (the home folder and
        /// /Applications). A normal launch always has it on.
        public var isFilesOn = true
        /// The Full Disk Access probe answers denied without making its calls, so no test run reads
        /// the probe's targets in the user's Library. There is no granted override: it would let a
        /// test walk a protected folder.
        public var isFullDiskAccessDenied = false
        /// The index runs at low priority whatever the power state.
        public var isPowerLow = false
        /// Records how FSEvents reports changes under this scratch folder, then quits.
        public var probeFSEvents: URL?
        /// Runs the Full Disk Access probe once for real and logs its outcome per target, then quits.
        public var probesFullDiskAccess = false
        /// Probes a cloud-evicted file (and optional folder) under the off policy, then watches its
        /// folder for 60 s and quits.
        public var probeCloudFile: URL?
        public var probeCloudFolder: URL?
        /// Shows this file in Quick Look over the launcher and records where the preview appears and
        /// who controls it, then quits.
        public var probeQuickLook: URL?
        /// Probes hide, unhide and quit/force-quit on this running pid only, then quits.
        public var probeAppActionsPID: pid_t?
        /// Uses `forceTerminate()` instead of `terminate()` during `--probe-app-actions`.
        public var probeForce = false
        /// Probes identity check, SIGTERM and deadline wait on `"<pid>.<start_us>"`, then quits.
        public var probeEndProcess: String?
        /// Installs this plugin folder at launch for real-app plugin tests.
        public var installPlugin: URL?
        public var storeFixture: String?
        public var storeFixtureRoot: String?
        /// Installs this sandboxed box plugin folder at launch for real-app plugin tests.
        public var installBoxPlugin: URL?
        /// Installs this script-command folder at launch for real-app tests.
        public var installScripts: URL?
        /// Sets `[plugins] node` to this absolute path at launch, so real-app tests never run the
        /// login-shell probe.
        public var pluginNode: String?
        /// Uses an in-memory secret store instead of the login keychain in tests.
        public var usesMemorySecretStore = false
        /// Opens the plugin review sheet for this folder at launch in timing mode.
        public var reviewPlugin: URL?
        /// Exercises the file-based login keychain add/read/update/delete cycle once and quits.
        public var probeKeychain = false
        /// Feeds a canned Apple Shortcuts list output file to the test hook in timing mode.
        public var appleShortcutsList: URL?
        /// Feeds canned stdout/stderr bytes to the shell fake runner in timing mode.
        public var shellFake: URL?
        /// Feeds canned Homebrew JSON payload to the packages fake runner in timing mode.
        public var packagesFake: URL?
        /// Overrides the 1Password CLI executable path in timing mode.
        public var onePasswordProgram: URL?
        /// Overrides the Bitwarden CLI executable path in timing mode.
        public var bitwardenProgram: URL?
        /// Replaces Bluetooth reader with deterministic fixture devices in timing mode.
        public var bluetoothFixture = false
        /// Replaces Wi-Fi reader with deterministic fixture networks in timing mode.
        public var wifiFixture = false
        /// Timing-mode selection probe (`ax` or `copy`).
        public var probeSelection: String?
        /// Forces one selection read route (`ax` or `copy`) in timing-mode real-app tests.
        public var selectionRoute: ForcedSelectionRoute?
        /// Two-line file (pid, window title) naming the only window moved under `--system-runner record`.
        public var windowTestTargetFile: URL?
        /// Overrides `<home>` for Projects and Obsidian readers in timing mode.
        public var integrationHome: URL?
        /// Extra app root scanned in timing mode so UI tests can inject fixture `.app` bundles.
        public var appRoot: URL?
        /// Timing-mode override for Automation consent reads and asks (`allowed`, `not_asked`, `denied`).
        public var automationOverride: AutomationOverride?
        /// Timing-mode override for the captured frontmost app bundle identifier.
        public var frontAppOverride: String?
        /// Timing-mode fixture file feeding app-object scopes without sending Apple events.
        public var appObjectsFixture: URL?
        /// Overrides web panel keep-alive milliseconds in timing mode (`--web-keep-ms <ms>`).
        public var webKeepMs: UInt32?
        /// Records URL opens (`open_url <scheme>`) without launching the OS browser/Mail (`--url-opener record`).
        public var recordsUrlOpens = false
        /// Follows loopback (`127.0.0.1`) URL opens in-process with at most one redirect (`--url-opener loopback-follow`).
        public var loopbackFollowUrlOpens = false
        /// Timing-mode override redirecting OAuth endpoints to a local fake server (`--oauth-source <url>`).
        public var oauthSource: String?
        /// Timing-mode PNG image fixture fed to `testSetCaptureFake` under `--system-runner record`.
        public var captureFixture: URL?
        /// Timing-mode fixture directory holding `contacts.json` (`--personal-fixture <dir>`).
        public var personalFixture: URL?
        /// Timing-mode override for Personal authorization reads and prompts (`--personal-access-override`).
        public var personalAccessOverride: PersonalAccessOverride?

        public init() {}

        /// Applies one CLI flag if it belongs to the test switches, returning how many arguments it
        /// consumed (0 when unrecognized).
        mutating func parse(argument: String, nextValue: String?) -> Int {
            switch argument {
            case "--system-runner":
                if nextValue == "record" { recordsSystemCommands = true }
                return nextValue == nil ? 1 : 2
            case "--window-test-target-file":
                windowTestTargetFile = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--last-seen-version":
                lastSeenVersion = nextValue
                return nextValue == nil ? 1 : 2
            case "--release-notes":
                releaseNotesFile = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--settings-store":
                if nextValue == "memory" { usesMemorySettingsStore = true }
                return nextValue == nil ? 1 : 2
            case "--probe-pasteboard":
                probesPasteboard = true
                return 1
            case "--no-login-item":
                usesFakeLoginItem = true
                return 1
            case "--watchers":
                areWatchersOff = nextValue == "off"
                return nextValue == nil ? 1 : 2
            case "--access-override":
                isAccessDenied = nextValue == "denied"
                return nextValue == nil ? 1 : 2
            case "--probe-tap":
                probesTap = true
                return 1
            case "--welcome":
                showsWelcome = nextValue == "show"
                return nextValue == nil ? 1 : 2
            case "--probe-pasteboard-read":
                probesPasteboardRead = true
                return 1
            case "--files":
                isFilesOn = nextValue == "on"
                return nextValue == nil ? 1 : 2
            case "--fda-override":
                isFullDiskAccessDenied = nextValue == "denied"
                return nextValue == nil ? 1 : 2
            case "--power-override":
                isPowerLow = nextValue == "low"
                return nextValue == nil ? 1 : 2
            case "--probe-fsevents":
                probeFSEvents = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--probe-fda":
                probesFullDiskAccess = true
                return 1
            case "--probe-cloud":
                probeCloudFile = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--probe-cloud-folder":
                probeCloudFolder = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--probe-quicklook":
                probeQuickLook = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--probe-app-actions":
                probeAppActionsPID = nextValue.flatMap { pid_t($0) }
                return nextValue == nil ? 1 : 2
            case "--probe-force":
                probeForce = true
                return 1
            case "--probe-end-process":
                probeEndProcess = nextValue
                return nextValue == nil ? 1 : 2
            case "--install-plugin":
                installPlugin = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--store-fixture":
                storeFixture = nextValue
                return nextValue == nil ? 1 : 2
            case "--store-fixture-root":
                storeFixtureRoot = nextValue
                return nextValue == nil ? 1 : 2
            case "--install-box-plugin":
                installBoxPlugin = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--install-scripts":
                installScripts = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--plugin-node":
                pluginNode = nextValue
                return nextValue == nil ? 1 : 2
            case "--secret-store":
                if nextValue == "memory" { usesMemorySecretStore = true }
                return nextValue == nil ? 1 : 2
            case "--review-plugin":
                reviewPlugin = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--probe-keychain":
                probeKeychain = true
                return 1
            case "--apple-shortcuts-list":
                appleShortcutsList = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--shell-fake":
                shellFake = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--packages-fake":
                packagesFake = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--onepassword-program":
                onePasswordProgram = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--bitwarden-program":
                bitwardenProgram = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--bluetooth-fixture":
                bluetoothFixture = true
                return 1
            case "--wifi-fixture":
                wifiFixture = true
                return 1
            case "--probe-selection":
                probeSelection = nextValue
                return nextValue == nil ? 1 : 2
            case "--selection-route":
                selectionRoute = nextValue.flatMap(ForcedSelectionRoute.init(rawValue:))
                return nextValue == nil ? 1 : 2
            case "--integration-home":
                integrationHome = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--app-root":
                appRoot = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--automation-override":
                automationOverride = nextValue.flatMap(AutomationOverride.init(rawValue:))
                return nextValue == nil ? 1 : 2
            case "--front-app-override":
                frontAppOverride = nextValue
                return nextValue == nil ? 1 : 2
            case "--app-objects-fixture":
                appObjectsFixture = nextValue.map { URL(filePath: $0, directoryHint: .notDirectory) }
                return nextValue == nil ? 1 : 2
            case "--web-keep-ms":
                webKeepMs = nextValue.flatMap { UInt32($0) }
                return nextValue == nil ? 1 : 2
            case "--url-opener":
                if nextValue == "record" { recordsUrlOpens = true }
                if nextValue == "loopback-follow" { loopbackFollowUrlOpens = true }
                return nextValue == nil ? 1 : 2
            case "--oauth-source":
                oauthSource = nextValue
                return nextValue == nil ? 1 : 2
            case "--capture-fixture":
                captureFixture = nextValue.map { URL(filePath: $0) }
                return nextValue == nil ? 1 : 2
            case "--personal-fixture":
                personalFixture = nextValue.map { URL(filePath: $0, directoryHint: .isDirectory) }
                return nextValue == nil ? 1 : 2
            case "--personal-access-override":
                personalAccessOverride = nextValue.flatMap(PersonalAccessOverride.init(rawValue:))
                return nextValue == nil ? 1 : 2
            default:
                return 0
            }
        }
    }

    public var dataFolder: URL
    public var cache: URL
    public var timingFile: URL?
    public var hotkeyOption: HotKeyOption
    /// True when `--data-dir` replaced the data folder; the single-instance check is then skipped.
    public var hasCustomDataDirectory: Bool
    public var switches = TestSwitches()

    public var logs: URL { dataFolder.appending(path: "logs", directoryHint: .isDirectory) }
    public var icons: URL { cache.appending(path: "icons", directoryHint: .isDirectory) }

    public init(
        dataFolder: URL, cache: URL, timingFile: URL? = nil, hotkeyOption: HotKeyOption = .exclusive,
        hasCustomDataDirectory: Bool = false
    ) {
        self.dataFolder = dataFolder
        self.cache = cache
        self.timingFile = timingFile
        self.hotkeyOption = hotkeyOption
        self.hasCustomDataDirectory = hasCustomDataDirectory
    }

    /// The default folders: `~/Library/Application Support/flash` and `~/Library/Caches/flash`.
    public static func defaults(fileManager: FileManager = .default) -> DataPaths {
        let home = fileManager.homeDirectoryForCurrentUser
        let support =
            fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? home.appending(path: "Library/Application Support", directoryHint: .isDirectory)
        let caches =
            fileManager.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? home.appending(path: "Library/Caches", directoryHint: .isDirectory)
        return DataPaths(
            dataFolder: support.appending(path: "flash", directoryHint: .isDirectory),
            cache: caches.appending(path: "flash", directoryHint: .isDirectory))
    }

    /// The defaults with the launch arguments applied. Unknown arguments are ignored, because
    /// LaunchServices may add its own; the test switches count only with `--timing-file`, so a
    /// normal launch always registers exclusively and always runs what the user picks.
    public static func resolve(arguments: [String], defaults: DataPaths = .defaults()) -> DataPaths {
        var paths = defaults
        var requestedOption: HotKeyOption?
        var parsedSwitches = TestSwitches()
        parsedSwitches.isFilesOn = false
        var index = arguments.startIndex
        while index < arguments.endIndex {
            let argument = arguments[index]
            let next = arguments.index(after: index)
            let nextValue = next < arguments.endIndex ? arguments[next] : nil
            let consumed: Int
            switch argument {
            case "--data-dir":
                if let nextValue {
                    paths.dataFolder = URL(filePath: nextValue, directoryHint: .isDirectory)
                    paths.hasCustomDataDirectory = true
                    consumed = 2
                } else {
                    consumed = 1
                }
            case "--cache-dir":
                if let nextValue {
                    paths.cache = URL(filePath: nextValue, directoryHint: .isDirectory)
                    consumed = 2
                } else {
                    consumed = 1
                }
            case "--timing-file":
                if let nextValue {
                    paths.timingFile = URL(filePath: nextValue)
                    consumed = 2
                } else {
                    consumed = 1
                }
            case "--hotkey-options":
                if let nextValue {
                    requestedOption = HotKeyOption(rawValue: nextValue)
                    consumed = 2
                } else {
                    consumed = 1
                }
            default:
                let switchConsumed = parsedSwitches.parse(argument: argument, nextValue: nextValue)
                consumed = switchConsumed > 0 ? switchConsumed : 1
            }
            index = arguments.index(index, offsetBy: consumed)
        }
        if paths.timingFile != nil {
            if let requestedOption {
                paths.hotkeyOption = requestedOption
            }
            paths.switches = parsedSwitches
        }
        return paths
    }
}

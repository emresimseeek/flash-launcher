import FlashCore
import Foundation

/// What the session tells the panel.
@MainActor
public protocol SearchSessionDelegate: AnyObject {
    /// The block, the selection or the empty state changed; reload the list.
    func sessionDidReload(_ session: SearchSession)
    /// The keyboard moved the selection to `row`; `title` is for the VoiceOver announcement.
    func session(_ session: SearchSession, didMoveSelectionTo row: Int, title: String?)
    /// An app row was activated: hide (mode B yields to `stableID` first), the app opens next.
    func session(_ session: SearchSession, willOpenAppAt path: String, stableID: String)
    /// LaunchServices answered for `path`.
    func session(_ session: SearchSession, didOpenAppAt path: String, error: (any Error)?)
    /// Any other action of a picked row: hide (except for a list), then perform it.
    func session(_ session: SearchSession, perform action: FlashAction, row: ResultRow?)
    /// Activation failed before or during `core.activate` with a user-visible message.
    func session(_ session: SearchSession, didFailActivation message: String)
}

extension SearchSessionDelegate {
    public func session(_ session: SearchSession, perform action: FlashAction, row: ResultRow?) {}
    public func session(_ session: SearchSession, didFailActivation message: String) {}
}

/// Where the session searches.
public enum SessionScope: Equatable, Sendable {
    case root
    /// Clipboard history; an empty query shows the core's clipboard block.
    case clipboard
    /// Files and folders by name; an empty query makes no search call and shows the index's state.
    case files
    /// The rows of one installed plugin, by its id; an empty query lists what it answers for no text.
    case plugin(String)
    /// The top list page pushed by one installed plugin, by its id (`SearchScope.pluginPage`).
    case pluginPage(String)
    /// Running processes and listening TCP ports.
    case processes
    /// Audio output devices.
    case audioOutput
    /// Audio input devices.
    case audioInput
    /// Running and paused timers, pomodoro and keep awake.
    case timers
    /// Actions on the held text input; an empty query lists all actions in table order.
    case text
    /// Open windows of running apps.
    case openWindows
    /// Menu bar items of the frontmost app.
    case menuItems
    /// Selected items (or current folder) of the frontmost file manager.
    case fileSelection
    /// Active tab of the frontmost browser.
    case frontTab
    /// Playing or paused tracks in supported music apps.
    case nowPlaying
    /// Calculator history entries.
    case calculator
    /// Recent projects of installed editors.
    case projects
    /// Obsidian vaults, daily notes, and notes.
    case obsidian
    /// Live shell command output scope; holds the command so Esc/Backspace can return to `> <cmd>`.
    case output(command: String)
    /// Homebrew packages scope.
    case packages
    /// 1Password items.
    case onePassword
    /// Bitwarden items.
    case bitwarden
    /// Search Snippets scope.
    case snippets
    /// Search Quicklinks scope.
    case quicklinks
    /// Live System Monitor scope.
    case monitor
    /// Local IP Addresses scope.
    case ipAddresses
    /// Paired Bluetooth Devices scope.
    case bluetooth
    /// Wi-Fi networks scope.
    case wifi
    /// In-app Plugin Store marketplace scope.
    case store
    /// Source files of a store plugin.
    case storeSource(String)
    /// Publish draft findings or author submissions.
    case storePublish
    /// Built-in plugin templates for Create Plugin.
    case pluginTemplates
    /// Browser history pages across installed browsers.
    case browserHistory
    /// Browser bookmarks across installed browsers.
    case bookmarks
    /// Live open tabs across running browsers.
    case browserTabs
    /// Web Panel visited pages history scope.
    case webHistory
    /// Recent screenshots in configured or system screenshot folders.
    case screenshots
    /// Upcoming calendar events in My Schedule.
    case calendar
    /// macOS Contacts email addresses and phone numbers.
    case contacts
    /// macOS Reminders open/session-completed items and Add Reminder tail.
    case reminders
    /// Dedicated Add Reminder scope.
    case reminderAdd
    /// Apple Notes search scope and Create Apple Note tail.
    case appNotes
    /// Dedicated Create Apple Note scope.
    case appNoteCreate
    /// Built-in static Unicode emoji search and grid picker (`SearchScope.emoji`).
    case emoji
    /// Indexed Downloads folder files sorted newest first (`SearchScope.downloads`).
    case downloads
    /// Recently modified indexed non-system files sorted newest first (`SearchScope.recentFiles`).
    case recentFiles
    /// First-party local Markdown notes (`SearchScope.flashNotes`).
    case flashNotes
    /// First-party local Flash tasks/todo (`SearchScope.flashTasks`).
    case flashTasks
    /// In-RAM hierarchical folder navigator (`SearchScope.folderBrowse`).
    case folderBrowse
    /// In-RAM largest and oldest file finder (`SearchScope.largeFiles`).
    case largeFiles
    /// Indexed local Git repositories with lazy branch resolution (`SearchScope.gitRepos`).
    case gitRepos
    /// Parsed SSH hosts from `~/.ssh/config` (`SearchScope.sshHosts`).
    case sshHosts
    /// Offline Cron explainer and linear-time Regex tester (`SearchScope.devTester`).
    case devTester
    /// RAM-only multi-file buffer and bulk file actions (`SearchScope.fileBuffer`).
    case fileBuffer
    /// Live-preview batch renamer with atomic rename and undo (`SearchScope.batchRename`).
    case batchRename
    /// Local Docker container control (`SearchScope.docker`).
    case docker
    /// RAM-only FIFO / LIFO paste stack (`SearchScope.pasteStack`).
    case pasteStack
    /// Hyper Key chord-to-target mappings (`SearchScope.hyperKey`).
    case hyperKey
    /// Frontmost app keyboard shortcut cheatsheet (`SearchScope.shortcutCheatsheet`).
    case shortcutCheatsheet
    /// Offline 2FA / TOTP generator and verification code extractor (`SearchScope.otp`).
    case otp
    /// Fast Image Tools (`SearchScope.imageTools`).
    case imageTools
    /// Disk Space Map & Dev Cache Hunter (`SearchScope.diskCacheHunter`).
    case diskCacheHunter
    /// File Integrity & Hash Verifier (`SearchScope.fileHash`).
    case fileHash
    /// Rule-based folder automation (`SearchScope.folderRules`).
    case folderRules
    /// One-click PIN-protected LAN file share (`SearchScope.lanDrop`).
    case lanDrop
    /// Hosts & Local DNS Profiles (`SearchScope.hostsProfiles`).
    case hostsProfiles
    /// Environment Variables & PATH Inspector (`SearchScope.envManager`).
    case envManager
    /// Duplicate File & Photo Finder (`SearchScope.duplicateFinder`).
    case duplicateFinder
    /// One-Click Desktop Tidy (`SearchScope.desktopTidy`).
    case desktopTidy
    /// Startup & Background Services Inspector (`SearchScope.startupServices`).
    case startupServices
    /// Universal Archive Inspector & Safe Extractor (`SearchScope.archiveInspector`).
    case archiveInspector
    /// App Leftover & Data Inspector (`SearchScope.appLeftovers`).
    case appLeftovers
    /// Local X.509 PEM/DER Certificate Inspector (`SearchScope.certInspector`).
    case certInspector
    /// Project Folder Template Scaffolder (`SearchScope.folderTemplates`).
    case folderTemplates
    /// Offline Password Strength & Entropy Auditor (`SearchScope.passwordAudit`).
    case passwordAudit
    /// Folder Diff & BLAKE3 Content Compare (`SearchScope.dirCompare`).
    case dirCompare
    /// Composable Offline `.gitignore` Generator & Matcher (`SearchScope.gitignoreGen`).
    case gitignoreGen
    /// Offline Markdown Table, TOC & Link Formatter (`SearchScope.markdownTools`).
    case markdownTools
    /// Offline IPv4 / IPv6 CIDR Subnet Calculator (`SearchScope.subnetCalc`).
    case subnetCalc
    /// Offline `.env` Diff & Template Validator (`SearchScope.envDiff`).
    case envDiff
    /// Offline HTTP/cURL & Query-String Inspector (`SearchScope.httpInspector`).
    case httpInspector
    /// Persistent workspace scenes launcher (`SearchScope.workspaces`).
    case workspaces

    /// The id of the plugin a plugin scope or pushed plugin list page shows; nil in every other scope.
    public var plugin: String? {
        switch self {
        case .plugin(let id), .pluginPage(let id): id
        default: nil
        }
    }

    /// True when this scope is the live shell output scope.
    public var isOutput: Bool {
        if case .output = self { true } else { false }
    }

    /// The shell command associated with `.output`; nil in every other scope.
    public var outputCommand: String? {
        if case .output(let cmd) = self { cmd } else { nil }
    }

    /// True when an empty query in this scope delivers search rows (everything except root home
    /// and files idle state).
    public var allowsEmptyQuery: Bool {
        switch self {
        case .root, .files:
            false
        case .clipboard, .plugin, .pluginPage, .processes, .audioOutput, .audioInput, .timers, .text,
            .openWindows, .menuItems, .fileSelection, .frontTab, .nowPlaying, .calculator,
            .projects, .obsidian, .output, .packages, .onePassword, .bitwarden, .snippets,
            .quicklinks, .monitor, .ipAddresses, .bluetooth, .wifi, .store,
            .storeSource, .storePublish, .pluginTemplates, .browserHistory, .bookmarks,
            .browserTabs, .webHistory, .screenshots, .calendar, .contacts, .reminders,
            .reminderAdd, .appNotes, .appNoteCreate, .emoji, .downloads, .recentFiles,
            .flashNotes, .flashTasks, .folderBrowse, .largeFiles, .gitRepos, .sshHosts,
            .devTester, .fileBuffer, .batchRename, .docker, .pasteStack, .hyperKey,
            .shortcutCheatsheet, .otp, .imageTools, .diskCacheHunter, .fileHash,
            .folderRules, .lanDrop, .hostsProfiles, .envManager, .duplicateFinder, .desktopTidy,
            .startupServices, .archiveInspector, .appLeftovers, .certInspector,
            .folderTemplates, .passwordAudit, .dirCompare, .gitignoreGen,
            .markdownTools, .subnetCalc, .envDiff, .httpInspector, .workspaces:
            true
        }
    }

    /// Maps simple single-argument scopes to their `FlashCore.SearchScope`, keeping `SearchSession` compact.
    var directSearchScope: SearchScope? {
        switch self {
        case .root, .clipboard, .files, .plugin, .pluginPage, .snippets, .quicklinks, .storeSource, .emoji:
            nil
        case .processes: .processes
        case .audioOutput: .audioOutput
        case .audioInput: .audioInput
        case .timers: .timers
        case .text: .text
        case .openWindows: .openWindows
        case .menuItems: .menuItems
        case .fileSelection: .fileSelection
        case .frontTab: .frontTab
        case .nowPlaying: .nowPlaying
        case .calculator: .calculator
        case .projects: .projects
        case .obsidian: .obsidian
        case .output: .output
        case .packages: .packages
        case .onePassword: .onePassword
        case .bitwarden: .bitwarden
        case .monitor: .monitor
        case .ipAddresses: .ipAddresses
        case .bluetooth: .bluetooth
        case .wifi: .wifi
        case .store: .store
        case .storePublish: .storePublish
        case .pluginTemplates: .pluginTemplates
        case .browserHistory: .browserHistory
        case .bookmarks: .bookmarks
        case .browserTabs: .browserTabs
        case .webHistory: .webHistory
        case .screenshots: .screenshots
        case .contacts: .contacts
        case .calendar: .calendar
        case .reminders: .reminders
        case .reminderAdd: .reminderAdd
        case .appNotes: .appNotes
        case .appNoteCreate: .appNoteCreate
        case .downloads: .downloads
        case .recentFiles: .recentFiles
        case .flashNotes: .flashNotes
        case .flashTasks: .flashTasks
        case .folderBrowse: .folderBrowse
        case .largeFiles: .largeFiles
        case .gitRepos: .gitRepos
        case .sshHosts: .sshHosts
        case .devTester: .devTester
        case .fileBuffer: .fileBuffer
        case .batchRename: .batchRename
        case .docker: .docker
        case .pasteStack: .pasteStack
        case .hyperKey: .hyperKey
        case .shortcutCheatsheet: .shortcutCheatsheet
        case .otp: .otp
        case .imageTools: .imageTools
        case .diskCacheHunter: .diskCacheHunter
        case .fileHash: .fileHash
        case .folderRules: .folderRules
        case .lanDrop: .lanDrop
        case .hostsProfiles: .hostsProfiles
        case .envManager: .envManager
        case .duplicateFinder: .duplicateFinder
        case .desktopTidy: .desktopTidy
        case .startupServices: .startupServices
        case .archiveInspector: .archiveInspector
        case .appLeftovers: .appLeftovers
        case .certInspector: .certInspector
        case .folderTemplates: .folderTemplates
        case .passwordAudit: .passwordAudit
        case .dirCompare: .dirCompare
        case .gitignoreGen: .gitignoreGen
        case .markdownTools: .markdownTools
        case .subnetCalc: .subnetCalc
        case .envDiff: .envDiff
        case .httpInspector: .httpInspector
        case .workspaces: .workspaces
        }
    }
}

/// One row of one delivered block, as the core resolves it.
public struct RowRef: Hashable, Sendable {
    public let queryNo: UInt64
    public let blockNo: UInt64
    public let row: UInt32

    public init(queryNo: UInt64, blockNo: UInt64, row: UInt32) {
        self.queryNo = queryNo
        self.blockNo = blockNo
        self.row = row
    }
}

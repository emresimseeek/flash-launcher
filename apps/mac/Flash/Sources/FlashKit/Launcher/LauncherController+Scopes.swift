import FlashCore

extension LauncherController {
    static func searchScope(for scope: SessionScope) -> SearchScope? {
        switch scope {
        case .root: nil
        case .clipboard: .clipboard
        case .files: .files
        case .plugin: .plugin
        case .pluginPage: .pluginPage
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
        case .snippets: .snippets
        case .quicklinks: .quicklinks
        case .monitor: .monitor
        case .ipAddresses: .ipAddresses
        case .bluetooth: .bluetooth
        case .wifi: .wifi
        case .store: .store
        case .storeSource: .storeSource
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
        case .emoji: .emoji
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

    /// The header a list without parts carries: the scope's name, or Results at the root.
    var listHeader: String {
        switch session.scope {
        case .files: "Files"
        case .clipboard: "Clipboard History"
        case .plugin(let id), .pluginPage(let id): pluginDisplayName(for: id)
        case .processes: "Kill Process"
        case .audioOutput: "Switch Audio Output"
        case .audioInput: "Switch Audio Input"
        case .timers: "Timers"
        case .text: textScopeState.headerTitle
        case .openWindows: "Windows"
        case .menuItems: "Menu Items"
        case .fileSelection: "Finder Selection"
        case .frontTab: "Current Tab"
        case .nowPlaying: "Now Playing"
        case .calculator: "Calculator History"
        case .projects: "Projects"
        case .obsidian: "Notes"
        case .output: "Shell Output"
        case .packages: "Homebrew"
        case .onePassword: "1Password"
        case .bitwarden: "Bitwarden"
        case .snippets: "Snippets"
        case .quicklinks: "Quicklinks"
        case .monitor: "System Monitor"
        case .ipAddresses: "IP Address"
        case .bluetooth: "Bluetooth Devices"
        case .wifi: "Wi-Fi"
        case .store: "Store"
        case .storeSource: "Source"
        case .storePublish: "Publish"
        case .pluginTemplates: "Create Plugin"
        case .browserHistory: "History"
        case .bookmarks: "Bookmarks"
        case .browserTabs: "Tabs"
        case .webHistory: "Web History"
        case .screenshots: "Screenshots"
        case .contacts: "Contacts"
        case .calendar: "My Schedule"
        case .reminders: "Reminders"
        case .reminderAdd: "Add Reminder"
        case .appNotes: "Apple Notes"
        case .appNoteCreate: "Create Apple Note"
        case .emoji: "Emoji"
        case .downloads: "Downloads"
        case .recentFiles: "Recent Files"
        case .flashNotes: "Flash Notes"
        case .flashTasks: "Flash Tasks"
        case .folderBrowse: "Browse Folders"
        case .largeFiles: "Large & Old Files"
        case .gitRepos: "Git Repositories"
        case .sshHosts: "SSH Connections"
        case .devTester: "Cron & Regex Tester"
        case .fileBuffer: "File Buffer"
        case .batchRename: "Batch Rename"
        case .docker: "Docker Containers"
        case .pasteStack: "Paste Stack"
        case .hyperKey: "Hyper Key"
        case .shortcutCheatsheet: "App Shortcuts"
        case .otp: "2FA & OTP"
        case .imageTools: "Image Tools"
        case .diskCacheHunter: "Dev Cache Hunter"
        case .fileHash: "Verify File Hash"
        case .folderRules: "Folder Rules"
        case .lanDrop: "LAN Drop"
        case .hostsProfiles: "Hosts & DNS Profiles"
        case .envManager: "Env & PATH Inspector"
        case .duplicateFinder: "Duplicate File Finder"
        case .desktopTidy: "One-Click Desktop Tidy"
        case .startupServices: "Startup & Background Services"
        case .archiveInspector: "Archive Inspector"
        case .appLeftovers: "App Leftover Inspector"
        case .certInspector: "X.509 Certificate Inspector"
        case .folderTemplates: "Project Folder Scaffolder"
        case .passwordAudit: "Password Entropy Auditor"
        case .dirCompare: "Folder Diff & Compare"
        case .gitignoreGen: "Gitignore Generator"
        case .markdownTools: "Markdown Formatter"
        case .subnetCalc: "CIDR Subnet Calculator"
        case .envDiff: "Env Diff & Validator"
        case .httpInspector: "HTTP & cURL Inspector"
        case .workspaces: "Workspaces"
        case .root: session.isLinkBlock ? "Opened from a link" : "Results"
        }
    }

    /// Search-field placeholder for `scope`, keeping `LauncherController+Delivery` compact.
    func placeholder(for scope: SessionScope, menuFront: FrontApp?) -> String {
        switch scope {
        case .root: PanelContentView.rootPlaceholder
        case .clipboard: "Search clipboard history"
        case .files: "Search files"
        case .plugin(let id), .pluginPage(let id): "Search \(pluginDisplayName(for: id))"
        case .processes: "Search processes or ports"
        case .audioOutput: "Search output devices"
        case .audioInput: "Search input devices"
        case .timers: "Search timers or type a duration"
        case .text: "Search text actions"
        case .openWindows: "Search windows"
        case .menuItems:
            if let name = menuFront?.name, !name.isEmpty {
                "Search menus of \(name)"
            } else {
                "Search menu items"
            }
        case .fileSelection: "Search the Finder selection"
        case .frontTab: "Search current tab"
        case .nowPlaying: "Media Controller · ↵ Play/Pause · ← → Track · ↑ ↓ Vol · ⌘L Lyrics · ⌘M Mute · ⌘K Tools"
        case .calculator: "Search calculator history"
        case .projects: "Search projects"
        case .obsidian: "Search notes"
        case .output: "Filter output\u{2026}"
        case .packages: "Search Homebrew packages\u{2026}"
        case .onePassword: "Search 1Password\u{2026}"
        case .bitwarden: "Search Bitwarden\u{2026}"
        case .snippets: "Search snippets"
        case .quicklinks: "Search quicklinks"
        case .monitor: "Search system stats"
        case .ipAddresses: "Search addresses"
        case .bluetooth: "Search Bluetooth devices"
        case .wifi: "Search Wi-Fi networks"
        case .store: "Search plugins\u{2026}"
        case .storeSource: "Filter files\u{2026}"
        case .storePublish: "Publish Plugin"
        case .pluginTemplates: "Name your plugin"
        case .browserHistory: "Search history"
        case .bookmarks: "Search bookmarks"
        case .browserTabs: "Search tabs"
        case .webHistory: "Search web history"
        case .screenshots: "Search screenshots"
        case .contacts: "Search contacts"
        case .calendar: "Search events"
        case .reminders: "Search reminders"
        case .reminderAdd: "New reminder"
        case .appNotes: "Search notes"
        case .appNoteCreate: "New note"
        case .emoji: "Search emojis"
        case .downloads: "Search downloads"
        case .recentFiles: "Search recent files"
        case .flashNotes: "Search notes or create a new one"
        case .flashTasks: "Add a task or search tasks"
        case .folderBrowse: "Browse path (e.g. ~/Desktop/) or filter"
        case .largeFiles: "Filter large files (try old, >100mb)"
        case .gitRepos: "Search Git repositories"
        case .sshHosts: "Search SSH connections"
        case .devTester: "Type cron schedule or /regex/flags sample"
        case .fileBuffer: "Filter buffer or type move / copy <folder>"
        case .batchRename: "Template ({name}_{n:03}.{ext}), s/old/new/, or r/pat/repl/"
        case .docker: "Filter containers by name, image, or state"
        case .pasteStack: "Filter paste stack items"
        case .hyperKey: "Search bindings or type bind <key> <target>"
        case .shortcutCheatsheet:
            if let name = menuFront?.name, !name.isEmpty {
                "Search shortcuts of \(name)"
            } else {
                "Search app shortcuts"
            }
        case .otp: "Search 2FA accounts or paste otpauth://totp/..."
        case .imageTools: "resize 1200, compress 80, to webp, or remove background"
        case .diskCacheHunter: "Filter dev cache folders (node_modules, target, ...)"
        case .fileHash: "Type file path and optional expected SHA-256 / BLAKE3"
        case .folderRules: "Filter folder rules or dry-run previews"
        case .lanDrop: "Type a file path to share over LAN with PIN + QR"
        case .hostsProfiles: "Filter hosts entries or managed DNS profiles"
        case .envManager: "Search PATH entries or environment variables (secrets masked)"
        case .duplicateFinder: "Filter duplicates or type a folder path to scan"
        case .desktopTidy: "Filter Desktop Tidy dry-run preview or type Undo"
        case .startupServices: "Filter LaunchAgents and login startup items (read-only)"
        case .archiveInspector: "Type or paste a .zip or .tar file path to inspect safely"
        case .appLeftovers: "Filter orphaned app data and caches (read-only)"
        case .certInspector: "Paste PEM certificate or type a .pem / .crt / .cer / .der path"
        case .folderTemplates: "Type '<template> <project-name>' for a dry-run folder scaffold"
        case .passwordAudit: "Type a password to audit entropy in RAM (never saved or copied)"
        case .dirCompare: "Enter 'left_dir | right_dir' for read-only BLAKE3 folder diff"
        case .gitignoreGen: "Compose stacks (e.g. 'rust macos vscode') or 'check <path>'"
        case .markdownTools: "Paste delimited table, or prefix with toc: or links:"
        case .subnetCalc: "Enter IPv4/IPv6 CIDR (e.g. 192.168.1.42/24) or '<ip> in <cidr>'"
        case .envDiff: "Paste .env --- .env.example or path1 | path2 (all values redacted)"
        case .httpInspector: "Paste curl or https:// URL to inspect offline (secrets redacted)"
        case .workspaces: "Filter workspaces or type new <name> | <url or app>"
        }
    }
}

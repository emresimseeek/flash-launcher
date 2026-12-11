/// The quiet group name after a built-in command's title ("Clipboard History  Clipboard"), for
/// command rows the core sends without a subtitle of their own. A command's icon key is its
/// stable id, and the part before the first dot names the feature it belongs to.
enum CommandGroupLabel {
    /// Stable-id prefixes and their names. Flash's own commands (`flash.*`) carry no label: their
    /// titles already name Flash.
    static let labels: [String: String] = [
        "app_notes": "Notes",
        "audio": "Audio",
        "bluetooth": "Bluetooth",
        "browser": "Browser",
        "browsers": "Browser",
        "calculator": "Calculator",
        "calendar": "Calendar",
        "capture": "Screenshots",
        "clipboard": "Clipboard",
        "color": "Color",
        "contacts": "Contacts",
        "dev": "Developer",
        "emoji": "Emoji",
        "files": "Files",
        "hyper": "Keyboard",
        "media": "Media",
        "navigation": "Navigation",
        "net": "Network",
        "network": "Network",
        "notes": "Notes",
        "obsidian": "Obsidian",
        "plugins": "Plugins",
        "processes": "System",
        "projects": "Projects",
        "quicklinks": "Quicklinks",
        "reminders": "Reminders",
        "screenshots": "Screenshots",
        "security": "Security",
        "shell": "Shell",
        "snippets": "Snippets",
        "store": "Store",
        "system": "System",
        "tasks": "Tasks",
        "text": "Text",
        "timers": "Timers",
        "tool": "Tools",
        "web": "Browser",
        "wifi": "Wi-Fi",
        "workspaces": "Workspaces",
    ]

    /// The group name for `stableID`, nil when its prefix has none or the name would only repeat
    /// `title` ("Store  Store").
    static func label(forStableID stableID: String, title: String = "") -> String? {
        guard let dot = stableID.firstIndex(of: ".") else { return nil }
        guard let label = labels[String(stableID[..<dot])] else { return nil }
        return label.caseInsensitiveCompare(title) == .orderedSame ? nil : label
    }
}

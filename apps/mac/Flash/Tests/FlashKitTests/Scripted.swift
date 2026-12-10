import FlashCore

@testable import FlashKit

/// Action lists and the command list as the real core gives them on macOS, by row state. The fake
/// core answers with these; `scriptedListsMatchTheCore` holds every one of them to the real core,
/// so no test keeps a second copy of the core's table. These are Mac app tests: they run on macOS
/// only, where the core's Mac words apply.
enum Scripted {
    static let enter = Shortcut(.enter)
    static let commandEnter = Shortcut(.enter, hasPrimary: true)

    static func activate(_ title: String, _ footer: String, alternate: Bool = false, namesFrontApp: Bool = false)
        -> RowAction
    {
        RowAction(
            kind: .activate, pick: alternate ? .alternate : .primary, shortcut: alternate ? commandEnter : enter,
            title: title, footer: footer, namesFrontApp: namesFrontApp)
    }

    static let pin = RowAction(
        kind: .pin, shortcut: Shortcut(.letter("P"), hasPrimary: true, hasShift: true), title: "Pin")
    static let unpin = RowAction(
        kind: .unpin, shortcut: Shortcut(.letter("P"), hasPrimary: true, hasShift: true), title: "Unpin")
    static let hide = RowAction(
        kind: .hideSuggestion, shortcut: Shortcut(.letter("H"), hasPrimary: true, hasShift: true),
        title: "Remove from Suggestions")
    static let alias = RowAction(kind: .addAlias, title: "Add Alias…")
    static let hotkey = RowAction(kind: .setHotkey, title: "Set Hotkey…")
    static let copyName = RowAction(
        kind: .copyName, shortcut: Shortcut(.letter("C"), hasPrimary: true, hasShift: true), title: "Copy Name")
    static let moves = [
        RowAction(kind: .moveUp, shortcut: Shortcut(.arrowUp, hasPrimary: true, hasAlt: true), title: "Move Up"),
        RowAction(kind: .moveDown, shortcut: Shortcut(.arrowDown, hasPrimary: true, hasAlt: true), title: "Move Down"),
    ]

    static let openApp = activate("Open Application", "Open Application")
    static let reveal = activate("Show in Finder", "Show in Finder", alternate: true)

    static let appSearch = [openApp, reveal, pin, alias, hotkey, copyName]
    /// An app with no file to show: no reveal entry.
    static let appWithoutFile = [openApp, pin, alias, hotkey, copyName]
    static let appSuggested = [openApp, reveal, pin, hide, alias, hotkey, copyName]
    static let appPinned = [openApp, reveal, unpin, alias, hotkey, copyName] + moves

    static func command(_ verb: String) -> [RowAction] { [activate(verb, verb), pin, alias, hotkey] }
    /// Lock Screen (any system command) found by typing.
    static let commandSearch = command("Run Command")
    static let commandPinned = [activate("Run Command", "Run Command"), unpin, alias, hotkey] + moves
    /// Flash Settings as a suggestion.
    static let settingsSuggested = [activate("Open Settings", "Open Settings"), pin, hide, alias, hotkey]
    /// Flash Settings alone in a cold-start empty window.
    static let settingsColdStart = command("Open Settings")
    static let whatsNewAtTop = [
        activate("Show Release Notes", "Show Release Notes"), RowAction(kind: .dismissWhatsNew, title: "Dismiss"),
    ]
    static let quicklinkSearch = [
        activate("Open Link", "Open Link"), pin, RowAction(kind: .editQuicklink, title: "Edit…"),
    ]
    static let quicklinkPinned =
        [
            activate("Open Link", "Open Link"), unpin, RowAction(kind: .editQuicklink, title: "Edit…"),
        ] + moves
    static let calc = [activate("Copy Answer", "Copy Answer"), activate("Paste", "Paste", alternate: true)]
    static let snippet = [activate("Paste Snippet", "Paste Snippet")]
    /// A fallback row: Enter alone, named like its target's own footer.
    static func fallback(_ verb: String) -> [RowAction] { [activate(verb, verb)] }
    static let clip = [
        RowAction(
            kind: .activate, shortcut: enter, title: "Paste", footer: "Paste", namesFrontApp: true,
            titleWithApp: "Paste to {app}", footerWithApp: "Paste to {app}"),
        activate("Copy", "Copy", alternate: true),
        RowAction(
            kind: .deleteClip, shortcut: Shortcut(.backspace, hasPrimary: true), title: "Delete", isDestructive: true),
    ]
    static let quickLook = RowAction(
        kind: .quickLook, shortcut: Shortcut(.letter("Y"), hasPrimary: true), title: "Quick Look")
    static let copyPath = RowAction(
        kind: .copyPath, shortcut: Shortcut(.letter("C"), hasPrimary: true, hasShift: true), title: "Copy Path")
    static let file = [
        activate("Open File", "Open File"), activate("Show in Finder", "Show in Finder", alternate: true), quickLook,
        copyPath,
    ]
    static let folder = [
        activate("Open Folder", "Open Folder"), activate("Show in Finder", "Show in Finder", alternate: true),
        quickLook,
        copyPath,
    ]

    /// The core's row-action shortcuts on macOS, sorted by combo.
    static let shortcuts: [RowShortcut] = [
        RowShortcut(shortcut: Shortcut(.arrowDown, hasPrimary: true, hasAlt: true), combo: "alt+cmd+ArrowDown"),
        RowShortcut(shortcut: Shortcut(.arrowUp, hasPrimary: true, hasAlt: true), combo: "alt+cmd+ArrowUp"),
        RowShortcut(shortcut: Shortcut(.backspace, hasPrimary: true), combo: "cmd+Backspace"),
        RowShortcut(shortcut: Shortcut(.enter, hasPrimary: true), combo: "cmd+Enter"),
        RowShortcut(shortcut: Shortcut(.letter("Y"), hasPrimary: true), combo: "cmd+KeyY"),
        RowShortcut(shortcut: Shortcut(.letter("C"), hasPrimary: true, hasShift: true), combo: "shift+cmd+KeyC"),
        RowShortcut(shortcut: Shortcut(.letter("H"), hasPrimary: true, hasShift: true), combo: "shift+cmd+KeyH"),
        RowShortcut(shortcut: Shortcut(.letter("P"), hasPrimary: true, hasShift: true), combo: "shift+cmd+KeyP"),
    ]

    /// The core's command list on macOS.
    static let commands: [CommandEntry] = [
        ("system.lock", "Lock Screen"), ("system.sleep", "Sleep"), ("system.empty_trash", "Empty Trash"),
        ("clipboard.history", "Clipboard History"), ("system.restart", "Restart"), ("system.shut_down", "Shut Down"),
        ("system.log_out", "Log Out"), ("system.screen_saver", "Start Screen Saver"),
        ("system.sleep_displays", "Sleep Displays"), ("system.eject_all", "Eject All Disks"),
        ("flash.settings", "Flash Settings"), ("flash.whats_new", "What's New in Flash"), ("flash.quit", "Quit Flash"),
        ("flash.reload_apps", "Reload Apps"), ("files.search", "Search Files"),
    ].map {
        CommandEntry(
            itemKey: "commands:\($0.0)", title: $0.1, iconKey: $0.0,
            accessory: $0.0 == "flash.whats_new" ? "Release notes" : "")
    }
}

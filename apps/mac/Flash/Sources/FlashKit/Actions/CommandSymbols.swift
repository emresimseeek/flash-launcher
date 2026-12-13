import AppKit
import FlashCore

/// The SF Symbols drawn for rows that have no app icon. Symbols are a platform asset, so they stay
/// in the app, keyed by the icon key the core sends; which commands exist and what they are called
/// comes from the core (`commandList`).
public enum CommandSymbols {
    /// One symbol per built-in command, by its stable id (the command row's icon key).
    public static let byIconKey: [String: String] = [
        "system.lock": "lock",
        "system.sleep": "moon",
        "system.empty_trash": "trash",
        "clipboard.history": "doc.on.clipboard",
        "system.restart": "arrow.clockwise",
        "system.shut_down": "power",
        "system.log_out": "rectangle.portrait.and.arrow.right",
        "system.screen_saver": "sparkles.tv",
        "system.sleep_displays": "display",
        "system.eject_all": "eject",
        "flash.settings": "gearshape",
        "flash.whats_new": "sparkles",
        "flash.quit": "xmark.circle",
        "flash.reload_apps": "arrow.triangle.2.circlepath",
        "files.search": "doc.text.magnifyingglass",
        "web.history": "clock.arrow.circlepath",
        "screenshots.search": "photo.on.rectangle",
        "screenshots.paste_latest": "doc.on.clipboard",
        "screenshots.copy_latest": "doc.on.doc",
        "calendar.schedule": "calendar",
        "calendar.window": "calendar.day.timeline.left",
        "calendar.join_next": "video.fill",
        "calendar.create": "calendar.badge.plus",
        "capture.area": "rectangle.dashed",
        "capture.copy": "doc.on.clipboard",
        "capture.window": "macwindow",
        "capture.screen": "display",
        "capture.text": "text.viewfinder",
        "files.selection": "doc.on.doc",
        "browser.current_tab": "globe",
        "media.now_playing": "music.note",
        "system.volume_up": "speaker.wave.3",
        "system.volume_down": "speaker.wave.1",
        "system.toggle_mute": "speaker.slash",
        "system.play_pause": "playpause",
        "system.next_track": "forward.end",
        "system.previous_track": "backward.end",
        "system.quit_all_apps": "xmark.rectangle",
        "system.show_desktop": "macwindow.on.rectangle",
        "system.unhide_all_apps": "rectangle.stack",
        "system.toggle_hidden_files": "eye",
        "system.toggle_dark_mode": "circle.lefthalf.filled",
        "processes.kill": "xmark.octagon",
        "audio.output": "speaker.wave.2",
        "audio.input": "mic",
        "timers.show": "timer",
        "text.selection": "text.cursor",
        "dev.uuid": "number.square",
        "dev.uuid_v7": "number.square",
        "color.pick": "eyedropper",
        "navigation.switch_windows": "macwindow.on.rectangle",
        "navigation.menu_items": "menubar.rectangle",
        "projects.search": "folder.badge.gearshape",
        "obsidian.search": "doc.text.magnifyingglass",
        "browsers.history": "clock.arrow.circlepath",
        "browsers.bookmarks": "bookmark",
        "browsers.tabs": "macwindow.stack",
        "shell.run": "terminal",
        "system.monitor": "gauge.with.dots.needle.67percent",
        "network.ip": "network",
        "bluetooth.devices": "dot.radiowaves.left.and.right",
        "wifi.networks": "wifi",
        "wifi.toggle": "wifi",
        "contacts.search": "person.crop.circle",
        "reminders.search": "checklist",
        "reminders.add": "plus.circle",
        "app_notes.search": "note.text",
        "app_notes.create": "square.and.pencil",
        "emoji.search": "face.smiling",
        "files.downloads": "arrow.down.circle",
        "files.recent": "clock.arrow.circlepath",
        "system.clean_keyboard": "keyboard.badge.ellipsis",
        "notes.open": "note.text",
        "notes.window": "macwindow.on.rectangle",
        "notes.daily": "calendar.badge.plus",
        "windows.save_layout": "square.grid.2x2.fill",
        "apps.auto_quit": "power.circle",
        "tasks.open": "checklist",
        "files.browse": "folder",
        "files.large": "internaldrive",
        "dev.git_repos": "folder.badge.gearshape",
        "dev.ssh": "terminal",
        "dev.tester": "timer",
        "dev.regex": "curlybraces",
        "files.buffer": "tray.full",
        "files.batch_rename": "square.and.pencil",
        "dev.docker": "shippingbox",
        "clipboard.paste_stack": "square.stack.3d.up",
        "clipboard.paste_stack_next": "doc.on.clipboard",
        "hyper.key": "keyboard",
        "navigation.shortcut_cheatsheet": "keyboard",
        "security.otp": "lock.shield",
        "files.image_tools": "photo",
        "files.disk_cache": "externaldrive.badge.timemachine",
        "files.hash": "checkmark.shield",
        "files.folder_rules": "folder.badge.gearshape",
        "network.lan_drop": "wifi.router",
        "network.hosts": "network",
        "dev.env_manager": "terminal",
        "files.duplicate_finder": "doc.on.doc",
        "files.desktop_tidy": "sparkles.rectangle.stack",
        "system.startup_services": "gearshape.2",
        "files.archive_inspector": "archivebox",
        "files.app_leftovers": "folder.badge.questionmark",
        "security.cert_inspector": "checkmark.seal",
        "files.folder_templates": "folder.badge.plus",
        "security.password_audit": "key.viewfinder",
        "files.dir_compare": "arrow.left.arrow.right.square",
        "dev.gitignore_gen": "doc.badge.gearshape",
        "dev.markdown_tools": "tablecells",
        "net.subnet_calc": "network",
        "dev.env_diff": "doc.text.magnifyingglass",
        "net.http_inspector": "arrow.left.arrow.right.circle",
        "workspaces.open": "square.grid.2x2",
        "tool.screen_recorder": "record.circle",
        "tool.screen_ruler": "ruler",
        "tool.screen_draw": "pencil.tip.crop.circle",
        "tool.pin_overlay": "pin",
        "tool.scroll_stitcher": "rectangle.stack",
        "tool.camera_mirror": "video",
        "tool.file_shelf": "tray.and.arrow.down",
        "tool.audio_mixer": "slider.horizontal.3",
        "tool.monitor_brightness": "sun.max",
        "tool.night_dim": "moon.stars",
        "tool.bluetooth_hud": "headphones",
        "tool.battery_health": "battery.100",
        "tool.video_tools": "film",
        "tool.cursor_spotlight": "scope",
        "tool.key_visualizer": "keyboard",
        "tool.teleprompter": "text.alignleft",
        "tool.ambient_noise": "waveform",
        "tool.world_clock": "clock",
        "tool.quick_checklist": "checklist",
        "tool.auto_theme": "circle.lefthalf.filled",
        "tool.visual_switcher": "macwindow.on.rectangle",
        "tool.file_locksmith": "lock.doc",
        "tool.menubar_organizer": "menubar.rectangle",
        "tool.menubar_monitor": "cpu",
        "tool.voice_note": "mic",
        "tool.read_aloud": "speaker.wave.3",
        "tool.snap_zones": "rectangle.split.2x2",
        "tool.focus_dim": "circle.dashed",
        "tool.break_curtain": "eye",
        "tool.floating_timer": "timer",
        "tool.display_inspector": "display",
        "tool.mic_mute": "mic.slash",
        "tool.color_loupe": "eyedropper",
        "focus.start": "target",
        "focus.toggle": "power.circle",
        "focus.pause": "pause.circle",
        "focus.complete": "checkmark.circle",
        "focus.edit": "slider.horizontal.below.rectangle",
        "focus.categories": "list.bullet.rectangle",
        "dictation.dictate": "waveform",
        "dictation.to_note": "note.text.badge.plus",
        "dictation.history": "clock.arrow.circlepath",
        "dictation.vocabulary": "character.book.closed",
        "ai.quick": "sparkles",
        "ai.chat": "bubble.left.and.text.bubble.right",
        "ai.commands": "wand.and.sparkles",
        "ai.quick_fix": "text.badge.checkmark",
        "ai.models": "cpu",
        "ai.dictate": "waveform.badge.mic",
        "ai.improve_writing": "pencil.and.scribble",
        "ai.summarize": "list.bullet.indent",
        "ai.explain": "lightbulb",
        "ai.find_bugs": "ladybug",
        "mcp.hub": "server.rack",
        "mcp.toggle_gateway": "bolt.horizontal.circle",
        "mcp.sync_clients": "arrow.triangle.2.circlepath",
        "mcp.watch": "waveform.path.ecg",
        "mcp.acl": "lock.shield",
        "mcp.doctor": "stethoscope",
        "mcp.add_server": "plus.circle",
        "mcp.settings": "gearshape",
        "browser.extension_settings": "puzzlepiece.extension",
        "browser.copy_active_tab_url": "link",
        "browser.copy_active_tab_markdown": "doc.richtext",
        "browser.ask_ai_about_tab": "sparkles",
        "browser.install_native_host": "arrow.down.circle",
        "studio.theme_studio": "paintpalette",
        "studio.widgets": "square.grid.2x2",
        "studio.backup_now": "lock.doc",
        "studio.byo_sync_now": "folder.badge.gearshape",
        "studio.e2ee_settings": "key.icloud",
        "migrator.open": "arrow.down.doc",
    ]

    /// The symbol for a command family, by the id's namespace, when a newer core sends an id this
    /// app has no entry for yet: a row then still shows what kind of thing it is, never a bare ⌘.
    static let byNamespace: [String: String] = [
        "window": "macwindow",
        "store": "bag",
        "snippets": "text.quote",
        "quicklinks": "link",
        "clipboard": "doc.on.clipboard",
        "calendar": "calendar",
        "files": "folder",
        "system": "gearshape",
        "flash": "bolt",
        "timers": "timer",
        "audio": "speaker.wave.2",
        "network": "network",
        "net": "network",
        "dev": "chevron.left.forwardslash.chevron.right",
        "text": "textformat",
        "tool": "wrench.and.screwdriver",
        "capture": "camera.viewfinder",
        "screenshots": "photo.on.rectangle",
        "browsers": "globe",
        "browser": "puzzlepiece.extension",
        "security": "lock.shield",
        "plugins": "puzzlepiece.extension",
        "media": "music.note",
        "notes": "note.text",
        "reminders": "checklist",
        "contacts": "person.crop.circle",
        "navigation": "macwindow.on.rectangle",
        "processes": "cpu",
        "emoji": "face.smiling",
        "calculator": "equal.square",
        "focus": "target",
        "dictation": "waveform",
        "ai": "sparkles",
        "mcp": "server.rack",
        "studio": "paintpalette",
        "migrator": "arrow.down.doc",
    ]

    /// One symbol per non-command row icon key (audio transports, timer/pomodoro/keep-awake states, text actions, window commands).
    public static let byRowIconKey: [String: String] = [
        "projects.loading": "hourglass",
        "obsidian.loading": "hourglass",
        "obsidian.daily": "calendar",
        "obsidian.create": "square.and.pencil",
        "obsidian.access": "lock.shield",
        "browsers.loading": "hourglass",
        "browsers.access": "lock",
        "browsers.allow": "lock.open",
        "browsers.denied": "lock.slash",
        "audio.built_in": "laptopcomputer",
        "audio.usb": "cable.connector",
        "audio.bluetooth": "airpodspro",
        "audio.airplay": "airplayaudio",
        "audio.display": "display",
        "audio.virtual": "waveform",
        "audio.aggregate": "square.stack.3d.up",
        "audio.other": "speaker.wave.2",
        "audio.unknown": "speaker.wave.2",
        "timers.timer": "timer",
        "timers.focus": "brain.head.profile",
        "timers.break": "cup.and.saucer",
        "timers.keep_awake": "cup.and.saucer.fill",
        "ssh.host": "network",
        "dev_tester.cron": "timer",
        "dev_tester.regex": "curlybraces",
        "text.case": "textformat",
        "text.trim": "scissors",
        "text.sort": "arrow.up.arrow.down",
        "text.count": "number",
        "text.json": "curlybraces",
        "text.base64": "textformat.abc",
        "text.url": "link",
        "text.jwt": "key",
        "text.hash": "number",
        // Window management commands
        "left_half": "rectangle.lefthalf.filled",
        "right_half": "rectangle.righthalf.filled",
        "top_half": "rectangle.tophalf.filled",
        "bottom_half": "rectangle.bottomhalf.filled",
        "top_left_quarter": "rectangle.inset.topleft.filled",
        "top_right_quarter": "rectangle.inset.topright.filled",
        "bottom_left_quarter": "rectangle.inset.bottomleft.filled",
        "bottom_right_quarter": "rectangle.inset.bottomright.filled",
        "first_third": "rectangle.split.3x1",
        "center_third": "rectangle.split.3x1",
        "last_third": "rectangle.split.3x1",
        "first_two_thirds": "rectangle.split.3x1",
        "last_two_thirds": "rectangle.split.3x1",
        "maximize": "macwindow",
        "center": "macwindow",
        "next_display": "display.2",
        "previous_display": "display.2",
        "restore": "arrow.uturn.backward",
        "custom": "macwindow",
        "layout": "rectangle.3.group",
        // Developer tools generator rows
        "devtools.random": "number",
        "devtools.coin": "circle.lefthalf.filled",
        "devtools.dice": "die.face.5",
        "devtools.password": "key.horizontal",
        // Shell & packages
        "shell.status": "terminal",
        "shell.history": "clock.arrow.circlepath",
        "packages.search": "shippingbox",
        "packages.upgrade_all": "arrow.up.circle",
        "packages.formula": "shippingbox",
        "packages.cask": "macwindow",
        // Password managers
        "passwords.onepassword": "key.fill",
        "passwords.bitwarden": "lock.shield",
        "passwords.lock": "lock.fill",
        "passwords.item": "key",
        "passwords.status": "exclamationmark.circle",
        "otp.account": "lock.shield",
        "otp.code": "key.fill",
        // System monitor, IP, Speed Test, Bluetooth, Wi-Fi
        "monitor.cpu": "cpu",
        "monitor.memory": "memorychip",
        "monitor.disk": "internaldrive",
        "monitor.battery": "battery.75percent",
        "monitor.battery.charging": "battery.100percent.bolt",
        "monitor.network": "arrow.up.arrow.down",
        "ip.address": "network",
        "ip.router": "wifi.router",
        "bluetooth.headphones": "headphones",
        "bluetooth.speaker": "hifispeaker",
        "bluetooth.keyboard": "keyboard",
        "bluetooth.mouse": "computermouse",
        "bluetooth.gamepad": "gamecontroller",
        "bluetooth.phone": "iphone",
        "bluetooth.computer": "desktopcomputer",
        "bluetooth.watch": "applewatch",
        "bluetooth.other": "dot.radiowaves.left.and.right",
        "wifi.power": "power",
        "wifi.access": "location",
        "wifi.signal.1": "wifi",
        "wifi.signal.2": "wifi",
        "wifi.signal.3": "wifi",
        "contacts.email": "envelope",
        "contacts.phone": "phone",
        "calendar.meeting": "video.fill",
        "calendar.event": "calendar",
        "reminders.open": "circle",
        "reminders.completed": "checkmark.circle",
        "reminders.add": "plus.circle",
        "app_notes.note": "note.text",
        "app_notes.locked": "lock",
        "app_notes.create": "square.and.pencil",
        "notes.new": "square.and.pencil",
        "notes.pinned": "pin.fill",
        "notes.note": "note.text",
        "tasks.add": "plus.circle",
        "tasks.open": "circle",
        "tasks.done": "checkmark.circle.fill",
        "tasks.window": "macwindow.on.rectangle",
        "flash.update_ready": "arrow.down.circle.fill",
    ]

    /// Drawn when a name is missing from the symbol set of this macOS, or the core sends an icon
    /// key this app has no symbol for.
    public static let fallbackSymbol = "command"
    /// The release-notes command's icon key.
    public static let whatsNewIconKey = "flash.whats_new"
    /// The staged-update home row's icon key.
    public static let updateReadyIconKey = "flash.update_ready"
    public static let quicklinkSymbol = "link"
    public static let calculatorSymbol = "equal.square"
    public static let pluginSymbol = "puzzlepiece.extension"
    public static let scriptSymbol = "terminal"
    public static let settingsPaneSymbol = "gearshape"
    public static let appleShortcutSymbol = "square.2.layers.3d"
    public static let processSymbol = "cpu"

    private static let systemSettingsBundleID = "com.apple.systempreferences"
    private static let shortcutsBundleID = "com.apple.shortcuts"
    @MainActor private static var bundleIcons: [String: NSImage?] = [:]

    /// Returns the cached macOS system app icon for a settings pane or Apple Shortcut row, or nil
    /// for every other row kind (or when the system app cannot be located).
    @MainActor
    public static func systemAppIcon(for kind: UInt16) -> NSImage? {
        let bundleID: String
        switch kind {
        case ResultRow.settingsPaneKind: bundleID = systemSettingsBundleID
        case ResultRow.appleShortcutKind: bundleID = shortcutsBundleID
        default: return nil
        }
        if let cached = bundleIcons[bundleID] {
            return cached
        }
        let icon: NSImage?
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            icon = NSWorkspace.shared.icon(forFile: url.path(percentEncoded: false))
        } else {
            icon = nil
        }
        bundleIcons[bundleID] = icon
        return icon
    }

    /// The symbol of a command or row by its icon key.
    /// The symbol this app chose for exactly this icon key, without the namespace fallback; the
    /// tests hold every core command to having one.
    public static func ownSymbol(forIconKey key: String) -> String? {
        byIconKey[key] ?? byRowIconKey[key]
    }

    public static func symbol(forIconKey key: String) -> String {
        if let exact = ownSymbol(forIconKey: key) {
            return exact
        }
        let namespace = key.split(separator: ".", maxSplits: 1).first.map(String.init) ?? key
        return byNamespace[namespace] ?? fallbackSymbol
    }

    /// The symbol of a non-app row; nil for apps, whose icons come from the icon cache.
    public static func symbol(for row: ResultRow) -> String? {
        switch row.kind {
        case ResultRow.commandKind: return symbol(forIconKey: row.iconKey)
        case ResultRow.quicklinkKind: return quicklinkSymbol
        case ResultRow.calcKind: return calculatorSymbol
        case ResultRow.pluginKind, ResultRow.pluginItemKind: return pluginSymbol
        case ResultRow.scriptKind: return scriptSymbol
        case ResultRow.settingsPaneKind: return settingsPaneSymbol
        case ResultRow.appleShortcutKind: return appleShortcutSymbol
        case ResultRow.processKind: return row.iconKey.isEmpty ? processSymbol : nil
        case ResultRow.windowKind: return row.iconKey.isEmpty ? "macwindow" : nil
        case ResultRow.menuItemKind: return row.iconKey.isEmpty ? "menubar.rectangle" : nil
        case ResultRow.fileSelectionKind: return "doc.on.doc"
        case ResultRow.tabKind: return row.iconKey.isEmpty ? "globe" : nil
        case ResultRow.trackKind: return row.iconKey.isEmpty ? "music.note" : nil
        case ResultRow.webPageKind: return "globe"
        case ResultRow.bookmarkKind: return "bookmark"
        case ResultRow.screenshotKind: return "photo"
        case ResultRow.calendarEventKind:
            return row.iconKey.isEmpty ? "calendar" : symbol(forIconKey: row.iconKey)
        case ResultRow.contactKind, ResultRow.reminderKind, ResultRow.appNoteKind,
            ResultRow.flashNoteKind, ResultRow.flashTaskKind:
            return symbol(forIconKey: row.iconKey)
        case ResultRow.emojiKind:
            return "face.smiling"
        case ResultRow.bangKind:
            return "bolt.fill"
        case ResultRow.gitRepoKind:
            return "folder.badge.gearshape"
        case ResultRow.sshHostKind, ResultRow.devTesterKind:
            return symbol(forIconKey: row.iconKey)
        case ResultRow.lookupKind, ResultRow.passwordItemKind:
            return symbol(forIconKey: row.iconKey)
        case ResultRow.outputLineKind: return row.iconKey.isEmpty ? nil : symbol(forIconKey: row.iconKey)
        case ResultRow.packageKind: return symbol(forIconKey: row.iconKey)
        case ResultRow.systemStatKind, ResultRow.ipAddressKind, ResultRow.speedResultKind,
            ResultRow.bluetoothDeviceKind, ResultRow.wifiNetworkKind:
            return symbol(forIconKey: row.iconKey)
        case ResultRow.audioDeviceKind, ResultRow.timerKind, ResultRow.textActionKind, ResultRow.generatorKind:
            return symbol(forIconKey: row.iconKey)
        case ResultRow.colorKind:
            return fallbackSymbol
        case ResultRow.appKind: return nil
        default: return fallbackSymbol
        }
    }

    /// One image per symbol: resolving a symbol by name on every show of a list of commands cost
    /// more than the rest of the row. The set is the commands' few symbols, so it stays small.
    @MainActor private static var images: [String: NSImage] = [:]
    @MainActor private static var describedImages: [String: NSImage] = [:]

    /// The image for `symbol`, falling back to the generic command symbol.
    @MainActor
    public static func image(symbol: String, description: String) -> NSImage? {
        let key = "\(symbol)\0\(description)"
        if let cached = describedImages[key] {
            return cached
        }
        let base: NSImage
        if let cached = images[symbol] {
            base = cached
        } else if let made = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            ?? NSImage(systemSymbolName: fallbackSymbol, accessibilityDescription: nil)
        {
            images[symbol] = made
            base = made
        } else {
            return nil
        }
        // The cached image is never changed: each distinct (symbol, description) pair keeps one copy.
        let image = base.copy() as? NSImage ?? base
        image.accessibilityDescription = description
        describedImages[key] = image
        return image
    }
}

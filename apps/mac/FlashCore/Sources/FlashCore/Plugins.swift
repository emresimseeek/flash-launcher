import CFlash
import Foundation

/// Where an installed plugin stands; same numbers as `FlashPluginState`.
public enum PluginState: Sendable, Equatable {
    /// Approved and on; it runs when needed.
    case ready
    /// Turned off by the user (`[plugins] disabled`).
    case off
    /// Stopped after repeated crashes; turning it on again retries.
    case crashed
    /// The folder no longer matches its approved contents: install it again to approve them.
    case changed
    /// plugin.json is missing, broken or refused; `detail` names the field. Also any state a newer
    /// core adds, which this app cannot run either.
    case invalid
    /// A Node plugin, and no Node.js was found.
    case noNode
    /// Node.js older than 24.12; `detail` holds the version found.
    case oldNode
    /// It needs a newer plugin API than this Flash has; `detail` holds the API it asks for.
    case needsNewerFlash
    /// An exec plugin that names no program for this OS.
    case noBuildForOS
    /// Another folder with the same plugin id came first.
    case duplicate
    /// plugin.json is not read yet: only `folder` and `detail` are set, and `.pluginsChanged`
    /// follows once it is.
    case loading
    /// A sandboxed plugin's compiled code cache is being built on first run.
    case preparing
    /// The `flash-box` helper is unavailable, so this sandboxed plugin cannot run.
    case noBox
    /// A required setting has no value; Enter answers `.openPluginSettings`.
    case needsSetup
    /// `platforms` leaves out this OS; `detail` names the OS it is made for.
    case otherOS
    /// Its files are being fetched and verified from the store.
    case downloading
    /// The store revoked this plugin for safety; it never runs.
    case revoked
    /// A Create Plugin dev folder failed to start in developer mode; `detail` holds the error's first line.
    case startFailed

    init(raw: UInt32) {
        self =
            switch raw {
            case FLASH_PLUGIN_STATE_READY.rawValue: .ready
            case FLASH_PLUGIN_STATE_OFF.rawValue: .off
            case FLASH_PLUGIN_STATE_CRASHED.rawValue: .crashed
            case FLASH_PLUGIN_STATE_CHANGED.rawValue: .changed
            case FLASH_PLUGIN_STATE_NO_NODE.rawValue: .noNode
            case FLASH_PLUGIN_STATE_OLD_NODE.rawValue: .oldNode
            case FLASH_PLUGIN_STATE_NEEDS_NEWER_FLASH.rawValue: .needsNewerFlash
            case FLASH_PLUGIN_STATE_NO_BUILD_FOR_OS.rawValue: .noBuildForOS
            case FLASH_PLUGIN_STATE_DUPLICATE.rawValue: .duplicate
            case FLASH_PLUGIN_STATE_LOADING.rawValue: .loading
            case FLASH_PLUGIN_STATE_PREPARING.rawValue: .preparing
            case FLASH_PLUGIN_STATE_NO_BOX.rawValue: .noBox
            case FLASH_PLUGIN_STATE_NEEDS_SETUP.rawValue: .needsSetup
            case FLASH_PLUGIN_STATE_OTHER_OS.rawValue: .otherOS
            case FLASH_PLUGIN_STATE_DOWNLOADING.rawValue: .downloading
            case FLASH_PLUGIN_STATE_REVOKED.rawValue: .revoked
            case FLASH_PLUGIN_STATE_START_FAILED.rawValue: .startFailed
            default: .invalid
            }
    }
}

/// One `[plugins] local` entry with its state, as the core lists it.
public struct InstalledPlugin: Sendable, Equatable {
    public let state: PluginState
    /// A process of it is alive now.
    public let isRunning: Bool
    /// True when this entry is a script command folder rather than a plugin.
    public let isScripts: Bool
    /// True when this entry is a sandboxed box plugin (`[plugins] box`).
    public let isBox: Bool
    /// True when this plugin was installed from a git URL into Flash's own folder.
    public let isGit: Bool
    /// True when this plugin was installed from the Flash Store.
    public let isStore: Bool
    /// True when `plugin.json` declares a `menuBar` item.
    public let hasMenuBar: Bool
    /// True when the user enabled the menu-bar item (`[plugins] menu_bar`).
    public let menuBarOn: Bool
    /// True when `plugin.json` declares selection input.
    public let inputSelection: Bool
    /// True when `plugin.json` declares clipboard-history input.
    public let inputClipboard: Bool
    /// True when `[plugins] input` allows invoke-time input.
    public let inputAllowed: Bool
    /// True when created by Create Plugin (`[plugins] dev`).
    public let isDev: Bool
    /// True when the manifest declares an `oauth` sign-in block.
    public let hasSignIn: Bool
    /// True when the manifest declares `instant: true` for zero-Enter keyword activation.
    public let isInstant: Bool
    /// Responsive window preset declared in `plugin.json`.
    public let windowPreset: WindowPreset
    /// `author/name` or `scripts/<slug>`; empty while `.loading`.
    public let id: String
    public let name: String
    /// Empty when it has none or another plugin came first with it.
    public let keyword: String
    public let description: String
    /// Absolute, in the core's spelling.
    public let folder: String
    /// The absolute path of its PNG icon; empty when it has none.
    public let iconPath: String
    /// The core's words for its state, for a status line or a row; empty when `.ready`.
    public let detail: String
    /// Version from `plugin.json`; empty for scripts or while `.loading`.
    public let version: String
    /// Author from `plugin.json`; empty when absent.
    public let author: String
    /// Git repository URL when `isGit` is true; empty otherwise.
    public let source: String

    /// A plugin made by hand, for app tests whose core is a fake.
    public init(
        state: PluginState, isRunning: Bool = false, isScripts: Bool = false, isBox: Bool = false,
        isGit: Bool = false, isStore: Bool = false, hasMenuBar: Bool = false, menuBarOn: Bool = false,
        inputSelection: Bool = false, inputClipboard: Bool = false, inputAllowed: Bool = false,
        isDev: Bool = false, hasSignIn: Bool = false, isInstant: Bool = false,
        windowPreset: WindowPreset = .default, id: String = "", name: String = "",
        keyword: String = "", description: String = "", folder: String = "", iconPath: String = "",
        detail: String = "", version: String = "", author: String = "", source: String = ""
    ) {
        self.state = state
        self.isRunning = isRunning
        self.isScripts = isScripts
        self.isBox = isBox
        self.isGit = isGit
        self.isStore = isStore
        self.hasMenuBar = hasMenuBar
        self.menuBarOn = menuBarOn
        self.inputSelection = inputSelection
        self.inputClipboard = inputClipboard
        self.inputAllowed = inputAllowed
        self.isDev = isDev
        self.hasSignIn = hasSignIn
        self.isInstant = isInstant
        self.windowPreset = windowPreset
        self.id = id
        self.name = name
        self.keyword = keyword
        self.description = description
        self.folder = folder
        self.iconPath = iconPath
        self.detail = detail
        self.version = version
        self.author = author
        self.source = source
    }
}

extension Core {
    /// Installs the plugin folder `folder` (absolute) and approves its current contents; installing
    /// it again approves a changed folder. It returns once config.toml is written, and
    /// `.pluginsChanged` follows. It blocks while it hashes the whole folder (up to 256 MiB), so
    /// never call it on the main thread.
    ///
    /// A folder without plugin.json throws `.notFound`. A broken or refused plugin.json, a link
    /// that leaves the folder, an id or keyword another plugin has and more than 64 plugins throw
    /// `.invalidArgument`, whose message names the field or the rule; an unreadable folder throws
    /// `.io`.
    public func installPlugin(folder: URL) throws(FlashError) {
        var path = folder.path(percentEncoded: false)
        try path.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_install(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Installs the sandboxed box plugin folder `folder` (absolute) and pins its hash under `[plugins] box`.
    /// Blocks while it hashes the folder, so never call it on the main thread.
    public func installBoxPlugin(folder: URL) throws(FlashError) {
        var path = folder.path(percentEncoded: false)
        try path.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_install_box(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Installs the script command folder `folder` (absolute) and pins its hash under `[plugins] scripts`.
    /// Blocks while it hashes the folder, so never call it on the main thread.
    public func installScripts(folder: URL) throws(FlashError) {
        var path = folder.path(percentEncoded: false)
        try path.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_scripts_install(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Removes the installed plugin `id` and stops its process; its own folder is never touched,
    /// and its data folder goes once the process is gone. `.pluginsChanged` follows. An id that is
    /// not installed throws `.notFound`.
    public func removePlugin(_ id: String) throws(FlashError) {
        var id = id
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_remove(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Turns the installed plugin `id` on (which also clears a stop after repeated crashes) or off
    /// (which stops its process). `.pluginsChanged` follows. An id that is not installed throws
    /// `.notFound`.
    public func setPluginEnabled(_ id: String, _ isEnabled: Bool) throws(FlashError) {
        var id = id
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_set_enabled(handle, bytes.baseAddress, bytes.count, isEnabled ? 1 : 0, $0) }
        }
    }

    /// Every `[plugins] local` entry in file order, with its state. It reads the core's memory only
    /// and records nothing, so it may run on any thread.
    public func plugins() throws(FlashError) -> [InstalledPlugin] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_plugin_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_PLUGINS.rawValue, minimumRecordSize: MemoryLayout<FlashPluginRecord>.size
        ) { (list) throws(FlashError) in
            var out: [InstalledPlugin] = []
            out.reserveCapacity(list.count)
            let hasV2 = Int(list.header.record_size) >= MemoryLayout<FlashPluginRecordV2>.size
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashPluginRecord.self)
                var version = ""
                var author = ""
                var source = ""
                if hasV2 {
                    let v2 = list.record(index, as: FlashPluginRecordV2.self)
                    version = try list.text(v2.version)
                    author = try list.text(v2.author)
                    source = try list.text(v2.source)
                }
                let windowPreset: WindowPreset =
                    if raw.flags & UInt32(FLASH_PLUGIN_FLAG_WINDOW_BROWSER) != 0 {
                        .browser
                    } else if raw.flags & UInt32(FLASH_PLUGIN_FLAG_WINDOW_STUDIO) != 0 {
                        .studio
                    } else {
                        .default
                    }
                out.append(
                    InstalledPlugin(
                        state: PluginState(raw: raw.state),
                        isRunning: raw.flags & UInt32(FLASH_PLUGIN_FLAG_RUNNING) != 0,
                        isScripts: raw.flags & UInt32(FLASH_PLUGIN_FLAG_SCRIPTS) != 0,
                        isBox: raw.flags & UInt32(FLASH_PLUGIN_FLAG_BOX) != 0,
                        isGit: raw.flags & UInt32(FLASH_PLUGIN_FLAG_GIT) != 0,
                        isStore: raw.flags & UInt32(FLASH_PLUGIN_FLAG_STORE) != 0,
                        hasMenuBar: raw.flags & UInt32(FLASH_PLUGIN_FLAG_MENU_BAR) != 0,
                        menuBarOn: raw.flags & UInt32(FLASH_PLUGIN_FLAG_MENU_BAR_ON) != 0,
                        inputSelection: raw.flags & UInt32(FLASH_PLUGIN_FLAG_INPUT_SELECTION) != 0,
                        inputClipboard: raw.flags & UInt32(FLASH_PLUGIN_FLAG_INPUT_CLIPBOARD) != 0,
                        inputAllowed: raw.flags & UInt32(FLASH_PLUGIN_FLAG_INPUT_ALLOWED) != 0,
                        isDev: raw.flags & UInt32(FLASH_PLUGIN_FLAG_DEV) != 0,
                        hasSignIn: raw.flags & UInt32(FLASH_PLUGIN_FLAG_SIGN_IN) != 0,
                        isInstant: raw.flags & UInt32(FLASH_PLUGIN_FLAG_INSTANT) != 0,
                        windowPreset: windowPreset,
                        id: try list.text(raw.id), name: try list.text(raw.name), keyword: try list.text(raw.keyword),
                        description: try list.text(raw.description), folder: try list.text(raw.folder),
                        iconPath: try list.text(raw.icon_path), detail: try list.text(raw.detail),
                        version: version, author: author, source: source))
            }
            return out
        }
    }
}

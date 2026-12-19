import AppKit
import FlashCore

/// Helpers and AppKit menu builder for Flash's menu bar item.
public enum MenuContent {
    /// Characters of the latest clip shown in the native menu item title.
    static let previewMaxChars: Int = 40

    static func singleLinePreview(_ text: String) -> String {
        let compact = text.split(whereSeparator: \.isNewline).joined(separator: " ")
        if compact.count <= previewMaxChars {
            return compact
        }
        return String(compact.prefix(previewMaxChars)) + "\u{2026}"
    }

    /// Plugins that can be removed from the menu: excludes loading entries (empty id) and
    /// duplicates, so every submenu item has a unique id.
    static func removablePlugins(_ plugins: [InstalledPlugin]) -> [InstalledPlugin] {
        plugins.filter { !$0.id.isEmpty && $0.state != .duplicate }
    }
}

/// Closure box stored in `NSMenuItem.representedObject`.
@MainActor
final class MenuActionBox: NSObject {
    let run: @MainActor () -> Void

    init(_ run: @escaping @MainActor () -> Void) {
        self.run = run
    }
}

/// Owns the main menu bar `NSStatusItem` and populates its `NSMenu` lazily when opened so idle
/// launch pays zero SwiftUI / CoreSVG overhead for the 60+ menu symbols.
@MainActor
public final class MainMenuBarController: NSObject, NSMenuDelegate {
    let model: AppModel
    private let actionsProvider: @MainActor () -> MenuActions?
    private var statusItem: NSStatusItem?
    private var visibilityObservation: NSKeyValueObservation?
    private let rootMenu = NSMenu()
    private let toolsSubmenu = NSMenu()
    private var isMenuOpen = false
    private var cachedActions: MenuActions?

    public init(model: AppModel, actionsProvider: @escaping @MainActor () -> MenuActions?) {
        self.model = model
        self.actionsProvider = actionsProvider
        super.init()
        rootMenu.autoenablesItems = false
        rootMenu.delegate = self
        toolsSubmenu.autoenablesItems = false
        toolsSubmenu.delegate = self
    }

    public func install() {
        guard statusItem == nil else { return }
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.behavior = .removalAllowed
        item.autosaveName = "app.flashlauncher.flash.menubar"
        if let button = item.button {
            let label = model.releaseChannel.displayName
            if let mark = FlashMark.menuBarImage(nightly: model.releaseChannel.isNightly) {
                button.image = mark
            } else {
                button.image = NSImage(systemSymbolName: "command", accessibilityDescription: label)
            }
            button.toolTip = label
            button.setAccessibilityLabel(label)
        }
        item.menu = rootMenu
        item.isVisible = model.isMenuBarInserted
        statusItem = item
        visibilityObservation = item.observe(\.isVisible, options: [.new]) { [weak self] observed, _ in
            let visible = observed.isVisible
            Task { @MainActor [weak self] in
                guard let self, self.model.isMenuBarInserted != visible else { return }
                self.model.isMenuBarInserted = visible
            }
        }
        model.onMenuBarInsertedChanged = { [weak self] inserted in
            self?.setVisible(inserted)
        }
    }

    public func setVisible(_ visible: Bool) {
        guard let item = statusItem, item.isVisible != visible else { return }
        item.isVisible = visible
    }

    public func teardown() {
        model.onMenuBarInsertedChanged = nil
        visibilityObservation?.invalidate()
        visibilityObservation = nil
        rootMenu.removeAllItems()
        toolsSubmenu.removeAllItems()
        if let item = statusItem {
            NSStatusBar.system.removeStatusItem(item)
            statusItem = nil
        }
    }

    // MARK: NSMenuDelegate

    public func menuWillOpen(_ menu: NSMenu) {
        if menu === rootMenu {
            isMenuOpen = true
        }
    }

    public func menuDidClose(_ menu: NSMenu) {
        guard menu === rootMenu else { return }
        isMenuOpen = false
        // Clear items after the selected action dispatches so menu symbols stay out of idle RAM.
        DispatchQueue.main.async { [weak self] in
            guard let self, !self.isMenuOpen else { return }
            self.rootMenu.removeAllItems()
            self.toolsSubmenu.removeAllItems()
            self.cachedActions = nil
        }
    }

    public func menuNeedsUpdate(_ menu: NSMenu) {
        guard let actions = cachedActions ?? actionsProvider() else { return }
        cachedActions = actions
        if menu === rootMenu {
            populateRootMenu(menu, actions: actions)
        } else if menu === toolsSubmenu {
            populateToolsMenu(menu, actions: actions)
        }
    }

    /// Populates a root menu on demand (also callable directly from unit tests).
    public func populateRootMenu(_ menu: NSMenu, actions: MenuActions) {
        menu.removeAllItems()
        appendLaunchSection(to: menu, actions: actions)
        menu.addItem(.separator())
        appendScopesSection(to: menu, actions: actions)
        menu.addItem(.separator())
        appendCommunitySection(to: menu)
        menu.addItem(.separator())
        appendAppSection(to: menu, actions: actions)
        menu.addItem(.separator())
        menu.addItem(actionItem("Reveal Logs", symbol: "folder", action: actions.openLogFolder))
        menu.addItem(
            actionItem(
                "Quit Flash", symbol: "power", keyEquivalent: "q", modifiers: [.command], action: actions.quit))
    }

    @objc func invokeItem(_ sender: NSMenuItem) {
        (sender.representedObject as? MenuActionBox)?.run()
    }

    // MARK: Launch, status and alerts

    private func appendLaunchSection(to menu: NSMenu, actions: MenuActions) {
        // The launcher hotkey is global and user-chosen, so it goes in the title rather than a key
        // equivalent, which would claim a second, menu-local binding.
        let openTitle = model.hotkeyDisplay.map { "Open Flash (\($0))" } ?? "Open Flash"
        menu.addItem(actionItem(openTitle, symbol: "bolt.fill", action: actions.open))
        if model.releaseChannel.isNightly {
            menu.addItem(infoItem(nightlyLine))
        }
        if model.startErrorKind == .databaseTooNew && !model.releaseChannel.isNightly {
            menu.addItem(
                actionItem(
                    "Switch to Nightly to Recover\u{2026}", symbol: "arrow.triangle.2.circlepath.circle.fill",
                    action: actions.switchToNightlyRecovery))
        }
        if let ready = model.updateState.readyUpdate {
            let installTitle =
                ready.isChannelSwitch
                ? "\(ready.installButtonTitle) & Restart"
                : "Install Update & Restart (\(ready.shortLabel))"
            menu.addItem(
                actionItem(
                    installTitle, symbol: "arrow.down.circle.fill",
                    action: actions.installUpdate))
            if !ready.releaseNotes.isEmpty {
                menu.addItem(actionItem("View Update Notes", symbol: "doc.text", action: actions.openUpdateNotes))
            }
        }
        if let timer = model.activeTimer {
            menu.addItem(infoItem("\(timer.title) \u{00B7} \(timer.remainingText)"))
            menu.addItem(
                actionItem(
                    "\(timer.primaryVerb) Timer", symbol: timer.isRunning ? "pause.fill" : "play.fill",
                    action: { actions.toggleActiveTimer(timer.id) }))
        }
        for item in alertItems {
            if let row = alertMenuItem(item, actions: actions) {
                menu.addItem(row)
            }
        }
    }

    private var nightlyLine: String {
        let commit = model.buildCommit.map { " (\($0))" } ?? ""
        return "Flash Nightly\(commit) \u{00B7} Pre-release"
    }

    /// The model's attention lines; plugin management lives under Tools instead.
    private var alertItems: [MenuItem] {
        model.menuItems.filter { item in
            switch item {
            case .permission, .filesAccess, .automation, .accountAttention, .status, .note:
                return true
            case .open, .expandSnippets, .welcome, .settings, .localPlugins, .openLogFolder, .quit:
                return false
            }
        }
    }

    private func alertMenuItem(_ item: MenuItem, actions: MenuActions) -> NSMenuItem? {
        switch item {
        case .permission:
            return actionItem(
                "Grant Snippet Permissions\u{2026}", symbol: "exclamationmark.triangle.fill",
                action: actions.permission)
        case .filesAccess:
            return actionItem(
                "Allow Full Disk Access\u{2026}", symbol: "exclamationmark.triangle.fill",
                action: actions.filesSettings)
        case .automation:
            return actionItem(
                "Allow Automation\u{2026}", symbol: "exclamationmark.triangle.fill",
                action: actions.appActionsSettings)
        case .accountAttention:
            return actionItem(
                item.title, symbol: "exclamationmark.triangle.fill", action: actions.accountSettings)
        case .status(let text), .note(let text):
            return infoItem(text)
        default:
            return nil
        }
    }

    // MARK: Scopes and tools

    private func appendScopesSection(to menu: NSMenu, actions: MenuActions) {
        menu.addItem(
            actionItem("Clipboard History", symbol: "doc.on.clipboard") { actions.openScope("clipboard") })
        menu.addItem(actionItem("Search Files", symbol: "magnifyingglass") { actions.openScope("files") })
        menu.addItem(actionItem("Quicklinks", symbol: "link") { actions.openScope("quicklinks") })
        if let clip = model.latestClipboardText, !clip.isEmpty {
            menu.addItem(
                actionItem("Copy \u{201C}\(MenuContent.singleLinePreview(clip))\u{201D}", symbol: "doc.on.doc") {
                    actions.copyLatestClipboard(clip)
                })
        }
        // Top level because it is a core launcher switch, and the real-app UI suite presses it
        // from the menu's first level through AX.
        let expandOn = model.isExpandOn
        menu.addItem(
            toggleItem("Expand Snippets", symbol: "text.insert", isOn: expandOn) {
                actions.setExpand(!expandOn)
            })
        toolsSubmenu.removeAllItems()
        let toolsItem = NSMenuItem(title: "Tools", action: nil, keyEquivalent: "")
        toolsItem.image = symbolImage("wrench.and.screwdriver")
        toolsItem.submenu = toolsSubmenu
        menu.addItem(toolsItem)
    }

    // MARK: Community, app and updates

    private func appendCommunitySection(to menu: NSMenu) {
        let star = actionItem("Star on GitHub", symbol: "star.fill") { FlashProject.openRepository() }
        star.setAccessibilityIdentifier("flash.menu.github-star")
        menu.addItem(star)
        menu.addItem(actionItem("Documentation", symbol: "book") { FlashProject.openDocumentation() })
        menu.addItem(
            actionItem("Report an Issue\u{2026}", symbol: "exclamationmark.bubble") {
                FlashProject.openIssues()
            })
    }

    private func appendAppSection(to menu: NSMenu, actions: MenuActions) {
        menu.addItem(actionItem("What's New in Flash", symbol: "sparkles", action: actions.openWhatsNew))
        if model.updateState.readyUpdate == nil {
            menu.addItem(
                actionItem(updateMenuTitle, symbol: "arrow.triangle.2.circlepath", action: actions.checkForUpdates))
        }
        menu.addItem(actionItem("Welcome to Flash\u{2026}", symbol: "hand.wave", action: actions.welcome))
        menu.addItem(
            actionItem(
                "Settings\u{2026}", symbol: "gearshape", keyEquivalent: ",", modifiers: [.command],
                action: actions.settings))
    }

    private var updateMenuTitle: String {
        switch model.updateState {
        case .checking: "Checking for Updates\u{2026}"
        case .downloading(let version): "Downloading \(version)\u{2026}"
        case .ready(let update):
            update.isChannelSwitch ? update.installButtonTitle : "Update Ready (\(update.shortLabel))"
        case .installing: "Installing Update\u{2026}"
        case .upToDate: "Up to Date \u{2014} Check Again"
        case .failed: "Update Check Failed \u{2014} Retry"
        case .idle: "Check for Updates\u{2026}"
        }
    }

    // MARK: NSMenuItem builders

    func symbolImage(_ name: String?) -> NSImage? {
        guard let name else { return nil }
        let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)
        image?.isTemplate = true
        return image
    }

    func infoItem(_ title: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        return item
    }

    func actionItem(
        _ title: String,
        symbol: String? = nil,
        keyEquivalent: String = "",
        modifiers: NSEvent.ModifierFlags = [],
        action: @escaping @MainActor () -> Void
    ) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: #selector(invokeItem(_:)), keyEquivalent: keyEquivalent)
        item.keyEquivalentModifierMask = modifiers
        item.target = self
        item.representedObject = MenuActionBox(action)
        item.image = symbolImage(symbol)
        return item
    }

    func toggleItem(
        _ title: String,
        symbol: String? = nil,
        isOn: Bool,
        action: @escaping @MainActor () -> Void
    ) -> NSMenuItem {
        let item = actionItem(title, symbol: symbol, action: action)
        item.state = isOn ? .on : .off
        return item
    }

    func submenuItem(
        _ title: String,
        symbol: String? = nil,
        build: (NSMenu) -> Void
    ) -> NSMenuItem {
        let sub = NSMenu(title: title)
        sub.autoenablesItems = false
        build(sub)
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.image = symbolImage(symbol)
        item.submenu = sub
        return item
    }
}

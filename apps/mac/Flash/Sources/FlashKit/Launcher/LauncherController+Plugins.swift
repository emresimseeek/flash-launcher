import AppKit
import FlashCore

// MARK: plugin scope and actions

extension LauncherController {
    func wirePageHostCallbacks() {
        panel.onCancelOperation = { [weak self] in
            self?.dismissActivePageIfPresent() ?? false
        }
        pageHost?.onOverlayDismissed = { [weak self] in
            guard let self, self.isShown else { return }
            self.panel.makeFirstResponder(self.content.field)
        }
        pageHost?.onRequestFocusSearchField = { [weak self] in
            guard let self, self.isShown else { return }
            self.panel.makeFirstResponder(self.content.field)
        }
        pageHost?.onRequestClearSearchField = { [weak self] in
            guard let self else { return }
            if !self.content.field.stringValue.isEmpty {
                self.content.field.stringValue = ""
                self.session.textChanged("")
            }
        }
        pageHost?.onStudioToast = { [weak self] message in
            self?.handlePluginToast(
                PluginToastEvent(
                    plugin: "flash/pdf-tools",
                    style: .success,
                    isHud: false,
                    title: message,
                    icon: "check"
                ))
        }
        pageHost?.onOpenPdfToolsMenu = { [weak self] in
            self?.run(.actions)
        }
        pageHost?.onPdfDocumentStateChange = { [weak self] in
            guard let self else { return }
            self.syncWindowPreset(animate: true)
            self.updateFooter()
        }
        pageHost?.richUI.onFilterSelected = { [weak self] value in
            self?.applyPluginFilter(value)
        }
        pageHost?.richUI.onLoadMore = { [weak self] cursor in
            self?.loadNextPluginPage(cursor)
        }
        pageHost?.onConnectSignIn = { [weak self] pluginID in
            self?.startPluginConnectOAuth(pluginID)
        }
        pageHost?.onConnectSaveToken = { [weak self] pluginID, token in
            self?.savePluginConnectToken(pluginID, token: token)
        }
        pageHost?.onConnectOpenSettings = { [weak self] pluginID in
            guard let self else { return }
            self.hide(.action)
            self.onOpenSettings?(.plugins(id: Self.basePluginId(pluginID), field: "signIn"))
        }
    }

    private func startPluginConnectOAuth(_ pluginID: String) {
        let baseId = Self.basePluginId(pluginID)
        guard let core else {
            pageHost?.showConnectStatus("Core unavailable — open Settings to sign in.")
            return
        }
        do {
            try core.signInPlugin(baseId)
            pageHost?.showConnectStatus("Opening browser to sign in…")
            handlePluginOAuthChanged(baseId)
        } catch {
            pageHost?.showConnectStatus(error.message)
        }
    }

    private func savePluginConnectToken(_ pluginID: String, token: String) {
        let baseId = Self.basePluginId(pluginID)
        guard let core else {
            pageHost?.showConnectStatus("Core unavailable — open Settings to save token.")
            return
        }
        do {
            try core.setPluginSetting(baseId, key: "token", value: token)
            pageHost?.showConnectStatus("Connected — loading workspace…")
            session.textChanged(content.field.stringValue)
            refreshContent()
        } catch {
            pageHost?.showConnectStatus(error.message)
        }
    }

    /// Updates an active in-launcher plugin Connect surface when OAuth state transitions.
    public func handlePluginOAuthChanged(_ pluginID: String) {
        guard isShown, let pageHost, pageHost.isConnectSurfaceActive,
            case .plugin(let activeScopeID) = session.scope,
            Self.basePluginId(activeScopeID) == Self.basePluginId(pluginID),
            let core
        else { return }
        guard let record = try? core.pluginOAuth(plugin: Self.basePluginId(pluginID)) else { return }
        if record.state == .signedIn {
            pageHost.showConnectStatus("Signed in — loading workspace…")
            session.textChanged(content.field.stringValue)
            refreshContent()
            return
        }
        if record.state == .inBrowser || record.state == .codeShown,
            let url = URL(string: record.openURL),
            let scheme = url.scheme?.lowercased(),
            scheme == "https" || scheme == "http"
        {
            AccountModel.liveOpenURL(url)
            pageHost.showConnectStatus("Finish sign-in in your browser — Flash updates automatically.")
            return
        }
        switch record.reason {
        case .clientIdMissing, .unavailable:
            pageHost.showConnectStatus(
                "OAuth isn't configured on this build — press Tab to paste an integration token below.",
                focusToken: true
            )
        case .offline:
            pageHost.showConnectStatus("No internet connection. Try again when online.")
        case .declined:
            pageHost.showConnectStatus("Sign-in cancelled. Press ↵ to try again.")
        case .timedOut, .codeExpired:
            pageHost.showConnectStatus("Sign-in timed out. Press ↵ to try again.")
        case .none:
            if record.state == .starting || record.state == .finishing {
                pageHost.showConnectStatus("Connecting…")
            }
        default:
            pageHost.showConnectStatus(
                "Sign-in failed — press Tab to paste an integration token or open Settings.",
                focusToken: true
            )
        }
    }

    @discardableResult
    public func dismissActivePageIfPresent() -> Bool {
        guard let pageHost, pageHost.closeActivePage(in: content) else {
            return false
        }
        if pageHost.activePage == nil, isShown {
            panel.makeFirstResponder(content.field)
        }
        return true
    }

    /// Opens one installed plugin's scope, carrying `text` as its initial query when non-empty.
    public func enterPluginScope(_ id: String, carrying text: String = "") {
        enter(.plugin(id), carrying: text)
        if plugin(id: id)?.menuBarOn == true {
            try? core?.pluginMenuOpened(plugin: Self.basePluginId(id))
        }
    }

    /// Replaces the search field's text in place and searches it; the panel stays open.
    func applyPluginQuery(_ text: String) {
        transientMessage = nil
        content.field.stringValue = text
        session.textChanged(text)
        refreshContent()
    }

    /// Shows a short transient message in the launcher when open, or routes it to a brief
    /// non-activating floating HUD pill when the launcher is hidden so stale tool statuses
    /// never pollute a later `Cmd+Space` open.
    public func showTransientMessage(_ message: String) {
        guard !message.isEmpty else { return }
        guard isShown else {
            showHUD(message)
            return
        }
        transientMessage = message
        refreshContent()
    }

    /// Performs a follow-up action from a plugin's `run` handler, a script command, or the native
    /// calendar page owner (`native.calendar`). A message or a native calendar page arrives in any
    /// scope while the panel is shown; other follow-ups require the matching plugin scope.
    public func performPluginAction(_ action: FlashAction, from pluginID: String) {
        if case .showMessage(let message) = action {
            guard isShown else {
                log.write(.info, "plugin action dropped")
                return
            }
            transientMessage = message
            refreshContent()
            return
        }
        if case .showPage(let plugin, let pageNo) = action, pluginID == "native.calendar" || plugin == "native.calendar"
        {
            guard isShown else {
                log.write(.info, "plugin action dropped")
                return
            }
            pageHost?.showPage(plugin: plugin, pageNo: pageNo, in: content)
            return
        }
        guard isShown,
            let activePlugin = session.scope.plugin,
            Self.basePluginId(activePlugin) == Self.basePluginId(pluginID)
        else {
            log.write(.info, "plugin action dropped")
            return
        }
        switch action {
        case .none, .pending:
            break
        case .showPage(let plugin, let pageNo):
            pageHost?.showPage(plugin: plugin, pageNo: pageNo, in: content)
        case .setQuery(let text):
            applyPluginQuery(text)
        case .openPlugin(let id, let text):
            enterPluginScope(id, carrying: text)
        case .openWebPanel(let url):
            executor?.perform(.openWebPanel(url), row: nil, origin: .panel)
        case .copyText:
            executor?.perform(action, row: nil, origin: .panel)
            handlePluginToast(
                PluginToastEvent(
                    plugin: Self.basePluginId(pluginID),
                    style: .success,
                    isHud: false,
                    title: "Copied to clipboard",
                    icon: "check"
                ))
        default:
            hide(.action)
            executor?.perform(action, row: nil, origin: .panel)
        }
    }

    /// Updates the launcher's copy of the installed plugins; if a plugin scope is open, refreshes
    /// its status line and placeholder in place.
    public func updatePlugins(_ list: [InstalledPlugin]) {
        plugins = list
        guard let id = session.scope.plugin else { return }
        session.pluginStatus = Self.pluginStatusText(for: plugin(id: id))
        content.setPlaceholder("Search \(pluginDisplayName(for: id))")
        if isShown {
            refreshContent()
        }
    }

    /// Strips any `#<commandId>` suffix from a multi-command plugin scope identifier.
    public static func basePluginId(_ id: String) -> String {
        if let hash = id.firstIndex(of: "#") {
            return String(id[..<hash])
        }
        return id
    }

    func plugin(id: String) -> InstalledPlugin? {
        let base = Self.basePluginId(id)
        return plugins.first { $0.id == base }
    }

    /// Matches `<keyword> <remainder>` (at least one space after an exact ready instant plugin keyword)
    /// for zero-Enter scope activation.
    public static func matchInstantPlugin(
        for text: String, plugins: [InstalledPlugin]
    ) -> (plugin: InstalledPlugin, keyword: String, remainder: String)? {
        guard let spaceIdx = text.firstIndex(of: " "), spaceIdx > text.startIndex else {
            return nil
        }
        let prefix = String(text[..<spaceIdx])
        let remainder = String(text[text.index(after: spaceIdx)...])
        guard
            let matched = plugins.first(where: {
                $0.state == .ready && $0.isInstant && !$0.keyword.isEmpty
                    && $0.keyword.caseInsensitiveCompare(prefix) == .orderedSame
            })
        else {
            return nil
        }
        return (matched, prefix, remainder)
    }

    func pluginDisplayName(for id: String) -> String {
        if let name = plugin(id: id)?.name, !name.isEmpty {
            return name
        }
        return id
    }

    /// The status line a plugin scope shows in place of rows when its plugin is not ready; nil when
    /// ready, needing setup, or changed (so the core's interactive "Set Up …" or "Review Changes
    /// for …" row renders in the list and accepts Enter). Uses the core's detail text when present,
    /// falling back to a state phrase.
    public static func pluginStatusText(for plugin: InstalledPlugin?) -> String? {
        guard let plugin else {
            return "This plugin is no longer installed"
        }
        if plugin.state == .ready || plugin.state == .needsSetup || plugin.state == .changed {
            return nil
        }
        if !plugin.detail.isEmpty {
            return plugin.detail
        }
        switch plugin.state {
        case .ready, .needsSetup: return nil
        case .off: return "Turned off"
        case .crashed: return "Stopped after repeated crashes"
        case .changed: return "Changed since it was installed"
        case .invalid: return "This extension's settings file has a problem"
        case .noNode, .oldNode: return "Needs Node.js 24.12 or newer"
        case .needsNewerFlash: return "Needs a newer version of Flash"
        case .noBuildForOS: return "Not built for macOS"
        case .duplicate: return "Another plugin has the same id"
        case .loading: return "Loading…"
        case .preparing: return "Preparing…"
        case .noBox: return "Extensions aren't available right now"
        case .otherOS: return "Not for macOS"
        case .downloading: return "Downloading…"
        case .revoked: return "Removed by the Store for safety"
        case .startFailed: return "Could not start"
        }
    }
}

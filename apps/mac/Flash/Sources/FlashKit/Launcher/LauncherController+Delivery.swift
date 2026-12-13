import AppKit
import FlashCore

extension LauncherController: SearchSessionDelegate {
    public func sessionDidReload(_ session: SearchSession) {
        let arrivalNanoseconds = uptimeNanoseconds()
        // A root query's fast and files blocks often reach main in the same turn; loading both
        // before the fast rows' frame delays the rows the user waits for by a whole frame. The
        // session already holds the files block; the table keeps the fast rows until their frame.
        if let fastFrame, session.reloadIsDelivery, session.scope == .root, session.blocksOfQuery >= 2,
            session.block?.queryNo == fastFrame.queryNo
        {
            heldArrivalNanoseconds = arrivalNanoseconds
            return
        }
        applyReload(arrivalNanoseconds: arrivalNanoseconds)
    }

    /// The fast rows are on screen (or the time limit passed): the held files block loads now.
    private func fastFrameDrawn(_ queryNo: UInt64) {
        guard fastFrame?.queryNo == queryNo else { return }
        endFastFrameWait()
        flushHeldReload()
    }

    func endFastFrameWait() {
        for wait in fastFrame?.waits ?? [] { wait.cancel() }
        fastFrame = nil
    }

    /// Anything that reads or moves rows acts on the session's block, so a held one loads first.
    func flushHeldReload() {
        guard let arrivalNanoseconds = heldArrivalNanoseconds else { return }
        endFastFrameWait()
        applyReload(arrivalNanoseconds: arrivalNanoseconds)
    }

    private func applyReload(arrivalNanoseconds: UInt64) {
        heldArrivalNanoseconds = nil
        heldFastRows = (0, [])
        if fastFrame != nil, fastFrame?.queryNo != session.block?.queryNo || !isShown {
            endFastFrameWait()
        }
        let delivered = probe.isEnabled ? arrivalNanoseconds : 0
        // A key whose rows wait for their block changes nothing the table shows but the retitled
        // header, so only a new block, layout or appearance reloads it.
        if !refreshContent(), tableNeedsReload {
            reloadTable()
        }
        if let pluginId = session.scope.plugin,
            let block = session.block,
            let pageHost
        {
            pageHost.applyBlockLayout(
                plugin: Self.basePluginId(pluginId),
                queryNo: block.queryNo,
                blockNo: block.blockNo,
                rowCount: Int(block.count),
                queryText: session.text,
                titleAt: { block.row(at: $0)?.title },
                subtitleAt: { block.row(at: $0)?.subtitle },
                accessoryAt: { block.row(at: $0)?.accessory },
                in: content)
            if !pageHost.richUI.state.sections.isEmpty || pageHost.hasInteractiveLayout {
                refreshContent()
            }
            syncRichPluginSplitDetail()
            syncWindowPreset(animate: true)
        } else if pageHost?.activePage == nil {
            pageHost?.dismissOverlay()
            syncWindowPreset(animate: true)
        }
        syncTableSelection()
        updateFooter()
        syncArgumentStripForSelection()
        syncStoreViews(block: session.block)
        syncEmojiGrid(block: session.block)
        followPreview()
        if isShown, session.reloadIsDelivery, session.takePendingActions() {
            openActions()
        }
        if let frames, isShown, session.reloadIsDelivery, session.scope == .root, session.blocksOfQuery == 1,
            let block = session.block, !session.queryIsEmpty
        {
            endFastFrameWait()
            let queryNo = block.queryNo
            // Copied before any files block can arrive. A new query selects its first row; a re-run
            // of the same text keeps the selection, and the table scrolls just far enough to show it,
            // so the slots on screen end at the selected row once it lies past the first screen.
            // The ninth row is partly on screen at the fixed height, so it is copied too.
            let shown = PanelMetrics.maxVisibleRows + 1
            let start = max(0, min(session.selection, block.count - 1) - (shown - 1))
            heldFastRows = (start, (start..<min(block.count, start + shown)).compactMap { block.row(at: $0) })
            let frame = frames.afterNextFrame(of: content) { [weak self] in self?.fastFrameDrawn(queryNo) }
            let limit = scheduler.schedule(after: Self.fastFrameLimit) { [weak self] in self?.fastFrameDrawn(queryNo) }
            fastFrame = (queryNo, [frame, limit])
        }
        if probe.isEnabled,
            let pending = pendingBrowserScopeEntry,
            session.scope == pending.scope,
            let block = session.block,
            block.queryNo == session.latestQueryNo
        {
            let isLoadingBlock = (0..<block.count).contains { idx in
                block.row(at: idx)?.iconKey == "browsers.loading"
            }
            if !isLoadingBlock {
                let scopeName: String =
                    switch pending.scope {
                    case .browserHistory: "browser_history"
                    case .bookmarks: "bookmarks"
                    case .browserTabs: "browser_tabs"
                    default: "browser"
                    }
                let elapsedMs = (uptimeNanoseconds() &- pending.startedNs) / 1_000_000
                probe.write("scope_entry \(scopeName) first_rows_ms=\(elapsedMs) rows=\(block.count)")
                pendingBrowserScopeEntry = nil
            }
        }
        guard probe.isEnabled, let block = session.block, block.queryNo == session.latestQueryNo, !session.queryIsEmpty
        else { return }
        let queryNo = block.queryNo
        let typed = textTimeNanoseconds
        let built = uptimeNanoseconds()
        // The files scope has one block per query; at the root the first is the fast block and a
        // second one of the same query is the files block, which the gates time apart.
        var kinds: [String] = []
        if session.scope == .files {
            if queryNo != lastFilesQueryNo { kinds = ["files"] }
        } else {
            if queryNo != lastRowsQueryNo { kinds.append("fast") }
            if session.blocksOfQuery >= 2, queryNo != lastFilesQueryNo { kinds.append("files") }
        }
        lastRowsQueryNo = queryNo
        if kinds.contains("files") { lastFilesQueryNo = queryNo }
        guard !kinds.isEmpty else { return }
        probe.afterNextFrame(of: content) { [weak self] target, _, _ in
            // After the target: when the block reached main and when its rows were built, so a slow
            // frame can be told apart from a slow search or a slow table.
            for kind in kinds {
                self?.probe.write("rows \(queryNo) \(typed) \(target) \(delivered) \(built) block=\(kind)")
            }
        }
    }

    public func session(_ session: SearchSession, didMoveSelectionTo row: Int, title: String?) {
        flushHeldReload()
        syncTableSelection()
        if session.scope == .emoji {
            content.emojiGrid.model.selectedIndex = row
        }
        if session.scope == .clipboard {
            refreshClipboardPreview()
        } else if session.scope == .calculator {
            refreshCalcHero(shown: content.content)
        } else if case .storeSource = session.scope {
            refreshStoreSourceSelection()
        }
        syncArgumentStripForSelection()
        syncRichPluginSplitDetail()
        updateFooter()
        followPreview()
        // The field keeps focus, so VoiceOver stays on it; the row is announced instead. Row titles
        // are spoken, never logged.
        if let title {
            announcer.announce(title)
        }
    }

    public func session(_ session: SearchSession, willOpenAppAt path: String, stableID: String) {
        guard isShown else { return }
        isShown = false
        lastHideReason = .action
        closeActions()
        onHidden?()
        presenter.hideForOpening(panel, stableID: stableID)
        resetQuery()
        homeInputsChanged()
    }

    public func session(_ session: SearchSession, didOpenAppAt path: String, error: (any Error)?) {
        onOpenResult?(path, error)
    }

    public func session(_ session: SearchSession, didFailActivation message: String) {
        guard !message.isEmpty else { return }
        showTransientMessage(message)
    }

    /// Opens the named scope ("clipboard" or "files"), logging once and returning false for any
    /// unknown list name.
    @discardableResult
    public func enterScope(named name: String) -> Bool {
        switch name {
        case "clipboard":
            enter(.clipboard)
            return true
        case "files":
            enter(.files)
            return true
        case "processes":
            enter(.processes)
            return true
        case "audio_output":
            enter(.audioOutput)
            return true
        case "audio_input":
            enter(.audioInput)
            return true
        case "timers":
            enter(.timers)
            return true
        case "text":
            onOpenSelectedText?(.panel)
            return true
        case "open_windows":
            enter(.openWindows)
            return true
        case "menu_items":
            enter(.menuItems)
            return true
        case "calculator":
            enter(.calculator)
            return true
        case "projects":
            enter(.projects)
            return true
        case "obsidian":
            enter(.obsidian)
            return true
        case "packages":
            enter(.packages)
            return true
        case "onepassword":
            enter(.onePassword)
            return true
        case "bitwarden":
            enter(.bitwarden)
            return true
        case "snippets":
            enter(.snippets)
            return true
        case "quicklinks":
            enter(.quicklinks)
            return true
        case "monitor":
            enter(.monitor)
            return true
        case "now_playing":
            enter(.nowPlaying)
            return true
        case "ip_addresses":
            enter(.ipAddresses)
            return true
        case "bluetooth":
            enter(.bluetooth)
            return true
        case "wifi":
            enter(.wifi)
            return true
        case "store":
            enter(.store)
            return true
        case "store-publish":
            enter(.storePublish)
            return true
        case "plugin-templates":
            enter(.pluginTemplates)
            return true
        case "browser-history":
            enter(.browserHistory)
            return true
        case "bookmarks":
            enter(.bookmarks)
            return true
        case "browser-tabs":
            enter(.browserTabs)
            return true
        case "web-history":
            enter(.webHistory)
            return true
        case "screenshots":
            enter(.screenshots)
            return true
        case "calendar":
            enter(.calendar)
            return true
        case "contacts", "reminders", "reminder_add", "app_notes", "app_note_create":
            return enterPersonalScopeNamed(name)
        case "emoji":
            enter(.emoji)
            return true
        case "downloads":
            enter(.downloads)
            return true
        case "recent_files":
            enter(.recentFiles)
            return true
        case "flash_notes":
            enter(.flashNotes)
            return true
        case "flash_tasks":
            enter(.flashTasks)
            return true
        case "folder_browse", "large_files", "git_repos", "ssh_hosts", "dev_tester",
            "file_buffer", "batch_rename", "docker", "paste_stack",
            "hyper_key", "shortcut_cheatsheet", "otp", "image_tools",
            "disk_cache", "file_hash", "folder_rules", "lan_drop", "hosts_profiles", "env_manager",
            "duplicate_finder", "desktop_tidy", "startup_services", "archive_inspector",
            "app_leftovers", "cert_inspector", "folder_templates", "password_audit",
            "dir_compare", "gitignore_gen", "markdown_tools", "subnet_calc",
            "env_diff", "http_inspector", "workspaces":
            return enterPack16AScopeNamed(name)
        default:
            log.write(.info, "an unknown list was asked for")
            return false
        }
    }

    public func session(_ session: SearchSession, perform action: FlashAction, row: ResultRow?) {
        if case .showList(let name) = action {
            // The actions that keep the panel: they change what the panel lists.
            _ = enterScope(named: name)
            return
        }
        if case .openAppObjects(let list, let route) = action {
            if list == "selection" {
                enterFileSelectionScope(route: route)
            } else if list == "tab" {
                enterFrontTabScope(route: route)
            }
            return
        }
        // A fallback row hands the typed text to a scope, which opens already searching it.
        if case .searchList(let list, let text) = action {
            switch list {
            case "clipboard": enter(.clipboard, carrying: text)
            case "files": enter(.files, carrying: text)
            case "store": enter(.store, carrying: text)
            case "reminder_add": enter(.reminderAdd, carrying: text)
            case "app_note_create": enter(.appNoteCreate, carrying: text)
            case "folder_browse": enter(.folderBrowse, carrying: text)
            case "file_buffer": enter(.fileBuffer, carrying: text)
            case "batch_rename": enter(.batchRename, carrying: text)
            case "shortcut_cheatsheet": enter(.shortcutCheatsheet, carrying: text)
            case "otp": enter(.otp, carrying: text)
            case "image_tools": enter(.imageTools, carrying: text)
            default: break
            }
            return
        }
        if case .openPlugin(let id, let text) = action {
            enter(.plugin(id), carrying: text)
            return
        }
        if case .setQuery(let text) = action {
            applyPluginQuery(text)
            return
        }
        if case .pending = action {
            return
        }
        if case .showMessage(let message) = action {
            showTransientMessage(message)
            return
        }
        if case .quitProcess = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .forceQuitProcess = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .timersChanged = action {
            if session.scope != .timers {
                hide(.action)
            }
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .focusWindow = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .pressMenuItem = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .runWithOutput(let runKey, let command) = action {
            let effectiveCommand = command.isEmpty ? (session.scope.outputCommand ?? row?.title ?? "") : command
            enter(.output(command: effectiveCommand))
            executor?.perform(.runProgram(runKey), row: row, origin: .panel)
            return
        }
        if case .runProgram(let itemKey) = action, itemKey.hasPrefix("packages:") {
            if session.scope != .packages {
                enter(.packages)
            } else if !content.field.stringValue.isEmpty {
                content.field.stringValue = ""
                session.textChanged("")
            }
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .askMasterPassword = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .showQrCode(let text) = action {
            let effective =
                !text.isEmpty
                ? text
                : (argumentStripView?.values().first(where: { !$0.isEmpty }) ?? "")
            showQRCodeOverlay(effective)
            return
        }
        if case .setBluetoothConnection = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .joinWifiNetwork = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .allowWifiNames = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .openPluginSettings(let pluginId) = action {
            hide(.action)
            if pluginId == "native.calendar" {
                onOpenSettings?(.calendar)
            } else {
                onOpenSettings?(.plugins(id: pluginId, field: nil))
            }
            return
        }
        if case .calendarTask = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .openCalendarWindow = action {
            hide(.action)
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .storeTask(let task) = action {
            if task == "install" {
                onStoreInstallAuth?()
            }
            return
        }
        if case .openStoreSource(let pluginId) = action {
            enter(.storeSource(pluginId))
            return
        }
        if case .publishPlugin = action {
            openPublishFolderPanel()
            return
        }
        if case .showPage(let plugin, let pageNo) = action {
            pageHost?.showPage(plugin: plugin, pageNo: pageNo, in: content)
            return
        }
        if case .hidePanel = action {
            hide(.action)
            return
        }
        if case .saveFile = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .system(let name) = action, session.scope == .wifi, name == "wifi_on" || name == "wifi_off" {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .openWebPanel(let url) = action {
            openWebPanel(url: url, initialTitle: row?.title ?? "")
            return
        }
        if case .openQuicklink = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .browserTab = action {
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .completeReminder(let token) = action {
            personal.onCompleteReminder?(token)
            return
        }
        if case .reopenReminder(let token) = action {
            personal.onReopenReminder?(token)
            return
        }
        if case .showAppNote(let token) = action {
            personal.onStageShowAppNote?(token)
        }
        if case .openFlashNotesWindow = action {
            hide(.action)
            executor?.perform(action, row: row, origin: .panel)
            return
        }
        if case .quickAddFlashTask = action {
            content.field.stringValue = ""
            session.textChanged("")
            return
        }
        if case .none = action, session.scope == .flashNotes || session.scope == .flashTasks {
            return
        }
        if case .copyText = action, let activePlugin = session.scope.plugin {
            executor?.perform(action, row: row, origin: .panel)
            handlePluginToast(
                PluginToastEvent(
                    plugin: Self.basePluginId(activePlugin),
                    style: .success,
                    isHud: false,
                    title: "Copied to clipboard",
                    icon: "check"
                ))
            return
        }
        hide(.action)
        executor?.perform(action, row: row, origin: .panel)
    }

    /// Enters `scope`, clearing the field under its placeholder, showing a hidden panel, and
    /// starting a search for `text` when Tab or a fallback row carried some.
    public func enter(_ scope: SessionScope, carrying text: String = "") {
        cancelPopToRoot()
        dismissWebPanelForTransition()
        if session.scope == .screenshots, scope != .screenshots {
            clearScreenshotsScope()
        }
        if isUnlockingBitwarden {
            exitBitwardenUnlock(refocusSearch: false)
        }
        if scope != .text {
            if session.scope == .text {
                clearTextScopeInput()
            } else {
                onCancelSelection?()
            }
        }
        let menuFront: FrontApp?
        if scope == .menuItems || scope == .shortcutCheatsheet {
            if isShown {
                menuFront = shownOverPid.map { FrontApp(pid: $0, name: shownOverApp ?? "") }
            } else {
                menuFront = frontAppInfo()
                if let menuFront {
                    pendingFrontApp = menuFront
                }
            }
        } else {
            menuFront = nil
        }
        let placeholder = self.placeholder(for: scope, menuFront: menuFront)
        transientMessage = nil
        content.field.stringValue = ""
        content.setPlaceholder(placeholder)
        notifyLeavingTransientScope(previous: session.scope, next: scope)
        switch scope {
        case .clipboard:
            onClipboardScope?()
            loadClipTags()
        case .plugin(let id), .pluginPage(let id):
            if session.scope.plugin != id {
                session.pluginFilter = ""
                session.pluginCursor = ""
            }
            session.pluginStatus = Self.pluginStatusText(for: plugin(id: id))
        case .processes:
            onProcessesScope?()
        case .audioOutput:
            onAudioScope?(true)
        case .audioInput:
            onAudioScope?(false)
        case .openWindows:
            let frontPID = isShown ? (shownOverPid ?? 0) : (frontAppInfo()?.pid ?? 0)
            openWindowsEmptyText = "Reading windows\u{2026}"
            onOpenWindowsScope?(frontPID)
        case .menuItems, .shortcutCheatsheet:
            menuItemsEmptyText = "Reading menus\u{2026}"
            onMenuItemsScope?(menuFront?.pid ?? 0, menuFront?.name)
        case .fileSelection:
            let route = appObjects.pendingSelectionRoute
            let front: FrontApp? =
                if isShown, let pid = shownOverPid {
                    FrontApp(pid: pid, name: shownOverApp ?? "", bundleID: appObjects.shownOverBundleID)
                } else {
                    frontAppInfo()
                }
            appObjects.fileSelectionEmptyText =
                route.isEmpty ? "Finder is not in front" : "Reading the Finder selection\u{2026}"
            appObjects.onFileSelectionScope?(route, front)
        case .frontTab:
            let route = appObjects.pendingTabRoute
            let front: FrontApp? =
                if isShown, let pid = shownOverPid {
                    FrontApp(pid: pid, name: shownOverApp ?? "", bundleID: appObjects.shownOverBundleID)
                } else {
                    frontAppInfo()
                }
            appObjects.frontTabEmptyText =
                route.isEmpty ? "No browser is in front" : "Reading the current tab\u{2026}"
            appObjects.onFrontTabScope?(route, front)
        case .nowPlaying:
            appObjects.nowPlayingEmptyText = "Reading players\u{2026}"
            content.showsMediaController = true
            syncMediaController(tracks: [], isReading: true, statusMessage: nil)
            appObjects.onNowPlayingScope?()
        case .projects:
            onProjectsScope?()
        case .browserHistory:
            if probe.isEnabled {
                pendingBrowserScopeEntry = (.browserHistory, uptimeNanoseconds())
            }
        case .bookmarks:
            if probe.isEnabled {
                pendingBrowserScopeEntry = (.bookmarks, uptimeNanoseconds())
            }
            onBookmarksScope?()
        case .browserTabs:
            if probe.isEnabled {
                pendingBrowserScopeEntry = (.browserTabs, uptimeNanoseconds())
            }
            appObjects.browserTabsEmptyText = "Reading tabs\u{2026}"
            try? core?.scopeShown(.browserTabs)
            appObjects.onBrowserTabsScope?()
        case .screenshots:
            screenshotsMessage = nil
            onScreenshotsScope?()
        case .calendar:
            try? core?.scopeShown(.calendar)
        case .contacts, .reminders, .reminderAdd, .appNotes, .appNoteCreate:
            enterPersonalScope(scope)
        case .output:
            try? core?.scopeShown(.output)
        case .packages:
            try? core?.scopeShown(.packages)
        case .monitor:
            content.showsMonitorBento = true
            onMonitorScope?()
        case .ipAddresses:
            onIpAddressesScope?()
        case .bluetooth:
            onBluetoothScope?()
        case .wifi:
            onWifiScope?()
        case .store:
            content.showsStoreMarketplace = true
            try? core?.scopeShown(.store)
        case .storeSource:
            content.showsStoreSource = true
            try? core?.scopeShown(.storeSource)
        case .storePublish:
            try? core?.scopeShown(.storePublish)
        case .pluginTemplates:
            break
        case .root, .files, .timers, .text, .calculator, .obsidian, .onePassword, .bitwarden,
            .snippets, .quicklinks, .webHistory, .emoji, .downloads, .recentFiles, .flashNotes, .flashTasks,
            .folderBrowse, .largeFiles, .gitRepos, .sshHosts, .devTester, .fileBuffer, .batchRename, .docker,
            .pasteStack, .hyperKey, .otp, .imageTools, .diskCacheHunter, .fileHash,
            .folderRules, .lanDrop, .hostsProfiles, .envManager, .duplicateFinder, .desktopTidy,
            .startupServices, .archiveInspector, .appLeftovers, .certInspector,
            .folderTemplates, .passwordAudit, .dirCompare, .gitignoreGen,
            .markdownTools, .subnetCalc, .envDiff, .httpInspector, .workspaces:
            break
        }
        let wasShown = isShown
        instantEntryKeyword = nil
        session.enter(scope)
        if !isShown {
            show()
        } else {
            syncWindowPreset(animate: true)
        }
        if !text.isEmpty {
            session.textChanged(text)
            content.field.stringValue = text
        }
        if wasShown || !text.isEmpty {
            refreshContent()
        }
    }

    /// Leaves any non-root scope back to the root empty state.
    public func leaveScope() {
        dismissWebPanelForTransition()
        guard session.scope != .root else { return }
        let restoredShellCommand = session.scope.outputCommand
        if session.scope == .files || session.scope == .screenshots || session.scope == .downloads
            || session.scope == .recentFiles || session.scope == .folderBrowse || session.scope == .largeFiles
        {
            quickLook.close()
        }
        if session.scope == .screenshots {
            clearScreenshotsScope()
        }
        clearPersonalScopeMessagesIfNeeded()
        if session.scope == .text {
            clearTextScopeInput()
        }
        notifyLeavingTransientScope(previous: session.scope, next: .root)
        transientMessage = nil
        instantEntryKeyword = nil
        content.field.stringValue = ""
        content.setPlaceholder(PanelContentView.rootPlaceholder)
        session.leaveScope()
        syncWindowPreset(animate: true)
        if let command = restoredShellCommand, !command.isEmpty {
            let restored = "> \(command)"
            content.field.stringValue = restored
            session.textChanged(restored)
            refreshContent()
        }
    }

    /// Opens the text scope with `state`, preserving `front` as the target app for `{app}` words
    /// and paste-back.
    public func openTextScope(_ state: TextScopeState, front: FrontApp? = nil) {
        textScopeState = state
        if let front {
            pendingFrontApp = front
            shownOverApp = front.name
            shownOverPid = front.pid
        }
        enter(.text)
    }

    /// Updates the empty-state message of an open text scope (e.g., when clipboard history returns
    /// an error off-main).
    public func updateTextScopeEmptyMessage(_ message: String) {
        guard session.scope == .text else { return }
        textScopeState.emptyMessage = message
        refreshContent()
    }

    /// Clears the core's held text input and drops the cut fallback header string.
    public func clearTextScopeInput(cancelSelection: Bool = true) {
        textScopeState.fallbackHeader = nil
        textScopeState.emptyMessage = nil
        if cancelSelection {
            onCancelSelection?()
        }
        try? core?.clearTextInput()
    }

    func notifyLeavingTransientScope(previous: SessionScope, next: SessionScope) {
        if previous == .processes && next != .processes {
            onLeaveProcessesScope?()
        }
        if (previous == .audioOutput || previous == .audioInput) && next != .audioOutput && next != .audioInput {
            onLeaveAudioScope?()
        }
        if previous == .openWindows && next != .openWindows {
            onLeaveOpenWindowsScope?()
        }
        leavePersonalScope(previous: previous, next: next)
        if case .plugin = previous, previous != next {
            try? core?.clearTextInput()
        }
        if (previous == .menuItems || previous == .shortcutCheatsheet)
            && (next != .menuItems && next != .shortcutCheatsheet)
        {
            onLeaveMenuItemsScope?()
        }
        if previous == .fileSelection && next != .fileSelection {
            appObjects.onLeaveFileSelectionScope?()
        }
        if previous == .frontTab && next != .frontTab {
            appObjects.onLeaveFrontTabScope?()
        }
        if previous == .nowPlaying && next != .nowPlaying {
            content.showsMediaController = false
            appObjects.onLeaveNowPlayingScope?()
        }
        if previous == .browserTabs && next != .browserTabs {
            appObjects.onLeaveBrowserTabsScope?()
        }
        if previous == .monitor && next != .monitor {
            content.showsMonitorBento = false
            content.monitorBento.clear()
            onLeaveMonitorScope?()
        }
        if previous == .ipAddresses && next != .ipAddresses {
            onLeaveIpAddressesScope?()
        }
        if previous == .bluetooth && next != .bluetooth {
            onLeaveBluetoothScope?()
        }
        if previous == .wifi && next != .wifi {
            onLeaveWifiScope?()
        }
        if previous == .store && next != .store {
            content.showsStoreMarketplace = false
            content.storeMarketplace.model.closeDrawer()
        }
        if previous == .emoji && next != .emoji {
            content.showsEmojiGrid = false
            content.emojiGrid.model.clear()
        }
        if case .storeSource = previous, next != previous {
            content.showsStoreSource = false
            content.storeSourcePane.clear()
        }
        if (previous == .browserHistory || previous == .bookmarks || previous == .browserTabs)
            && next != previous
        {
            pendingBrowserScopeEntry = nil
        }
        if previous != .root && previous != next, let searchScope = Self.searchScope(for: previous) {
            try? core?.scopeLeft(searchScope)
        }
        if (previous.isOutput && !next.isOutput) || (previous == .packages && next != .packages) {
            try? core?.scopeShown(.root)
        }
    }

    public func enterProcessesScope(carrying text: String = "") {
        enter(.processes, carrying: text)
    }

    public func enterAudioOutputScope(carrying text: String = "") {
        enter(.audioOutput, carrying: text)
    }

    public func enterAudioInputScope(carrying text: String = "") {
        enter(.audioInput, carrying: text)
    }

    public func enterTimersScope(carrying text: String = "") {
        enter(.timers, carrying: text)
    }

    /// Shows clipboard history in the panel (from the row, or from a command hotkey). `text` is the
    /// query it starts with: Tab carries what was typed over.
    public func enterClipboardScope(carrying text: String = "") {
        enter(.clipboard, carrying: text)
    }

    /// Shows the files scope in the panel (from the row, from its command hotkey, or from the Search
    /// Files fallback row). `text` is the query it starts with: the fallback row carries what was typed.
    public func enterFilesScope(carrying text: String = "") {
        enter(.files, carrying: text)
    }

    /// Applies updated `[launcher]` options from the core to the panel, input switcher, and timer.
    public func applyLauncherOptions(_ options: LauncherOptions) {
        launcherOptions = options
        panel.vimNavigationKeys = options.vimNavigationKeys
        inputSourceSwitch?.setTarget(options.inputSourceMacOS)
        if !isShown, isKeepingRootSearch, options.popToRootSeconds == 0 {
            cancelPopToRoot()
            resetQuery()
            homeInputsChanged()
        }
    }

    /// Forwards `RESULTS_STALE` to the session and records staleness when a root search is kept
    /// across a Pop-to-Root hide so the next show re-runs it.
    public func noteResultsStale() {
        session.resultsStale(visible: isShown)
        if !isShown, isKeepingRootSearch {
            staleWhileHidden = true
        }
        homeInputsChanged()
    }

    func cancelPopToRoot() {
        popToRootWork?.cancel()
        popToRootWork = nil
        isKeepingRootSearch = false
        staleWhileHidden = false
    }

    func schedulePopToRoot(afterSeconds seconds: Int) {
        popToRootWork?.cancel()
        isKeepingRootSearch = true
        staleWhileHidden = false
        popToRootWork = scheduler.schedule(after: .seconds(seconds)) { [weak self] in
            guard let self, !self.isShown, self.isKeepingRootSearch else { return }
            self.cancelPopToRoot()
            self.resetQuery()
            self.homeInputsChanged()
        }
    }
}

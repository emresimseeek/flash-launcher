import AppKit
import FlashCore

// MARK: commands and the action list

extension LauncherController {
    func run(_ command: PanelCommand) {
        if isUnlockingBitwarden {
            if command == .settings {
                hide(.action)
                onOpenSettings?(.general)
            }
            return
        }
        if isPresentingWebPanel {
            handleWebPanelCommand(command)
            return
        }
        flushHeldReload()
        switch command {
        case .actions:
            if content.actionList.isHidden {
                openActions()
            } else {
                closeActions()
            }
        case .settings:
            hide(.action)
            onOpenSettings?(.general)
        case .alternate:
            if pageHost?.activePage?.info.kind == .form {
                pageHost?.submitActiveForm()
                return
            }
            closeActions()
            session.activate(pick: .alternate)
        case .kindFilter:
            if session.scope == .clipboard {
                content.openKindFilterMenu()
            } else if session.scope == .snippets || session.scope == .quicklinks {
                openTagFilterMenu()
            }
        case .openRow(let digit):
            if digit == 1, pageHost?.handlePdfStudioZoomKey(characters: "1") == true {
                return
            }
            openRow(digit - 1)
        case .openWidget(let slot):
            _ = activateWidget(slot: slot)
        case .sectionUp:
            jumpList(.sectionUp)
        case .sectionDown:
            jumpList(.sectionDown)
        case .selectNext:
            moveDownOrRecall()
        case .selectPrevious:
            moveUpOrRecall()
        default:
            break
        }
    }

    /// Runs the selected row's entry matching `shortcut`, if the row lists it and it is currently
    /// eligible (for `whileRunning` entries, only while the app runs). Returns false to leave the
    /// key to the search field.
    func runRowShortcut(_ shortcut: Shortcut) -> Bool {
        guard !isUnlockingBitwarden else { return false }
        if isPresentingWebPanel {
            return performWebPanelShortcut(shortcut)
        }
        flushHeldReload()
        if pageHost?.handlePdfStudioShortcut(shortcut) == true {
            return true
        }
        if handleMediaControllerShortcut(shortcut) {
            return true
        }
        if runPinOverlayShortcutIfMatched(shortcut) {
            return true
        }
        if runFileShelfShortcutIfMatched(shortcut) {
            return true
        }
        guard let ref = session.selectedRowRef, let raw = session.rowActions(ref) else { return false }
        guard let action = raw.first(where: { $0.shortcut == shortcut }) else { return false }
        if action.whileRunning {
            guard let key = session.selectedItemKey(), let id = Self.bundleID(fromItemKey: key),
                !runningApps.instances(of: id).isEmpty
            else { return false }
        }
        runAction(action)
        return true
    }

    /// Runs the selected row's tertiary entry (⌥↵), filtered through `listedActions` so a
    /// running-only entry never fires when its app is not running.
    func runTertiaryAction() {
        guard !isUnlockingBitwarden, !isPresentingWebPanel else { return }
        flushHeldReload()
        guard !actionsAreOpen, let ref = session.selectedRowRef,
            let actions = listedActions(ref),
            let action = actions.first(where: \.isTertiary)
        else { return }
        runAction(action)
    }

    /// The clip id inside a clip row's item key (`clipboard:<64 hex>`); nil for any other key.
    public static func clipID(fromItemKey key: String) -> String? {
        let prefix = "clipboard:"
        guard key.hasPrefix(prefix) else { return nil }
        let id = String(key.dropFirst(prefix.count))
        guard id.count == ClipThumbnails.clipIDHexLength, id.allSatisfy({ $0.isHexDigit && !$0.isUppercase }) else {
            return nil
        }
        return id
    }

    /// The bundle id inside an app row's item key (`apps:<id>`); nil for any other key.
    public static func bundleID(fromItemKey key: String) -> String? {
        let prefix = "apps:"
        guard key.hasPrefix(prefix) else { return nil }
        let id = String(key.dropFirst(prefix.count))
        return id.isEmpty ? nil : id
    }

    /// The row id inside a web history row's item key (`webhistory:<id>`); nil for any other key.
    public static func webHistoryID(fromItemKey key: String) -> Int64? {
        let prefix = "webhistory:"
        guard key.hasPrefix(prefix) else { return nil }
        return Int64(key.dropFirst(prefix.count))
    }

    // The held empty window, not only the shown one: after the first key its rows and headers stay
    // on screen until that query's block arrives, so the keys act on the rows the user sees.
    private var selectedSection: HomeSection? {
        session.holdsHome ? layout.section(ofRow: session.selection) : nil
    }

    /// The row's actions filtered for the ⌘K list: running-only entries are dropped when the row's
    /// app is not running. Never called from the footer path so typing and show never query running
    /// apps.
    func listedActions(_ ref: RowRef) -> [RowAction]? {
        guard let actions = session.rowActions(ref) else { return nil }
        guard actions.contains(where: \.whileRunning) else { return actions }
        let isRunning: Bool
        if let key = session.selectedItemKey(), let id = Self.bundleID(fromItemKey: key) {
            isRunning = !runningApps.instances(of: id).isEmpty
        } else {
            isRunning = false
        }
        return isRunning ? actions : actions.filter { !$0.whileRunning }
    }

    /// The actions of the selected row; none without one (an empty compact window, "No results")
    /// or when the core no longer resolves its block.
    public func openActions() {
        if isPresentingWebPanel {
            if isShowingWebPanel {
                openWebPanelActions()
            }
            return
        }
        if openPageActionsIfActive() {
            return
        }
        richUI.isShowingPageActions = false
        guard let ref = session.selectedRowRef else { return }
        guard let actions = listedActions(ref) else {
            // The core already holds a newer block of this query (a re-run after a file change)
            // that main has not applied: the list opens on that block when it lands, as a waiting
            // Enter does, instead of the key being lost.
            session.waitForActions()
            return
        }
        session.clearPendingActions()
        openWithPath = nil
        let topLevel = appendFileShelfAction(
            to: appendPinOverlayAction(to: actions.filter { !$0.isInSublist }))
        content.actionList.show(
            topLevel.map { PanelActionItem($0, frontApp: shownOverApp) },
            title: session.selectedRow?.title ?? "",
            kind: session.selectedRow.map { kindLabel(for: $0.kind) } ?? "")
        content.actionList.isHidden = false
        content.setActionsOpen(true)
        placeActions()
        // The list's filter field is in its own window, which takes the key; the launcher's
        // resign is expected then, and a click in another app still hides both.
        presenter.showChild(actionsWindow, of: panel)
        actionsWindow.makeFirstResponder(content.actionList.field)
        watchClicksElsewhere()
    }

    public func closeActions() {
        guard !content.actionList.isHidden else { return }
        openWithPath = nil
        richUI.pdfStudioActionIds = []
        richUI.mediaControllerActionIds = []
        content.actionList.isHidden = true
        content.setActionsOpen(false)
        ResultRowView.clearHover(in: content.actionList.table)
        // A hide closes the list after the launcher stopped being shown: no key goes back to it.
        presenter.hideChild(actionsWindow, of: panel, refocus: isShown)
        if !quickLook.isOpen {
            stopWatchingClicks()
        }
        if isShown {
            refreshContent()
            if isShowingWebPanel {
                panel.makeFirstResponder(webPanel?.hostView ?? content.field)
            } else {
                panel.makeFirstResponder(content.field)
            }
        }
    }

    /// Frames the list's window for its height over the launcher's frame and screen.
    func placeActions() {
        guard !content.actionList.isHidden else { return }
        let visible = panel.screen?.visibleFrame ?? NSScreen.main?.visibleFrame ?? panel.frame
        actionsWindow.setFrame(
            ActionsWindow.frame(
                listHeight: content.actionList.preferredHeight, launcher: panel.frame, visible: visible),
            display: false)
    }

    public var actionsAreOpen: Bool { !content.actionList.isHidden }

    /// Runs one action of the action list on the selected row; its shortcut does the same without
    /// opening the list.
    public func runAction(_ action: RowAction) {
        if runRichPluginAction(action) {
            return
        }
        if runPinOverlayActionIfMatched(action) {
            return
        }
        if runFileShelfActionIfMatched(action) {
            return
        }
        guard action.kind == .activate else {
            performEntry(action.kind, title: action.title)
            return
        }
        guard session.selectedRow != nil else { return }
        closeActions()
        session.activate(pick: action.pick)
    }

    /// Does what an entry of `kind` other than an activation does, on the selected row.
    func performEntry(_ kind: RowActionKind, title: String = "") {
        if isShowingWebPanel {
            performWebPanelAction(kind)
            return
        }
        guard let row = session.selectedRow else { return }
        switch kind {
        case .activate:
            return
        case .deleteWebPage:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.webHistoryID(fromItemKey: key), let core else {
                return
            }
            report { () throws(FlashError) in try core.webHistoryDelete(id: id) }
            return
        case .calendarEditEvent, .calendarEditAll, .calendarDeleteEvent, .calendarDeleteAll,
            .calendarRespondAccept, .calendarRespondTentative, .calendarRespondDecline:
            closeActions()
            guard let key = session.selectedItemKey(), let core else { return }
            let op: String =
                switch kind {
                case .calendarEditEvent: "edit"
                case .calendarEditAll: "edit-all"
                case .calendarDeleteEvent: "delete"
                case .calendarDeleteAll: "delete-all"
                case .calendarRespondAccept: "accept"
                case .calendarRespondTentative: "tentative"
                case .calendarRespondDecline: "decline"
                default: ""
                }
            report { () throws(FlashError) in try core.calendarEventAction(itemKey: key, op: op) }
            return
        case .openInBrowser:
            closeActions()
            hide(.action)
            executor?.perform(.openURL(row.iconKey), row: row, origin: .panel)
            return
        case .deleteClip:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key), let core else { return }
            // Read before the delete: once it is gone the core no longer knows its text.
            let text = onClipHistoryRemoved == nil ? nil : (try? core.clipPayload(id: id))?.text
            if reportSucceeded({ () throws(FlashError) in try core.deleteClip(id: id) }) {
                onClipHistoryRemoved?(.one(text: text))
            }
            return
        case .deleteCalcEntry:
            closeActions()
            guard let key = session.selectedItemKey(), let core else { return }
            report { () throws(FlashError) in try core.deleteCalcHistoryEntry(itemKey: key) }
            return
        case .showCalcHistory:
            closeActions()
            enter(.calculator)
            return
        case .pinClip, .unpinClip:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key), let core else { return }
            session.holdSelectedItemKey()
            report { () throws(FlashError) in try core.setClipPinned(id: id, pinned: kind == .pinClip) }
            return
        case .stopProgram:
            closeActions()
            guard let key = session.selectedItemKey(), let core else { return }
            report { () throws(FlashError) in try core.cancelProgram(key) }
            return
        case .minimizeWindow, .fullScreenWindow, .maximizeWindow, .closeWindow:
            closeActions()
            guard let key = session.selectedItemKey(), let token = WindowActions.token(fromItemKey: key) else { return }
            onWindowRowAction?(kind, token)
            return
        case .hideApp:
            if let key = session.selectedItemKey(), let token = WindowActions.token(fromItemKey: key) {
                closeActions()
                onWindowRowAction?(.hideApp, token)
                return
            }
            performAppEntry(kind, row: row)
            return
        case .copyName:
            onCopy?(row.title)
            closeActions()
            return
        case .copyPath:
            onCopy?(row.iconKey)
            closeActions()
            return
        case .copyUrl:
            (onCopyMarked ?? onCopy)?(row.iconKey)
            closeActions()
            return
        case .quickLook:
            closeActions()
            toggleQuickLook(row)
            return
        case .dismissWhatsNew:
            closeActions()
            onDismissWhatsNew?()
            return
        case .quitApp, .forceQuitApp, .restartApp, .copyAppPath, .copyAppId,
            .showPackageContents, .uninstallApp:
            performAppEntry(kind, row: row)
            return
        case .openWith, .moveToTrash, .openInTerminal, .duplicate, .share, .excludeFromIndex:
            if row.kind == ResultRow.fileSelectionKind {
                performFileSelectionSummaryEntry(kind)
                return
            }
            performFileEntry(kind, row: row)
            return
        case .showInfo:
            performShowInfoEntry(row: row)
            return
        case .addToReadingList:
            performAddToReadingListEntry(row: row)
            return
        case .nextTrack, .previousTrack, .favoriteTrack, .showTrackInApp:
            performNowPlayingEntry(kind, entryTitle: title)
            return
        case .saveAsQuicklink, .renameClip, .editClip, .saveAsSnippet, .deleteRecentClips,
            .pasteAs, .copyQrText, .showQrCode:
            performTextToolsEntry(kind, row: row)
            return
        case .configurePlugin:
            let pluginId: String? =
                if let id = session.scope.plugin {
                    Self.basePluginId(id)
                } else if let key = session.selectedItemKey(), key.hasPrefix("plugins:") {
                    String(key.dropFirst("plugins:".count).prefix { $0 != "#" })
                } else {
                    nil
                }
            closeActions()
            hide(.action)
            onOpenSettings?(.plugins(id: pluginId, field: nil))
            return
        case .toggleMenuBar:
            closeActions()
            guard let core,
                let key = session.selectedItemKey(),
                key.hasPrefix("plugins:")
            else { return }
            let pluginId = String(key.dropFirst("plugins:".count).prefix { $0 != "#" })
            let currentlyOn = plugin(id: pluginId)?.menuBarOn ?? false
            let nextOn = !currentlyOn
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                do {
                    try core.setPluginMenuEnabled(plugin: pluginId, isEnabled: nextOn)
                } catch {
                    let msg = (error as? FlashError)?.message ?? error.localizedDescription
                    Task { @MainActor [weak self] in
                        self?.showTransientMessage(msg)
                    }
                }
            }
            return
        default:
            break
        }
        guard let key = session.selectedItemKey(), let core else { return }
        switch kind {
        case .addAlias, .setHotkey:
            closeActions()
            hide(.action)
            if key.hasPrefix("plugins:") {
                let pluginId = String(key.dropFirst("plugins:".count).prefix { $0 != "#" })
                onOpenSettings?(.plugins(id: pluginId, field: nil))
            } else {
                onOpenSettings?(.commands(itemKey: key))
            }
        case .editQuicklink:
            closeActions()
            hide(.action)
            onOpenSettings?(.quicklinks(itemKey: key))
        case .pin:
            report { () throws(FlashError) in try core.setPin(key, at: .max) }
        case .unpin:
            report { () throws(FlashError) in try core.removePin(key) }
        case .hideSuggestion:
            guard selectedSection == .suggested else { return }
            report { () throws(FlashError) in try core.hideSuggestion(key) }
        case .moveUp, .moveDown:
            guard selectedSection == .pinned else { return }
            move(key, up: kind == .moveUp, core: core)
        case .disableItem:
            let title = row.title
            if reportSucceeded({ () throws(FlashError) in try core.disableItem(key) }) {
                announcer.announce("\(title) disabled")
                if session.queryIsEmpty && session.scope == .root {
                    session.refreshHome()
                }
            }
        case .resetRanking:
            if reportSucceeded({ () throws(FlashError) in try core.forgetRanking(key) }) {
                announcer.announce("Ranking reset")
            }
        case .copyLink:
            do {
                let link = try core.link(for: key)
                (onCopyMarked ?? onCopy)?(link)
                announcer.announce("Link copied")
                onActionStatus?(nil)
            } catch {
                log.write(.error, "copy link failed: \(error.kind)")
                onActionStatus?(Self.text(for: error))
            }
        default:
            break
        }
        closeActions()
    }

    private func performAppEntry(_ kind: RowActionKind, row: ResultRow) {
        guard let key = session.selectedItemKey(), let bundleID = Self.bundleID(fromItemKey: key) else { return }
        switch kind {
        case .copyAppId:
            onCopy?(bundleID)
            closeActions()
        case .copyAppPath:
            if let path = appRevealPath?(bundleID), !path.isEmpty {
                onCopy?(path)
            }
            closeActions()
        case .showPackageContents:
            closeActions()
            guard let path = appRevealPath?(bundleID), !path.isEmpty else { return }
            hide(.action)
            appActions?.showPackageContents(revealPath: path) { [weak self] status in
                self?.onRowActionStatus?(status, .app)
            }
        case .uninstallApp:
            closeActions()
            guard let path = appRevealPath?(bundleID), !path.isEmpty else { return }
            appActions?.moveToTrash(revealPath: path) { [weak self] status in
                self?.onRowActionStatus?(status, .app)
            }
        case .quitApp:
            closeActions()
            hide(.action)
            appActions?.quit(bundleID: bundleID, name: row.title) { [weak self] status in
                self?.onRowActionStatus?(status, .app)
            }
        case .forceQuitApp:
            closeActions()
            hide(.action)
            appActions?.forceQuit(bundleID: bundleID, name: row.title) { [weak self] status in
                self?.onRowActionStatus?(status, .app)
            }
        case .hideApp:
            closeActions()
            hide(.action)
            appActions?.hide(bundleID: bundleID, name: row.title) { [weak self] status in
                self?.onRowActionStatus?(status, .app)
            }
        case .restartApp:
            closeActions()
            hide(.action)
            appActions?.restart(bundleID: bundleID, name: row.title) { [weak self] status in
                self?.onRowActionStatus?(status, .app)
            }
        default:
            closeActions()
        }
    }

    private func performFileEntry(_ kind: RowActionKind, row: ResultRow) {
        let path = row.iconKey
        guard !path.isEmpty else {
            closeActions()
            return
        }
        switch kind {
        case .openWith:
            openOpenWithList(for: path)
        case .moveToTrash:
            closeActions()
            fileActions?.moveToTrash(path: path) { [weak self] status, succeeded in
                if succeeded {
                    self?.onFileGone?(path)
                    if self?.session.scope == .screenshots {
                        self?.onScreenshotsScope?()
                    }
                }
                self?.onRowActionStatus?(status, succeeded ? .reload : .file)
            }
        case .duplicate:
            closeActions()
            fileActions?.duplicate(path: path) { [weak self] status in
                self?.onRowActionStatus?(status, status == "Duplicated" ? .reload : .file)
            }
        case .openInTerminal:
            closeActions()
            hide(.action)
            let folder =
                row.kind == ResultRow.dirKind
                ? path
                : URL(filePath: path).deletingLastPathComponent().path(percentEncoded: false)
            if let core, let terminalOpener,
                case .openTerminal(let id, let kind, let resolvedFolder, let profile, let command) =
                    (try? core.terminalOpenAction(folder: folder))
            {
                terminalOpener.open(
                    terminalID: id, kind: kind, folder: resolvedFolder, profile: profile, command: command
                ) { [weak self] status in
                    self?.onRowActionStatus?(status, .file)
                }
            } else {
                fileActions?.openInTerminal(path: path) { [weak self] status in
                    self?.onRowActionStatus?(status, .file)
                }
            }
        case .share:
            closeActions()
            showSharePicker(for: path)
        case .excludeFromIndex:
            closeActions()
            excludeFromIndex(path: path)
        default:
            closeActions()
        }
    }

    private func openOpenWithList(for path: String) {
        if content.actionList.isHidden {
            openActions()
        }
        openWithPath = path
        let apps = buildOpenWithApps(for: URL(filePath: path), operations: fileOperations)
        content.actionList.showOpenWith(apps)
        placeActions()
        actionsWindow.makeFirstResponder(content.actionList.field)
    }

    func pickOpenWith(_ app: OpenWithApp) {
        guard let path = openWithPath else { return }
        closeActions()
        hide(.action)
        fileActions?.open(path, withApplicationAt: app.url) { [weak self] status in
            self?.onRowActionStatus?(status, .file)
        }
    }

    private func showSharePicker(for path: String) {
        let table = content.table
        let line = layout.line(ofRow: session.selection) ?? 0
        let rect = line >= 0 && line < table.numberOfRows ? table.rect(ofRow: line) : table.bounds
        isSharePickerOpen = true
        watchClicksElsewhere()
        sharePicker.show(for: URL(filePath: path), relativeTo: rect, of: table) { [weak self] chose in
            guard let self else { return }
            self.isSharePickerOpen = false
            if !self.actionsAreOpen && !self.quickLook.isOpen {
                self.stopWatchingClicks()
            }
            if chose {
                self.hide(.action)
            }
        }
    }

    private func excludeFromIndex(path: String) {
        guard let core else { return }
        let existing = (try? core.setting("files.exclude")).flatMap(TomlList.decode) ?? []
        if !existing.contains(path) {
            do {
                try core.setSetting("files.exclude", TomlList.encode(existing + [path]))
                onRowActionStatus?("Excluded from the index", .reload)
            } catch {
                onRowActionStatus?(Self.text(for: error), .file)
            }
        } else {
            onRowActionStatus?("Excluded from the index", .reload)
        }
    }

    /// Moves a pin past the nearest neighbour the empty window shows; pins of missing items are
    /// stepped over, and at an edge nothing changes.
    private func move(_ key: String, up: Bool, core: CoreClient) {
        guard let pins = try? core.pins(), let index = pins.firstIndex(of: key), let sections = session.homeSections,
            let block = session.block
        else { return }
        var shown: Set<String> = []
        for row in sections.flashRows..<(sections.flashRows + sections.pinned) {
            if let item = try? core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(row)) {
                shown.insert(item)
            }
        }
        let neighbours = up ? Array(pins[..<index].indices.reversed()) : Array(pins.indices.dropFirst(index + 1))
        guard let neighbour = neighbours.first(where: { shown.contains(pins[$0]) }) else { return }
        // The position is the index in the list without the moved key. Above, that is the
        // neighbour's own index; below, the neighbour sits one lower once the key is out, and one
        // past it is its old index again.
        report { () throws(FlashError) in try core.setPin(key, at: UInt32(neighbour)) }
    }

    func report(_ call: () throws(FlashError) -> Void) {
        _ = reportSucceeded(call)
    }

    func reportSucceeded(_ call: () throws(FlashError) -> Void) -> Bool {
        do {
            try call()
            onActionStatus?(nil)
            return true
        } catch {
            onActionStatus?(Self.text(for: error))
            return false
        }
    }

    /// The status line for a failed pin, hide or settings write.
    public static func text(for error: FlashError) -> String {
        switch error.kind {
        case .invalidArgument:
            if error.message.contains("hidden") {
                return "Too many hidden suggestions. Reset them in Settings."
            }
            if error.message.contains("disabled") {
                return "Too many disabled items. Re-enable one in Settings > Search."
            }
            if error.message.contains("50") || error.message.contains("pinned clip") {
                return "You can pin up to 50 clips. Unpin one first."
            }
            if error.message.contains("20") || error.message.contains("pin") {
                return "You can pin up to 20 items. Unpin one first."
            }
            return error.message.isEmpty ? "Flash could not do that (\(error.kind))" : error.message
        case .configInvalid:
            let line = configLine(error)
            return "Your settings file has an error on line \(line). Fix it, then try again."
        case .io:
            return "Flash couldn't save your settings file."
        default:
            return "Flash could not do that (\(error.kind))"
        }
    }

    /// The line number the core names for a broken config.toml.
    static func configLine(_ error: FlashError) -> String {
        for text in [error.details, error.message] {
            if let range = text.range(of: #"line (\d+)"#, options: .regularExpression) {
                return String(text[range].dropFirst("line ".count))
            }
        }
        return "?"
    }

    func updateFooter() {
        if isUnlockingBitwarden {
            content.showUnlockFooter(unlocking: unlockInFlight)
            return
        }
        if updateWebPanelFooterIfNeeded() {
            return
        }
        if let pageHost, pageHost.isPdfStudioActive {
            let state = pageHost.pdfStudioFooterState(hasQuery: !content.field.stringValue.isEmpty)
            content.showEnterAction(state.enterTitle, alternate: state.alternate, keepActions: true)
            return
        }
        if let pageHost, pageHost.isConnectSurfaceActive {
            content.showEnterAction("Sign in with Notion", alternate: "Paste Token ⇥", keepActions: false)
            return
        }
        if updateRowSelected, hasUpdateHomeRow {
            content.showEnterAction("Install & Restart", alternate: nil, keepActions: false)
            return
        }
        guard let ref = session.selectedRowRef else {
            content.showEnterAction(nil, alternate: nil)
            return
        }
        let actions: [RowAction]
        if let memo = footerMemo, memo.ref == ref {
            actions = memo.actions
        } else {
            footerCalls += 1
            // A row the core no longer resolves (a newer block is on its way) names nothing, as a
            // row without a verb did before.
            actions = session.rowActions(ref) ?? []
            footerMemo = (ref, actions)
        }
        let enter = actions.first { $0.kind == .activate && $0.pick == .primary && !$0.footer.isEmpty }
        let alternate = actions.first { $0.kind == .activate && $0.pick == .alternate && !$0.footer.isEmpty }
        content.showEnterAction(
            enter.map { $0.footer(frontApp: shownOverApp) },
            alternate: alternate.map { "\($0.footer(frontApp: shownOverApp)) \(ShortcutText.render($0.shortcut))" })
    }
}

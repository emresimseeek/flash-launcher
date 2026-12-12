import AppKit
import FlashCore

extension LauncherController {
    /// Handles text-tools row actions from ⌘K or their shortcuts.
    func performTextToolsEntry(_ kind: RowActionKind, row: ResultRow) {
        switch kind {
        case .saveAsQuicklink:
            closeActions()
            if row.kind == ResultRow.tabKind {
                let draft = quicklinkDraftForTab(row: row)
                hide(.action)
                onSaveAsQuicklink?(draft.name, draft.link)
                return
            }
            let target = row.iconKey
            let name: String =
                if row.kind == ResultRow.webPageKind || row.kind == ResultRow.bookmarkKind {
                    row.title
                } else {
                    URL(filePath: target).lastPathComponent
                }
            hide(.action)
            onSaveAsQuicklink?(name, target)
        case .renameClip:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key), let core else { return }
            promptRenameClip(id: id, currentTitle: row.title, core: core)
        case .editClip:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key),
                let payload = try? core?.clipPayload(id: id)
            else { return }
            showClipEditorOverlay(payload.text)
        case .saveAsSnippet:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key),
                let payload = try? core?.clipPayload(id: id)
            else { return }
            hide(.action)
            onSaveAsSnippet?(payload.text)
        case .deleteRecentClips:
            closeActions()
            openDeleteRecentMenu()
        case .pasteAs:
            openPasteAsSublist()
        case .copyQrText:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key), let core else { return }
            Task { @MainActor [weak self] in
                guard let payloads = await Self.decodeClipQR(core: core, id: id), let self else { return }
                if payloads.isEmpty {
                    self.transientMessage = "No QR code found"
                    self.refreshContent()
                } else {
                    self.onCopy?(payloads.joined(separator: "\n"))
                    self.hide(.action)
                }
            }
        case .showQrCode:
            closeActions()
            guard let key = session.selectedItemKey(), let id = Self.clipID(fromItemKey: key),
                let payload = try? core?.clipPayload(id: id)
            else { return }
            showQRCodeOverlay(payload.text)
        default:
            break
        }
    }

    /// Shows the lazy QR code overlay inside the launcher content view.
    public func showQRCodeOverlay(_ text: String) {
        let view: QRCodeView
        if let existing = qrCodeView {
            view = existing
        } else {
            let created = QRCodeView(frame: .zero)
            created.onCopyPNG = { [weak self] png in
                self?.onCopyPNG?(png)
                self?.closeOverlays()
                self?.hide(.action)
            }
            created.onCopyText = { [weak self] str in
                self?.onCopy?(str)
                self?.closeOverlays()
                self?.hide(.action)
            }
            created.onClose = { [weak self] in
                self?.closeOverlays()
            }
            attachOverlay(created)
            qrCodeView = created
            view = created
        }
        clipEditorView?.close()
        clipRenameView?.close()
        if !view.show(text: text) {
            transientMessage = "Text is too long for a QR code"
            refreshContent()
        }
    }

    /// Shows the lazy plain-text clip editor inside the launcher content view.
    public func showClipEditorOverlay(_ text: String) {
        let view: ClipEditorView
        if let existing = clipEditorView {
            view = existing
        } else {
            let created = ClipEditorView(frame: .zero)
            created.onPaste = { [weak self] edited in
                self?.closeOverlays()
                self?.hide(.action)
                self?.onPastePlainText?(edited)
            }
            created.onCopy = { [weak self] edited in
                self?.closeOverlays()
                self?.onCopy?(edited)
                self?.hide(.action)
            }
            created.onClose = { [weak self] in
                self?.closeOverlays()
            }
            attachOverlay(created)
            clipEditorView = created
            view = created
        }
        qrCodeView?.close()
        clipRenameView?.close()
        view.open(text: text, in: panel)
    }

    /// Closes any active lazy overlay (QR code, clip editor, or clip rename) and restores focus to
    /// the search field.
    public func closeOverlays() {
        clipEditorView?.close()
        clipRenameView?.close()
        qrCodeView?.close()
        if isShown {
            panel.makeFirstResponder(content.field)
        }
    }

    /// Reads clipboard payload and image bytes off `@MainActor` with cloud materialization disabled,
    /// then decodes any QR payloads present in the image.
    nonisolated static func decodeClipQR(core: CoreClient, id: String) async -> [String]? {
        let data: Data? = await Task.detached(priority: .userInitiated) {
            guard let payload = try? core.clipPayload(id: id), let imagePath = payload.imagePath else {
                return nil
            }
            return withMaterializationOff {
                try? Data(contentsOf: URL(filePath: imagePath))
            }
        }.value
        guard let data else { return nil }
        return await QRDecoder.decode(imageData: data)
    }

    /// Returns whether `row` can carry inline arguments without consulting FFI.
    static func rowMayHaveArguments(_ row: ResultRow) -> Bool {
        switch row.kind {
        case ResultRow.commandKind:
            // Only the built-in Create QR Code command defines arguments.
            return row.iconKey == "text.qr_code"
        case ResultRow.quicklinkKind:
            // Explicit quicklink arguments always use `{...}` placeholders in the URL template.
            return row.subtitle.contains("{")
        case ResultRow.snippetKind:
            return true
        case ResultRow.pluginKind:
            return true
        default:
            return false
        }
    }

    /// Updates the lazy inline argument strip for the currently selected launcher row.
    public func syncArgumentStripForSelection() {
        guard isShown, let block = session.block, let row = session.selectedRow else {
            lastArgumentSelection = nil
            argumentStripView?.configure(arguments: [])
            return
        }
        let selectionKey = (queryNo: block.queryNo, blockNo: block.blockNo, row: session.selection)
        if let last = lastArgumentSelection,
            last.queryNo == selectionKey.queryNo,
            last.blockNo == selectionKey.blockNo,
            last.row == selectionKey.row
        {
            return
        }
        lastArgumentSelection = selectionKey
        guard Self.rowMayHaveArguments(row), let core else {
            argumentStripView?.configure(arguments: [])
            return
        }
        if let cachedBlock = argumentBlockCache,
            cachedBlock.queryNo == block.queryNo,
            cachedBlock.blockNo == block.blockNo,
            let cached = cachedBlock.rows[session.selection]
        {
            configureArgumentStrip(cached)
            return
        }
        let defs: [ArgumentSpec]
        if let key = session.selectedItemKey(), let loaded = try? core.itemArguments(itemKey: key) {
            defs = loaded
        } else {
            defs = []
        }
        if var cachedBlock = argumentBlockCache,
            cachedBlock.queryNo == block.queryNo,
            cachedBlock.blockNo == block.blockNo
        {
            cachedBlock.rows[session.selection] = defs
            argumentBlockCache = cachedBlock
        } else {
            argumentBlockCache = (
                queryNo: block.queryNo,
                blockNo: block.blockNo,
                rows: [session.selection: defs]
            )
        }
        configureArgumentStrip(defs)
    }

    /// Ensures the lazy argument strip exists and configures it for `defs`.
    public func configureArgumentStrip(_ defs: [ArgumentSpec]) {
        guard !defs.isEmpty else {
            argumentStripView?.configure(arguments: [])
            return
        }
        let strip: ArgumentStripView
        if let existing = argumentStripView {
            strip = existing
        } else {
            let created = ArgumentStripView(frame: .zero)
            content.addSubview(created)
            let pad = CGFloat(FlashTokens.Space.l)
            let gap = CGFloat(FlashTokens.Space.s)
            NSLayoutConstraint.activate([
                created.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -pad),
                created.topAnchor.constraint(equalTo: content.topAnchor, constant: gap),
            ])
            argumentStripView = created
            strip = created
        }
        strip.configure(arguments: defs)
        prefillQuicklinkArgument(strip: strip, defs: defs)
    }

    /// A Quicklink whose first argument is empty takes the front app's selected text, read through
    /// Accessibility only (never a synthetic copy), and only while the same arguments are shown.
    private func prefillQuicklinkArgument(strip: ArgumentStripView, defs: [ArgumentSpec]) {
        guard let read = readSelectionForArgument, let pid = shownOverPid,
            session.selectedRow?.kind == ResultRow.quicklinkKind,
            let first = defs.first, first.options.isEmpty, first.defaultValue.isEmpty
        else { return }
        read(pid) { [weak strip] text in
            guard let strip, let text, !strip.isHidden, strip.arguments == defs else { return }
            strip.prefillFirstEmpty(text)
        }
    }

    /// Runs the selected multi-command plugin row via `core.runPluginCommand` when its inline
    /// argument strip is visible, returning `true` when handled.
    func activatePluginCommandWithArgumentsIfNeeded() -> Bool {
        guard let strip = argumentStripView, !strip.isHidden,
            let row = session.selectedRow, row.kind == ResultRow.pluginKind,
            let key = session.selectedItemKey(), key.hasPrefix("plugins:"),
            let core
        else {
            return false
        }
        let rest = String(key.dropFirst("plugins:".count))
        guard let hash = rest.firstIndex(of: "#") else {
            return false
        }
        let pluginID = String(rest[..<hash])
        let commandID = String(rest[rest.index(after: hash)...])
        guard !pluginID.isEmpty, !commandID.isEmpty else {
            return false
        }
        do {
            let action = try core.runPluginCommand(
                pluginID: pluginID,
                commandID: commandID,
                arguments: strip.values()
            )
            session(session, perform: action, row: row)
        } catch {
            transientMessage = error.message
            refreshContent()
        }
        return true
    }

    /// Shows a tag filter popup menu in `.snippets` / `.quicklinks` scopes (⌘P).
    func openTagFilterMenu() {
        guard let core else { return }
        var tags: Set<String> = []
        if session.scope == .snippets, let list = try? core.snippetList() {
            for item in list {
                for raw in item.tags.split(separator: "\n") {
                    let t = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !t.isEmpty { tags.insert(t) }
                }
            }
        } else if session.scope == .quicklinks, let list = try? core.quicklinks() {
            for item in list {
                for raw in item.tags.split(separator: "\n") {
                    let t = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !t.isEmpty { tags.insert(t) }
                }
            }
        }
        let menu = NSMenu(title: "Filter by Tag")
        let allItem = NSMenuItem(title: "All Tags", action: #selector(pickTagFilterItem(_:)), keyEquivalent: "")
        allItem.target = self
        allItem.representedObject = ""
        allItem.state = session.tagFilter.isEmpty ? .on : .off
        menu.addItem(allItem)
        for tag in tags.sorted(by: { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }) {
            let item = NSMenuItem(title: tag, action: #selector(pickTagFilterItem(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = tag
            item.state = session.tagFilter.caseInsensitiveCompare(tag) == .orderedSame ? .on : .off
            menu.addItem(item)
        }
        let menuAnchor = NSPoint(
            x: content.bounds.width - CGFloat(FlashTokens.Launcher.argumentFieldWidth),
            y: content.bounds.height - PanelMetrics.searchRowHeight)
        menu.popUp(positioning: nil, at: menuAnchor, in: content)
    }

    @objc private func pickTagFilterItem(_ sender: NSMenuItem) {
        let tag = sender.representedObject as? String ?? ""
        session.setTagFilter(tag)
    }

    private func openPasteAsSublist() {
        guard let ref = session.selectedRowRef, let all = listedActions(ref) else { return }
        let sub = all.filter(\.isInSublist)
        guard !sub.isEmpty else {
            closeActions()
            return
        }
        content.actionList.show(
            sub.map { PanelActionItem($0, frontApp: shownOverApp) }, title: "Paste As")
        placeActions()
    }

    private func openDeleteRecentMenu() {
        guard let core, let windows = try? core.clipRecentWindows(), !windows.isEmpty else { return }
        let menu = NSMenu(title: "Delete Recent Clips")
        for window in windows {
            let item = NSMenuItem(title: window.title, action: #selector(pickDeleteRecentWindow(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = NSNumber(value: window.withinMs)
            menu.addItem(item)
        }
        let menuAnchor = NSPoint(
            x: content.bounds.width - CGFloat(FlashTokens.Launcher.argumentFieldWidth),
            y: PanelMetrics.footerHeight)
        menu.popUp(positioning: nil, at: menuAnchor, in: content)
    }

    @objc func pickDeleteRecentWindow(_ sender: NSMenuItem) {
        guard let core, let num = sender.representedObject as? NSNumber else { return }
        var removed: UInt64 = 0
        let deleted = reportSucceeded { () throws(FlashError) in
            removed = try core.deleteRecentClips(withinMs: num.int64Value)
        }
        // A window that held no clip changed nothing, so the latest clip is still in history.
        if deleted, removed > 0 {
            onClipHistoryRemoved?(.many)
        }
    }

    /// Shows the lazy inline clip rename overlay inside the launcher panel without stealing focus.
    public func promptRenameClip(id: String, currentTitle: String, core: CoreClient) {
        let view: ClipRenameView
        if let existing = clipRenameView {
            view = existing
        } else {
            let created = ClipRenameView(frame: .zero)
            created.onSave = { [weak self] clipID, title in
                guard let self else { return }
                self.closeOverlays()
                if let core = self.core {
                    self.report { () throws(FlashError) in try core.setClipTitle(id: clipID, title: title) }
                }
            }
            created.onCancel = { [weak self] in
                self?.closeOverlays()
            }
            attachOverlay(created)
            clipRenameView = created
            view = created
        }
        clipEditorView?.close()
        qrCodeView?.close()
        // Capture `core` directly in case callers invoke `promptRenameClip` without setting `self.core`.
        view.onSave = { [weak self] clipID, title in
            guard let self else { return }
            self.closeOverlays()
            self.report { () throws(FlashError) in try core.setClipTitle(id: clipID, title: title) }
        }
        view.open(clipID: id, currentTitle: currentTitle, in: panel)
    }

    private func attachOverlay(_ view: NSView) {
        view.wantsLayer = true
        view.layer?.backgroundColor = FlashColor.bgWindow.cgColor
        content.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            view.topAnchor.constraint(
                equalTo: content.topAnchor,
                constant: PanelMetrics.searchRowHeight + PanelMetrics.dividerWidth),
            view.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -PanelMetrics.footerHeight),
        ])
    }
}

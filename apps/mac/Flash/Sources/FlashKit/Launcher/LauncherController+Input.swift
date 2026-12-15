import AppKit
import Carbon.HIToolbox
import FlashCore

extension LauncherController: NSTextFieldDelegate {
    public func controlTextDidChange(_ notification: Notification) {
        // Master-password text must never reach search or logging.
        if notification.object as? NSTextField === content.unlockField {
            return
        }
        // An input method is composing: search when it commits, which is one more text change.
        if (content.field.currentEditor() as? NSTextView)?.hasMarkedText() == true {
            return
        }
        transientMessage = nil
        textTimeNanoseconds = uptimeNanoseconds()
        let currentText = content.field.stringValue
        if handleInlineQuickAiTextChange(currentText) {
            return
        }
        if session.scope == .root, !isPresentingWebPanel, currentText.lowercased() == "mc " {
            enter(.nowPlaying)
            instantEntryKeyword = "mc"
            return
        }
        if session.scope == .root, !isPresentingWebPanel,
            let instant = Self.matchInstantPlugin(for: currentText, plugins: plugins)
        {
            enter(.plugin(instant.plugin.id), carrying: instant.remainder)
            instantEntryKeyword = instant.keyword
            return
        }
        session.textChanged(currentText)
        pageHost?.applyPdfStudioSearch(currentText)
        // Compact mode grows on the first key, before its block, so the rows never arrive in a
        // window that is still the search row's height.
        growIfNeeded()
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if control === content.unlockField {
            switch commandSelector {
            case #selector(NSResponder.insertNewline(_:)):
                submitBitwardenUnlock()
                return true
            case #selector(NSResponder.cancelOperation(_:)):
                if !content.unlockField.stringValue.isEmpty {
                    content.unlockField.stringValue = ""
                } else {
                    exitBitwardenUnlock(refocusSearch: true)
                }
                return true
            case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:)),
                #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)),
                #selector(NSResponder.insertLineBreak(_:)),
                #selector(NSResponder.moveUp(_:)), #selector(NSResponder.moveDown(_:)):
                return true
            default:
                return false
            }
        }
        flushHeldReload()
        // Enter, Esc and arrows belong to the input method while it composes.
        if textView.hasMarkedText() {
            return false
        }
        if handlePageJumpIfMatching(event: currentEventOverride ?? NSApp.currentEvent) {
            return true
        }
        if handleEmojiArrowCommand(commandSelector, textView: textView) {
            return true
        }
        if handleMediaControllerCommand(commandSelector) {
            return true
        }
        if handleInlineQuickAiCommand(commandSelector) {
            return true
        }
        if !actionsAreOpen,
            pageHost?.handleArrowCommand(
                commandSelector, textView: textView, fieldIsEmpty: content.field.stringValue.isEmpty) == true
        {
            return true
        }
        switch commandSelector {
        case #selector(NSResponder.moveUp(_:)):
            moveUpOrRecall()
            return true
        case #selector(NSResponder.moveDown(_:)):
            moveDownOrRecall()
            return true
        case #selector(NSResponder.insertNewline(_:)):
            if pageHost?.triggerConnectSignIn() == true {
                return true
            }
            if pageHost?.handlePdfStudioEnter(hasQuery: !content.field.stringValue.isEmpty) == true {
                return true
            }
            if activateUpdateRowIfSelected() {
                return true
            }
            if activateStoreSelection() {
                return true
            }
            if activatePluginCommandWithArgumentsIfNeeded() {
                return true
            }
            session.activate()
            return true
        case #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)):
            runTertiaryAction()
            return true
        case #selector(NSResponder.insertLineBreak(_:)):
            return true
        case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:)):
            // The hint promises Tab from the root scope: it opens clipboard history with the typed
            // text as its query. Inside dashboards with filter tabs, Tab / Shift+Tab cycles tabs.
            let held = NSApp.currentEvent?.modifierFlags.intersection(.chordModifiers) ?? []
            let delta = commandSelector == #selector(NSResponder.insertBacktab(_:)) ? -1 : 1
            if !actionsAreOpen, held.isEmpty, pageHost?.focusConnectTokenField() == true {
                return true
            }
            if !actionsAreOpen, held.isEmpty || held == .shift {
                if session.scope == .emoji, cycleEmojiCategory(delta: delta) {
                    return true
                }
                if session.scope == .clipboard, content.cycleKindFilter(delta: delta) {
                    return true
                }
                if session.scope != .root, pageHost?.cycleDashboardFilterTab(delta: delta) == true {
                    return true
                }
            }
            if commandSelector == #selector(NSResponder.insertTab(_:)), held.isEmpty, session.scope == .root,
                !actionsAreOpen
            {
                let typed = content.field.stringValue
                if !typed.isEmpty, onQuickAiTab?(typed) == true {
                    return true
                }
                enter(.clipboard, carrying: typed)
            }
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            if launcherOptions.escapeCloses, !quickLook.isOpen, !actionsAreOpen {
                hide(.escape)
                return true
            }
            if dismissActivePageIfPresent() {
                return true
            } else if dismissStoreDrawerIfOpen() {
                return true
            } else if quickLook.isOpen {
                // The preview goes first; the launcher stays.
                quickLook.close()
            } else if actionsAreOpen {
                closeActions()
            } else if !content.field.stringValue.isEmpty {
                // Typed text goes before the scope or the panel, as in every scope: the next Esc
                // leaves or hides. Not undoable.
                transientMessage = nil
                content.field.stringValue = ""
                session.textChanged("")
                pageHost?.applyPdfStudioSearch("")
                refreshContent()
            } else if pageHost?.handlePdfStudioEscape(hasQuery: false) == true {
                return true
            } else if session.scope != .root {
                instantEntryKeyword = nil
                leaveScope()
            } else {
                hide(.escape)
            }
            return true
        case #selector(NSResponder.deleteBackward(_:)):
            guard session.scope != .root, content.field.stringValue.isEmpty else { return false }
            let restoredKeyword = instantEntryKeyword
            instantEntryKeyword = nil
            leaveScope()
            if let restoredKeyword, !restoredKeyword.isEmpty {
                content.field.stringValue = restoredKeyword
                session.textChanged(restoredKeyword)
                if let editor = content.field.currentEditor() {
                    let end = (restoredKeyword as NSString).length
                    editor.selectedRange = NSRange(location: end, length: 0)
                }
                refreshContent()
            }
            return true
        default:
            return false
        }
    }

    /// Routes ⌥↑/⌥↓ and PageUp/PageDown by key event rather than selector so multi-selector
    /// bindings (like macOS's `moveBackward:` + `moveToBeginningOfParagraph:` for ⌥↑) jump once
    /// and leave the field caret untouched.
    private func handlePageJumpIfMatching(event: NSEvent?) -> Bool {
        guard let event, event.type == .keyDown else { return false }
        let mods = event.modifierFlags.intersection(.chordModifiers)
        let key: ListJumpKey?
        switch Int(event.keyCode) {
        case kVK_UpArrow where mods == .option: key = .pageUp
        case kVK_DownArrow where mods == .option: key = .pageDown
        case kVK_PageUp where mods.isEmpty: key = .pageUp
        case kVK_PageDown where mods.isEmpty: key = .pageDown
        default: key = nil
        }
        guard let key else { return false }
        if lastHandledPageEvent !== event {
            lastHandledPageEvent = event
            jumpList(key)
        }
        return true
    }

    func moveUpOrRecall() {
        guard !actionsAreOpen else { return }
        guard (content.field.currentEditor() as? NSTextView)?.hasMarkedText() != true else { return }
        if hasUpdateHomeRow {
            if updateRowSelected {
                if let recalled = session.recallOlder() {
                    updateRowSelected = false
                    applyRecalledQuery(recalled)
                }
                return
            }
            if session.selection == 0 {
                updateRowSelected = true
                syncTableSelection()
                updateFooter()
                return
            }
        }
        if moveStoreSelection(by: -1) {
            return
        }
        if !session.moveSelection(by: -1), let recalled = session.recallOlder() {
            applyRecalledQuery(recalled)
        }
    }

    func moveDownOrRecall() {
        guard !actionsAreOpen else { return }
        guard (content.field.currentEditor() as? NSTextView)?.hasMarkedText() != true else { return }
        if updateRowSelected, hasUpdateHomeRow {
            updateRowSelected = false
            if session.rowCount > 0 {
                session.select(row: 0)
            }
            syncTableSelection()
            updateFooter()
            return
        }
        if moveStoreSelection(by: 1) {
            return
        }
        if !session.moveSelection(by: 1), let recalled = session.recallNewer() {
            applyRecalledQuery(recalled)
        }
    }

    func jumpList(_ key: ListJumpKey) {
        guard !actionsAreOpen else { return }
        guard (content.field.currentEditor() as? NSTextView)?.hasMarkedText() != true else { return }
        let visibleRows = PanelMetrics.visibleRows(forPanelHeight: panel.frame.height)
        if jumpStoreSelection(key, visibleRows: visibleRows) {
            return
        }
        session.jump(key, visibleRows: visibleRows)
    }

    private func applyRecalledQuery(_ query: String) {
        transientMessage = nil
        content.field.stringValue = query
        if !query.isEmpty {
            if let editor = content.field.currentEditor() {
                editor.selectedRange = NSRange(location: 0, length: (query as NSString).length)
            } else if content.field.window != nil {
                content.field.selectText(nil)
            }
            growIfNeeded()
        } else {
            refreshContent()
        }
    }
}

extension LauncherController: NSTableViewDataSource, NSTableViewDelegate {
    public func numberOfRows(in tableView: NSTableView) -> Int {
        layout.lines.count
    }

    public func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row line: Int) -> NSView? {
        guard layout.lines.indices.contains(line) else { return nil }
        let cell: NSView
        switch layout.lines[line] {
        case .header:
            cell =
                (tableView.makeView(withIdentifier: SectionHeaderCellView.identifier, owner: nil)
                    as? SectionHeaderCellView) ?? SectionHeaderCellView(frame: .zero)
        case .hint:
            cell =
                (tableView.makeView(withIdentifier: HintCellView.identifier, owner: nil) as? HintCellView)
                ?? HintCellView(frame: .zero)
        case .updateReady:
            cell =
                (tableView.makeView(withIdentifier: ResultCellView.identifier, owner: nil) as? ResultCellView)
                ?? ResultCellView(frame: .zero)
        case .row(let row):
            // While a files block is held the slot belongs to the fast block, so a row past the copy
            // gets no view for that frame (a reused cell would still show its old row) rather than
            // show a files-block row; the held load makes every view again.
            if heldArrivalNanoseconds != nil, !heldFastRows.rows.indices.contains(row - heldFastRows.start) {
                return nil
            }
            cell =
                (tableView.makeView(withIdentifier: ResultCellView.identifier, owner: nil) as? ResultCellView)
                ?? ResultCellView(frame: .zero)
        }
        configureCell(cell, line: line)
        return cell
    }

    public func tableView(_ tableView: NSTableView, heightOfRow line: Int) -> CGFloat {
        guard layout.lines.indices.contains(line), case .header = layout.lines[line] else {
            return PanelMetrics.rowHeight
        }
        // A header below earlier lines carries the section gap above its text.
        return line == 0 ? PanelMetrics.headerHeight : PanelMetrics.sectionGap + PanelMetrics.headerHeight
    }

    public func tableView(_ tableView: NSTableView, shouldSelectRow line: Int) -> Bool {
        guard layout.lines.indices.contains(line) else { return false }
        switch layout.lines[line] {
        case .row, .updateReady: return true
        case .header, .hint: return false
        }
    }

    public func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        // From the reuse queue, as the cells are: a new row view per row on every block cost the
        // root list a third of its layout time (sampled), with its tracking area and colours.
        if let reused = tableView.makeView(withIdentifier: ResultRowView.identifier, owner: nil) as? ResultRowView {
            return reused
        }
        let view = ResultRowView(frame: .zero)
        view.identifier = ResultRowView.identifier
        return view
    }

    public func tableViewSelectionDidChange(_ notification: Notification) {
        // The keyboard path sets the selection itself; only a click is copied back.
        guard !isSettingSelection else { return }
        let selectedLine = content.table.selectedRow
        if layout.lines.indices.contains(selectedLine), case .updateReady = layout.lines[selectedLine] {
            updateRowSelected = true
            updateFooter()
            return
        }
        guard let row = layout.row(atLine: selectedLine) else { return }
        updateRowSelected = false
        session.select(row: row)
        flushHeldReload()
        if session.scope == .clipboard {
            refreshClipboardPreview()
        } else if session.scope == .calculator {
            refreshCalcHero(shown: content.content)
        }
        updateFooter()
    }
}

extension LauncherController: NSWindowDelegate {
    /// Writes a `resize <w> <h>` probe line for each resize of the shown panel (sizes only), from
    /// the moment the show's own frame set is done until the hide: the real-app suite
    /// holds expanded mode to none and compact mode to its one grow. Written after the next frame,
    /// so the line never lands inside a measured keystroke.
    public func windowDidResize(_ notification: Notification) {
        guard notification.object as? NSWindow === panel, countsResizes else { return }
        let size = panel.frame.size
        probe.afterNextFrame(of: content) { [weak self] _, _, _ in
            self?.probe.write("resize \(Int(size.width)) \(Int(size.height))")
        }
    }

    public func windowDidBecomeKey(_ notification: Notification) {
        keyTimeNanoseconds = uptimeNanoseconds()
        // The real-app Quick Look step reads it: a click on the launcher takes the key back from
        // the preview and keeps it open.
        if quickLook.isOpen {
            probe.write("ql launcher_key=1 preview_key=\(quickLook.isKey ? 1 : 0)")
        }
    }

    public func windowDidResignKey(_ notification: Notification) {
        if (notification.object as? NSWindow) === actionsWindow {
            actionsDidResignKey()
            return
        }
        // The open list's window, Share picker popover, or open/save dialog takes the key on purpose.
        if actionsAreOpen || isSharePickerOpen || PluginFileSaver.isDialogOpen {
            return
        }
        guard quickLook.isOpen else {
            hide(.resignKey)
            return
        }
        // Ordering the preview in takes the key from a launcher whose app is not active, and nobody
        // gets it; the launcher takes it back so its field keeps typing. A click in another app is
        // seen by the mouse monitor, which hides both, as the launcher alone already hides.
        DispatchQueue.main.async { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                // The real-app Quick Look step reads who answers for the preview once it holds the
                // key: "none" would mean its keys reach nobody.
                self.probe.write(
                    "ql controller=\(self.previewControllerName()) key=\(self.quickLook.isKey ? 1 : 0) launcher=\(self.isShown ? 1 : 0)"
                )
                // The launcher is gone: the preview never outlives it.
                guard self.isShown else {
                    self.closePreviewUntilGone(tries: Self.previewCloseTries)
                    return
                }
                guard self.quickLook.isOpen, !self.quickLook.isKey else { return }
                self.panel.makeKey()
            }
        }
    }

    public func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? {
        panel.fieldUndoManager
    }

    /// The list's window lost the key. Closing the list gives it back to the launcher, whose key
    /// may arrive a turn later, so a closed list ends the check. For an open list, which window
    /// has the key now is not documented at this point, so the check waits a turn: the launcher or
    /// the preview keeps everything; anything else hides the launcher, as its own resign does.
    func actionsDidResignKey() {
        guard actionsAreOpen else { return }
        scheduler.schedule(after: .zero) { [weak self] in
            guard let self, self.isShown, self.actionsAreOpen else { return }
            if self.panel.isKeyWindow || self.actionsWindow.isKeyWindow || self.quickLook.isOpen { return }
            self.hide(.resignKey)
        }
    }
}

import AppKit
import FlashCore

extension LauncherController {
    /// Connects emoji grid category pills and tile selection/activation back to `SearchSession`.
    func wireEmojiGridCallbacks() {
        content.emojiGrid.model.columns = windowSizePreset.emojiColumns
        content.emojiGrid.model.onSelectCategory = { [weak self] tag in
            guard let self, self.session.scope == .emoji else { return }
            self.session.setTagFilter(tag)
            self.syncEmojiGrid(block: self.session.block)
            self.updateFooter()
        }
        content.emojiGrid.model.onSelectTile = { [weak self] index in
            guard let self, self.session.scope == .emoji else { return }
            self.session.select(row: index)
            self.content.emojiGrid.model.selectedIndex = self.session.selection
            self.updateFooter()
        }
        content.emojiGrid.model.onActivateTile = { [weak self] index, pick in
            guard let self, self.session.scope == .emoji else { return }
            self.session.select(row: index)
            self.content.emojiGrid.model.selectedIndex = self.session.selection
            self.session.activate(pick: pick)
        }
    }

    /// Updates `windowSizePreset` and active grid column count, re-centering a visible panel cleanly.
    public func applyAppearanceAndWindowSize(_ size: FlashLauncherSize) {
        windowSizePreset = size
        content.emojiGrid.model.columns = size.emojiColumns
        if isShown {
            setPanelFrame()
        }
        content.refreshThemeColors()
        if let actionsView = actionsWindow.contentView {
            Self.propagateThemeAppearance(in: actionsView)
        }
        if isShown && !content.showsEmojiGrid {
            reloadTable()
            syncTableSelection()
        }
        content.needsLayout = true
    }

    /// Synchronizes the emoji grid's value items with `session.block`.
    func syncEmojiGrid(block: RowBlock?) {
        guard session.scope == .emoji else { return }
        content.emojiGrid.model.update(
            from: block,
            selected: session.selection,
            category: session.tagFilter,
            columns: windowSizePreset.emojiColumns)
    }

    /// Cycles emoji categories cleanly on `Tab` / `Shift+Tab`.
    @discardableResult
    public func cycleEmojiCategory(delta: Int) -> Bool {
        guard session.scope == .emoji else { return false }
        let pills = EmojiCategoryPill.allPills
        guard pills.count > 1 else { return false }
        let current = pills.firstIndex { $0.tag == session.tagFilter } ?? 0
        let next = (current + delta + pills.count) % pills.count
        session.setTagFilter(pills[next].tag)
        syncEmojiGrid(block: session.block)
        updateFooter()
        return true
    }

    /// Steps keyboard selection inside the emoji grid cleanly along rows and columns.
    public func moveEmojiSelection(_ direction: EmojiNavDirection) {
        guard session.scope == .emoji, session.rowCount > 0 else { return }
        let next = EmojiGridModel.nextSelection(
            current: session.selection,
            direction: direction,
            count: session.rowCount,
            columns: max(1, windowSizePreset.emojiColumns))
        session.select(row: next)
        content.emojiGrid.model.selectedIndex = session.selection
        updateFooter()
    }

    /// Routes arrow keys while `session.scope == .emoji`: Up/Down always move across rows; Left/Right
    /// move across tiles when the query is empty or caret sits at its boundary.
    func handleEmojiArrowCommand(_ commandSelector: Selector, textView: NSTextView) -> Bool {
        guard session.scope == .emoji, !actionsAreOpen else { return false }
        switch commandSelector {
        case #selector(NSResponder.moveUp(_:)):
            moveEmojiSelection(.up)
            return true
        case #selector(NSResponder.moveDown(_:)):
            moveEmojiSelection(.down)
            return true
        case #selector(NSResponder.moveLeft(_:)):
            let atStart = textView.selectedRange().location == 0 && textView.selectedRange().length == 0
            if content.field.stringValue.isEmpty || atStart {
                moveEmojiSelection(.left)
                return true
            }
            return false
        case #selector(NSResponder.moveRight(_:)):
            let end = (textView.string as NSString).length
            let atEnd = textView.selectedRange().location == end && textView.selectedRange().length == 0
            if content.field.stringValue.isEmpty || atEnd {
                moveEmojiSelection(.right)
                return true
            }
            return false
        default:
            return false
        }
    }

    private static func propagateThemeAppearance(in view: NSView) {
        view.viewDidChangeEffectiveAppearance()
        view.needsDisplay = true
        for subview in view.subviews {
            propagateThemeAppearance(in: subview)
        }
    }
}

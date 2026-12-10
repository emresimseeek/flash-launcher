import AppKit
import FlashCore

extension LauncherController {
    /// Opens a `flash://search` link in `scope` with `text` and no row selected.
    public func openSearchLink(scope: SessionScope, text: String) {
        cancelPopToRoot()
        dismissWebPanelForTransition()
        transientMessage = nil
        closeActions()
        notifyLeavingTransientScope(previous: session.scope, next: scope)
        content.field.stringValue = text
        content.setPlaceholder(
            scope == .files ? "Search files" : PanelContentView.rootPlaceholder
        )
        panel.fieldUndoManager.removeAllActions()
        session.openSearchLink(scope: scope, text: text)
        if isShown {
            refreshContent()
            syncTableSelection()
            panel.makeFirstResponder(content.field)
        } else {
            show()
        }
    }

    /// Opens a `flash://item` link's single-row confirmation block, selected and ready for Enter.
    public func openItemLink(_ block: RowBlock) {
        cancelPopToRoot()
        dismissWebPanelForTransition()
        transientMessage = nil
        closeActions()
        notifyLeavingTransientScope(previous: session.scope, next: .root)
        content.field.stringValue = ""
        content.setPlaceholder(PanelContentView.rootPlaceholder)
        panel.fieldUndoManager.removeAllActions()
        session.showLinkItem(block)
        if isShown {
            refreshContent()
            syncTableSelection()
            panel.makeFirstResponder(content.field)
        } else {
            show()
        }
    }

    /// Shows the launcher with the standard refusal line for an invalid or failed `flash://` link.
    public func showLinkRefused() {
        cancelPopToRoot()
        dismissWebPanelForTransition()
        closeActions()
        resetQuery()
        transientMessage = "That link could not be opened"
        showMessage()
    }
}

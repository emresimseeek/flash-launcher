import AppKit
import FlashCore

/// Holds per-launcher M6a Rich UI state so `LauncherController.swift` stays compact.
@MainActor
public final class RichUIControllerState {
    var toastBanner: PluginToastBannerView?
    var toastDismissWork: (any ScheduledWork)?
    var hudPresenter: PluginHUDPresenter?
    var isShowingPageActions = false
    var pdfStudioActionIds: [String] = []
    var mediaControllerActionIds: [String] = []
    /// Last received in-launcher toast (non-HUD), retained for headless tests.
    public var lastToast: PluginToastEvent?
    /// Last received floating HUD event, retained for headless tests.
    public var lastHUD: PluginToastEvent?
    /// Test hook: overrides the native `NSAlert` confirmation dialog for actions with `confirmTitle`.
    /// Return `true` to confirm execution, `false` to cancel.
    public var confirmActionOverride: (@MainActor (RowAction) -> Bool)?
    /// Test hook: disables creating a real floating `NSPanel` for HUDs in headless unit tests.
    public var headlessHUD = false

    public init() {}
}

extension LauncherController {
    /// Shows a brief floating Space Black Matte HUD pill (non-activating, auto-dismissing)
    /// without touching or polluting the main launcher window.
    public func showHUD(_ title: String, icon: String = "") {
        guard !title.isEmpty else { return }
        handlePluginToast(
            PluginToastEvent(plugin: "flash.tool", style: .success, isHud: true, title: title, icon: icon)
        )
    }

    /// Routes a `FLASH_EVENT_KIND_PLUGIN_TOAST` event to either the floating Space Black Matte
    /// HUD (works even when the launcher is hidden) or the in-launcher non-blocking toast banner.
    public func handlePluginToast(_ event: PluginToastEvent) {
        if event.isHud {
            richUI.lastHUD = event
            let hud =
                richUI.hudPresenter
                ?? PluginHUDPresenter(scheduler: scheduler, headless: richUI.headlessHUD)
            richUI.hudPresenter = hud
            hud.show(event)
            return
        }
        richUI.lastToast = event
        richUI.toastDismissWork?.cancel()
        richUI.toastDismissWork = nil

        let banner = ensureToastBanner()
        banner.show(event)
        if event.style != .animated {
            richUI.toastDismissWork = scheduler.schedule(after: RichUIMetrics.toastDismissDelay) { [weak self] in
                self?.dismissPluginToast()
            }
        }
    }

    /// Dismisses the active in-launcher plugin toast banner.
    public func dismissPluginToast() {
        richUI.toastDismissWork?.cancel()
        richUI.toastDismissWork = nil
        richUI.toastBanner?.dismiss()
    }

    private func ensureToastBanner() -> PluginToastBannerView {
        if let existing = richUI.toastBanner {
            return existing
        }
        let banner = PluginToastBannerView(frame: .zero)
        banner.translatesAutoresizingMaskIntoConstraints = false
        let hostParent = content.scroll.superview ?? content
        hostParent.addSubview(banner)
        let toastBottomOffset = -(PanelMetrics.footerHeight + RichUIMetrics.toastBottomInset)
        NSLayoutConstraint.activate([
            banner.leadingAnchor.constraint(
                equalTo: hostParent.leadingAnchor, constant: RichUIMetrics.toastSideInset),
            banner.trailingAnchor.constraint(
                equalTo: hostParent.trailingAnchor, constant: -RichUIMetrics.toastSideInset),
            banner.bottomAnchor.constraint(
                equalTo: hostParent.bottomAnchor, constant: toastBottomOffset),
        ])
        richUI.toastBanner = banner
        return banner
    }

    /// Lazily fetches and displays the selected row's split-view detail document when the active
    /// plugin block has `splitView == true`.
    func syncRichPluginSplitDetail() {
        guard session.scope.plugin != nil,
            let pageHost,
            pageHost.richUI.state.info.splitView,
            let block = session.block,
            let core
        else {
            return
        }
        let row = session.selection
        guard row >= 0, row < block.count else {
            pageHost.richUI.showSplitDetail(runs: [], in: content)
            return
        }
        let runs = (try? core.pluginRowDetail(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(row))) ?? []
        pageHost.richUI.showSplitDetail(runs: runs, in: content)
    }

    /// Applies a new header filter dropdown value in `.plugin` / `.pluginPage` and re-searches.
    public func applyPluginFilter(_ value: String) {
        guard session.scope.plugin != nil else { return }
        session.pluginFilter = value
        session.pluginCursor = ""
        session.rerunPluginSearch()
    }

    /// Requests the next pagination page using `cursor` in `.plugin` / `.pluginPage`.
    public func loadNextPluginPage(_ cursor: String) {
        guard session.scope.plugin != nil, !cursor.isEmpty else { return }
        session.pluginCursor = cursor
        session.rerunPluginSearch()
    }

    /// Opens the ⌘K action list for PDF Studio, Media Controller, or an active pushed plugin page.
    func openPageActionsIfActive() -> Bool {
        richUI.pdfStudioActionIds = []
        richUI.mediaControllerActionIds = []
        if let pageHost, pageHost.isPdfStudioActive {
            let specs = pageHost.pdfStudioActions()
            guard !specs.isEmpty else { return false }
            richUI.isShowingPageActions = false
            richUI.pdfStudioActionIds = specs.map(\.id)
            let items = specs.enumerated().map { idx, spec in
                PanelActionItem(
                    RowAction(
                        kind: .activate,
                        pick: .primary,
                        shortcut: spec.shortcut,
                        title: spec.title,
                        isDestructive: spec.destructive,
                        actionIndex: UInt32(idx)
                    ),
                    frontApp: shownOverApp)
            }
            content.actionList.show(items, title: "PDF Studio", kind: "Tools")
            content.actionList.isHidden = false
            content.setActionsOpen(true)
            placeActions()
            presenter.showChild(actionsWindow, of: panel)
            actionsWindow.makeFirstResponder(content.actionList.field)
            watchClicksElsewhere()
            return true
        }
        if session.scope == .nowPlaying, content.showsMediaController {
            let specs = mediaControllerActionSpecs()
            guard !specs.isEmpty else { return false }
            richUI.isShowingPageActions = false
            richUI.mediaControllerActionIds = specs.map(\.id)
            let items = specs.enumerated().map { idx, spec in
                PanelActionItem(
                    RowAction(
                        kind: .activate,
                        pick: .primary,
                        shortcut: spec.shortcut,
                        title: spec.title,
                        actionIndex: UInt32(idx)
                    ),
                    frontApp: shownOverApp)
            }
            let title = content.mediaController.selectedTrack?.title ?? "Media Controller"
            content.actionList.show(items, title: title, kind: "Media")
            content.actionList.isHidden = false
            content.setActionsOpen(true)
            placeActions()
            presenter.showChild(actionsWindow, of: panel)
            actionsWindow.makeFirstResponder(content.actionList.field)
            watchClicksElsewhere()
            return true
        }
        guard let active = pageHost?.activePage,
            active.info.kind != .list,
            let core
        else {
            richUI.isShowingPageActions = false
            return false
        }
        guard let actions = try? core.pageActions(plugin: active.plugin, pageNo: active.pageNo),
            !actions.isEmpty
        else {
            return false
        }
        richUI.isShowingPageActions = true
        content.actionList.show(
            actions.map { PanelActionItem($0, frontApp: shownOverApp) },
            title: pluginDisplayName(for: active.plugin),
            kind: "Page")
        content.actionList.isHidden = false
        content.setActionsOpen(true)
        placeActions()
        presenter.showChild(actionsWindow, of: panel)
        actionsWindow.makeFirstResponder(content.actionList.field)
        watchClicksElsewhere()
        return true
    }

    /// Handles M6a confirmation prompts, pushed-page actions, and V3 20-action plugin dispatch.
    /// Returns true when the action was handled (or cancelled by the confirmation prompt).
    func runRichPluginAction(_ action: RowAction) -> Bool {
        if !action.confirmTitle.isEmpty {
            closeActions()
            guard confirmPluginAction(action) else { return true }
        }
        if !richUI.pdfStudioActionIds.isEmpty, let idx = action.actionIndex.map(Int.init),
            richUI.pdfStudioActionIds.indices.contains(idx)
        {
            let actionId = richUI.pdfStudioActionIds[idx]
            richUI.pdfStudioActionIds = []
            closeActions()
            _ = pageHost?.performPdfStudioAction(id: actionId)
            return true
        }
        if !richUI.mediaControllerActionIds.isEmpty, let idx = action.actionIndex.map(Int.init),
            richUI.mediaControllerActionIds.indices.contains(idx)
        {
            let actionId = richUI.mediaControllerActionIds[idx]
            richUI.mediaControllerActionIds = []
            closeActions()
            _ = performMediaControllerAction(id: actionId)
            return true
        }
        if richUI.isShowingPageActions, let active = pageHost?.activePage, let core {
            richUI.isShowingPageActions = false
            closeActions()
            let pick = action.actionIndex ?? action.pick.rawValue
            do {
                let result = try core.pageActivate(plugin: active.plugin, pageNo: active.pageNo, pick: pick)
                performPluginAction(result, from: active.plugin)
            } catch {
                showTransientMessage(error.message)
            }
            return true
        }
        guard action.kind == .activate, let actionIndex = action.actionIndex else {
            return false
        }
        guard let block = session.block, let core else { return false }
        let rowIndex = session.selection
        guard rowIndex >= 0, rowIndex < block.count else { return false }
        let row = block.row(at: rowIndex)
        closeActions()
        do {
            let result = try core.activatePluginAction(
                queryNo: block.queryNo,
                blockNo: block.blockNo,
                row: UInt32(rowIndex),
                actionIndex: actionIndex
            )
            session(session, perform: result, row: row)
        } catch {
            showTransientMessage(error.message)
        }
        return true
    }

    private func confirmPluginAction(_ action: RowAction) -> Bool {
        if let override = richUI.confirmActionOverride {
            return override(action)
        }
        let alert = NSAlert()
        alert.alertStyle = action.isDestructive ? .critical : .warning
        alert.messageText = action.confirmTitle
        if !action.confirmMessage.isEmpty {
            alert.informativeText = action.confirmMessage
        }
        let primaryTitle = action.confirmPrimary.isEmpty ? action.title : action.confirmPrimary
        alert.addButton(withTitle: primaryTitle)
        alert.addButton(withTitle: "Cancel")
        return alert.runModal() == .alertFirstButtonReturn
    }
}

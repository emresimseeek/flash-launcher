import AppKit
import Carbon.HIToolbox
import FlashCore

struct WebPanelActionsSignature: Equatable {
    let title: String
    let kinds: [RowActionKind]
}

extension LauncherController {
    public var isShowingWebPanel: Bool { webPanel?.isShown == true }
    public var isPresentingWebPanel: Bool { webPanel?.hasPresentation == true || content.showsWebPanel }

    func wireWebPanelCallbacks() {
        webPanel?.onStateChanged = { [weak self] in self?.syncWebPanelUI() }
        webPanel?.onFreedWhileHidden = { [weak self] in
            guard let self, !self.isShown else { return }
            self.resetQuery()
            self.homeInputsChanged()
        }
        webPanel?.onTiming = { [weak self] line in self?.probe.write(line) }
    }

    func prepareWebPanelForShow() -> Bool {
        if webPanel?.isKept == true {
            webPanel?.onShow()
        }
        return webPanel?.hasPresentation == true
    }

    func focusWebPanelAfterShow() {
        if webPanel?.isShown == true {
            if content.isEditingWebAddress {
                panel.makeFirstResponder(content.webAddressField)
            } else if let hostView = webPanel?.hostView {
                panel.makeFirstResponder(hostView)
            }
        } else if !content.showsWebPanel, content.field.currentEditor() == nil {
            panel.makeFirstResponder(content.field)
        }
    }

    func handleHideForWebPanel() -> Bool {
        if content.isEditingWebAddress {
            content.setWebAddressEditing(false)
        }
        if webPanel?.isShown == true {
            webPanel?.onHide()
        } else if content.showsWebPanel {
            webPanel?.free()
            content.webPanelContainer.attach(nil)
            content.hideWebPanelContent()
        }
        return webPanel?.isKept == true
    }

    func dismissWebPanelForTransition() {
        guard webPanel?.isKept == true || webPanel?.hasPresentation == true || content.showsWebPanel else {
            return
        }
        closeActions()
        lastWebPanelActionsSignature = nil
        webPanel?.free()
        content.webPanelContainer.attach(nil)
        if content.showsWebPanel {
            content.hideWebPanelContent()
        }
    }

    func updateWebPanelFooterIfNeeded() -> Bool {
        guard isPresentingWebPanel else { return false }
        let hasURL = !(webPanel?.currentURL.isEmpty ?? true)
        let zoomPct = Int(
            ((webPanel?.pageZoom ?? SurfaceCraftMetrics.webDefaultZoom) * SurfaceCraftMetrics.webZoomPercentScale)
                .rounded())
        if isShowingWebPanel {
            content.showWebPanelFooter(hasURL: hasURL, showActions: true, zoomPercent: zoomPct)
        } else {
            let canOpenInBrowser =
                webPanel?.statusMessage == WebPanelController.StatusWords.refused && hasURL
            content.showWebPanelFooter(hasURL: canOpenInBrowser, showActions: false, zoomPercent: zoomPct)
        }
        return true
    }

    /// Opens `url` in the in-app web panel, expanding cleanly to the `.browser` preset.
    public func openWebPanel(url: String, initialTitle: String = "") {
        guard let webPanel else { return }
        let openStartNs = uptimeNanoseconds()
        session.holdSelectedItemKey()
        closeActions()
        closeOverlays()
        pageHost?.setOverlaySuspended(true)
        lastWebPanelActionsSignature = nil
        let opened = webPanel.open(url: url, initialTitle: initialTitle)
        let wasCompact = !session.isExpanded && !grown
        grown = true
        if !isShown {
            show()
        } else if wasCompact || activeWindowPreset != .browser {
            setPanelFrame(animate: !wasCompact)
        }
        syncWebPanelUI()
        if opened, let hostView = webPanel.hostView {
            panel.makeFirstResponder(hostView)
        }
        if opened, probe.isEnabled {
            probe.afterNextFrame(of: content) { [weak self] target, _, _ in
                let elapsedNs = target >= openStartNs ? target - openStartNs : 0
                self?.probe.write("web=open frame_ms=\(elapsedNs / 1_000_000)")
            }
        }
    }

    /// Closes the in-app web panel, freeing its web view and returning to the launcher list.
    public func closeWebPanel() {
        closeActions()
        lastWebPanelActionsSignature = nil
        webPanel?.close()
        content.webPanelContainer.attach(nil)
        content.hideWebPanelContent()
        pageHost?.setOverlaySuspended(false)
        if isShown {
            syncWindowPreset(animate: true)
            refreshContent()
            updateFooter()
            panel.makeFirstResponder(content.field)
        }
    }

    /// Immediately frees any live or kept web view (used by Settings "Clear Website Data" and quit).
    public func freeWebPanel() {
        closeActions()
        lastWebPanelActionsSignature = nil
        webPanel?.free()
        content.webPanelContainer.attach(nil)
        if content.showsWebPanel {
            content.hideWebPanelContent()
            pageHost?.setOverlaySuspended(false)
            if isShown {
                syncWindowPreset(animate: true)
                refreshContent()
                updateFooter()
                panel.makeFirstResponder(content.field)
            }
        }
    }

    /// Focuses the Mini Browser inline URL/search bar (`⌘L` or click on host pill).
    public func beginWebAddressEdit() {
        guard isShowingWebPanel, let webPanel else { return }
        if actionsAreOpen {
            closeActions()
        }
        content.setWebAddressEditing(true, currentURL: webPanel.currentURL)
    }

    func submitWebAddress(_ raw: String) {
        guard let webPanel else { return }
        if webPanel.navigate(input: raw), let hostView = webPanel.hostView {
            panel.makeFirstResponder(hostView)
        }
    }

    func cancelWebAddressEdit() {
        if let hostView = webPanel?.hostView {
            panel.makeFirstResponder(hostView)
        }
    }

    /// Synchronizes the search row, web container, progress line, and footer with `webPanel`.
    public func syncWebPanelUI() {
        guard let webPanel else { return }
        let zoomPct = Int((webPanel.pageZoom * SurfaceCraftMetrics.webZoomPercentScale).rounded())
        if webPanel.isShown {
            content.webPanelContainer.attach(webPanel.hostView)
            content.showWebPanelContent(
                title: webPanel.displayTitle,
                host: webPanel.hostLabel,
                isNotSecure: webPanel.isNotSecure,
                statusMessage: webPanel.statusMessage,
                isLoading: webPanel.isLoading,
                progress: webPanel.estimatedProgress,
                canGoBack: webPanel.canGoBack,
                canGoForward: webPanel.canGoForward
            )
            content.showWebPanelFooter(
                hasURL: !webPanel.currentURL.isEmpty, showActions: true, zoomPercent: zoomPct)
            let editingAddress =
                content.isEditingWebAddress
                || Self.isResponder(panel.firstResponder, inside: content.webAddressField)
            if isShown, !actionsAreOpen, !editingAddress, let hostView = webPanel.hostView,
                !Self.isResponder(panel.firstResponder, inside: hostView)
            {
                panel.makeFirstResponder(hostView)
            }
            if actionsAreOpen {
                refreshWebPanelActions()
            }
        } else if isShown,
            let statusMessage = webPanel.statusMessage,
            statusMessage == WebPanelController.StatusWords.terminated
                || statusMessage == WebPanelController.StatusWords.refused
        {
            if actionsAreOpen {
                closeActions()
            }
            content.webPanelContainer.attach(nil)
            content.showWebPanelContent(
                title: webPanel.displayTitle,
                host: webPanel.hostLabel,
                isNotSecure: webPanel.isNotSecure,
                statusMessage: statusMessage,
                isLoading: false,
                progress: 0,
                canGoBack: false,
                canGoForward: false
            )
            let canOpenInBrowser =
                statusMessage == WebPanelController.StatusWords.refused && !webPanel.currentURL.isEmpty
            content.showWebPanelFooter(hasURL: canOpenInBrowser, showActions: false, zoomPercent: zoomPct)
        } else if content.showsWebPanel {
            content.webPanelContainer.attach(nil)
            content.hideWebPanelContent()
            if isShown {
                syncWindowPreset(animate: true)
                refreshContent()
                updateFooter()
                panel.makeFirstResponder(content.field)
            }
        }
    }

    private static func isResponder(_ responder: NSResponder?, inside view: NSView) -> Bool {
        responder === view || (responder as? NSView)?.isDescendant(of: view) == true
    }

    func handleWebPanelCommand(_ command: PanelCommand) {
        switch command {
        case .hide:
            hide(.command)
        case .settings:
            hide(.action)
            onOpenSettings?(.general)
        case .actions:
            guard isShowingWebPanel else { return }
            if content.actionList.isHidden {
                openWebPanelActions()
            } else {
                closeActions()
            }
        case .alternate:
            if isShowingWebPanel {
                let primaryEnter = Shortcut(.enter, hasPrimary: true)
                if let action = webPanel?.actions().first(where: { $0.shortcut == primaryEnter }) {
                    performWebPanelAction(action.kind)
                }
            } else if webPanel?.statusMessage == WebPanelController.StatusWords.refused,
                !(webPanel?.currentURL.isEmpty ?? true)
            {
                performWebPanelAction(.openInBrowser)
            }
        default:
            break
        }
    }

    @discardableResult
    func performWebPanelShortcut(_ shortcut: Shortcut) -> Bool {
        guard isShowingWebPanel, let webPanel else { return false }
        if shortcut == Shortcut(.letter("L"), hasPrimary: true) {
            beginWebAddressEdit()
            return true
        }
        if let action = webPanel.actions().first(where: { $0.shortcut == shortcut }) {
            performWebPanelAction(action.kind)
            return true
        }
        return false
    }

    /// Intercepts Flash-owned keys before `WKWebView` or page scripts can swallow them.
    func handleWebPanelKeyEvent(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection(.chordModifiers)
        if Int(event.keyCode) == kVK_Escape, mods.isEmpty {
            if actionsAreOpen {
                closeActions()
                return true
            }
            if content.isEditingWebAddress {
                content.setWebAddressEditing(false)
                cancelWebAddressEdit()
                return true
            }
            if isPresentingWebPanel {
                closeWebPanel()
                return true
            }
            return false
        }
        if !isPresentingWebPanel {
            if !actionsAreOpen, mods == .command, pageHost?.isPdfStudioActive == true {
                if pageHost?.handlePdfStudioZoomKey(characters: event.charactersIgnoringModifiers) == true {
                    return true
                }
            }
            return false
        }
        // Direct keyboard-first browser shortcuts: ⌘L (address bar), ⌘+/⌘=/⌘-/⌘0 (zoom).
        if isShowingWebPanel, mods == .command {
            let chars = event.charactersIgnoringModifiers?.lowercased()
            switch chars {
            case "l":
                beginWebAddressEdit()
                return true
            case "+", "=":
                webPanel?.zoomIn()
                return true
            case "-":
                webPanel?.zoomOut()
                return true
            case "0":
                webPanel?.zoomReset()
                return true
            default:
                break
            }
        }
        // While editing the inline URL bar, let standard edit keys reach `webAddressField`.
        if content.isEditingWebAddress {
            return false
        }
        guard
            let command = PanelCommand.forKey(
                characters: event.charactersIgnoringModifiers,
                modifiers: event.modifierFlags,
                keyCode: event.keyCode,
                vimKeys: false)
        else { return false }
        switch command {
        case .hide, .settings, .actions, .alternate:
            handleWebPanelCommand(command)
            return true
        case .rowShortcut(let shortcut):
            return performWebPanelShortcut(shortcut)
        default:
            return false
        }
    }

    func openWebPanelActions() {
        guard let webPanel else { return }
        if content.isEditingWebAddress {
            content.setWebAddressEditing(false)
        }
        let actions = webPanel.actions()
        guard !actions.isEmpty else { return }
        openWithPath = nil
        lastWebPanelActionsSignature = WebPanelActionsSignature(
            title: webPanel.displayTitle, kinds: actions.map(\.kind))
        content.actionList.show(
            actions.map { PanelActionItem($0, frontApp: shownOverApp) },
            title: webPanel.displayTitle,
            kind: "Browser"
        )
        content.actionList.isHidden = false
        content.setActionsOpen(true)
        placeActions()
        presenter.showChild(actionsWindow, of: panel)
        actionsWindow.makeFirstResponder(content.actionList.field)
        watchClicksElsewhere()
    }

    private func refreshWebPanelActions() {
        guard let webPanel, actionsAreOpen else { return }
        let actions = webPanel.actions()
        if actions.isEmpty {
            closeActions()
            return
        }
        let sig = WebPanelActionsSignature(title: webPanel.displayTitle, kinds: actions.map(\.kind))
        guard sig != lastWebPanelActionsSignature else { return }
        lastWebPanelActionsSignature = sig
        content.actionList.refresh(
            actions.map { PanelActionItem($0, frontApp: shownOverApp) },
            title: webPanel.displayTitle,
            kind: "Browser"
        )
        placeActions()
    }

    func performWebPanelAction(_ kind: RowActionKind) {
        closeActions()
        guard let webPanel else { return }
        webPanel.performAction(kind)
        switch kind {
        case .openInBrowser, .saveAsQuicklink:
            hide(.action)
        case .copyUrl:
            showTransientFooterToast("Copied URL to clipboard")
            syncWebPanelUI()
        default:
            syncWebPanelUI()
        }
    }

    private func showTransientFooterToast(_ message: String) {
        handlePluginToast(
            PluginToastEvent(
                plugin: "web",
                style: .success,
                isHud: false,
                title: message,
                icon: "check"
            ))
    }
}

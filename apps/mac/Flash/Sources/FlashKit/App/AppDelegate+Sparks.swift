import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Flash Sparks autonomous multi-agent workspace controller, standalone window, and opt-in HUD.
    public var sparks: SparksController? {
        get { model.sparks }
        set { model.sparks = newValue }
    }

    public var sparksWindow: SparksWindowController? {
        get { model.sparksWindow }
        set { model.sparksWindow = newValue }
    }

    public var sparksHud: SparksPresenceHudController? {
        get { model.sparksHud }
        set { model.sparksHud = newValue }
    }

    func wireSparks(core: CoreClient) {
        let controller = SparksController(core: core, log: services.log)
        controller.onStatus = { [weak self] text in self?.showToolStatus(text) }
        controller.onStateChanged = { [weak self] state in self?.syncSparksPresence(state) }

        let window = SparksWindowController(
            controller: controller,
            activator: services.activator,
            scheduler: services.scheduler,
            probe: probe,
            registry: hostedWindows
        )
        window.orderFront = services.orderWindow
        window.onOpenSettings = { [weak self] in self?.openSettings(.ai) }

        let hud = SparksPresenceHudController()
        hud.onOpenSparks = { [weak self] threadId in
            self?.openSparks(threadId: threadId)
        }
        hud.onQuickApprove = { [weak self] approvalId, decision in
            guard let self, let sparks = self.sparks else { return }
            let envId = sparks.presence?.topApproval?.environmentId
            if let envId, !envId.isEmpty, envId != "local" {
                Task { @MainActor in
                    _ = await sparks.decideApprovalAsync(approvalId: approvalId, decision: decision)
                }
            } else {
                _ = sparks.decideApproval(approvalId: approvalId, decision: decision)
            }
        }

        self.sparks = controller
        self.sparksWindow = window
        self.sparksHud = hud
        controller.refresh()
    }

    /// `.agentsChanged`: refreshes Sparks state, open window, Menu Bar inbox summary, and opt-in HUD.
    func sparksCoreChanged() {
        sparks?.coreChanged()
        sparksWindow?.coreChanged()
    }

    /// Syncs Menu Bar presence lines and opt-in Ambient Presence HUD pill from the latest `SparksState`.
    func syncSparksPresence(_ state: SparksState) {
        let p = state.presence
        let remoteEnvId = p.topApproval?.environmentId.flatMap { !$0.isEmpty && $0 != "local" ? $0 : nil }
        let remoteLabel = remoteEnvId.map { id in
            state.environments.first { $0.id == id }?.label ?? id
        }
        if p.isIdle {
            model.sparksPresenceLabel = "Sparks \u{00B7} Idle"
        } else if let remoteLabel {
            model.sparksPresenceLabel = "Sparks \u{00B7} \(remoteLabel) \u{00B7} \(p.pillLabel)"
        } else {
            model.sparksPresenceLabel = "Sparks \u{00B7} \(p.pillLabel)"
        }
        model.sparksTopApprovalId = p.topApproval?.approvalId
        model.sparksTopApprovalTool = p.topApproval?.toolName
        model.sparksPrimaryThreadId = p.primaryThreadId
        sparksHud?.update(
            presence: p,
            enabled: state.enabled && state.settings.ambientHudEnabled,
            remoteMachineLabel: remoteLabel
        )
    }

    /// Routes launcher commands for Flash Sparks.
    func runSparksCommand(_ name: String) {
        switch name {
        case "sparks_open":
            openSparks()
        case "sparks_new":
            openSparks(createNewThread: true)
        case "sparks_automations":
            openSparks(tab: .automations)
        case "sparks_mcp":
            openSparks(tab: .mcp)
        default:
            break
        }
    }

    public func openSparks(
        tab: SparksSidebarTab? = nil,
        threadId: String? = nil,
        createNewThread: Bool = false
    ) {
        controller?.hide(.action)
        let workspace = sparksWindow?.show(tab: tab, threadId: threadId)
        if createNewThread {
            workspace?.createNewThread()
        }
    }

    /// 1-click "Promote to Sparks" from Flash AI Chat: promotes `chatID` into a Sparks thread inside
    /// the first registered workspace (or prompts to add a workspace if none exist yet).
    public func promoteAiChatToSparks(chatID: String) {
        guard let sparks else { return }
        sparks.ensureLoaded()
        var projectId = sparks.projects.first?.id
        if projectId == nil {
            let panel = NSOpenPanel()
            panel.canChooseDirectories = true
            panel.canChooseFiles = false
            panel.allowsMultipleSelection = false
            panel.prompt = "Select Workspace"
            panel.message = "Choose a workspace folder for the promoted Flash Sparks thread."
            if panel.runModal() == .OK, let url = panel.url,
                let added = sparks.addProject(rootPath: url.path(percentEncoded: false))
            {
                projectId = added.id
            }
        }
        guard let pid = projectId,
            let thread = sparks.promoteFromChat(chatId: chatID, projectId: pid)
        else { return }
        openSparks(tab: .threads, threadId: thread.id)
    }

    func approveTopSparksRequest(decision: String) {
        guard let aid = model.sparksTopApprovalId, let sparks else { return }
        let envId = sparks.presence?.topApproval?.environmentId
        if let envId, !envId.isEmpty, envId != "local" {
            Task { @MainActor in
                _ = await sparks.decideApprovalAsync(approvalId: aid, decision: decision)
            }
        } else {
            _ = sparks.decideApproval(approvalId: aid, decision: decision)
        }
    }

    func shutdownSparks() {
        sparksHud?.close()
        sparksHud = nil
        sparksWindow?.close()
        sparksWindow = nil
        sparks?.detach()
        sparks = nil
    }
}

import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Flash MCP Hub controller, stored on `model` alongside Flash AI and other tools.
    public var mcp: McpController? {
        get { model.mcp }
        set { model.mcp = newValue }
    }

    public var mcpHub: McpHubWindowController? {
        get { model.mcpHub }
        set { model.mcpHub = newValue }
    }

    func wireMcp(core: CoreClient) {
        let controller = McpController(core: core, log: services.log)
        controller.onStatus = { [weak self] text in self?.showToolStatus(text) }
        controller.onStateChanged = { [weak self] state in self?.syncMcpMenuState(state) }

        let hub = McpHubWindowController(
            mcp: controller, activator: services.activator, scheduler: services.scheduler, probe: probe,
            registry: hostedWindows)
        hub.orderFront = services.orderWindow
        hub.onOpenSettings = { [weak self] in self?.openSettings(.mcpHub) }

        self.mcp = controller
        self.mcpHub = hub
    }

    /// `.mcpChanged`: refreshes MCP Hub state, open Settings > MCP Hub page, and Menu Bar status.
    func mcpCoreChanged() {
        mcp?.coreChanged()
        settingsModel?.mcpSettings.reloadState()
    }

    /// Syncs the Menu Bar gateway status indicator from the latest `McpState`.
    func syncMcpMenuState(_ state: McpState) {
        model.isMcpGatewayRunning = state.isGatewayActive
        model.mcpGatewaySummary =
            state.isGatewayActive
            ? "MCP Gateway \u{00B7} \(state.modeLabel) (:\(state.port))"
            : "MCP Gateway \u{00B7} Stopped"
    }

    /// Routes all 8 built-in `mcp_*` launcher commands.
    func runMcpCommand(_ name: String) {
        switch name {
        case "mcp_hub":
            openMcpHub(tab: .overview)
        case "mcp_toggle_gateway":
            toggleMcpGateway()
        case "mcp_sync_clients":
            openMcpHub(tab: .sync)
        case "mcp_watch":
            openMcpHub(tab: .watch)
        case "mcp_acl":
            openMcpHub(tab: .acl)
        case "mcp_doctor":
            openMcpHub(tab: .doctor)
        case "mcp_add_server":
            openMcpHub(tab: .overview, openAddServer: true)
        case "mcp_settings":
            openSettings(.mcpHub)
        default:
            break
        }
    }

    public func openMcpHub(tab: McpHubTab = .overview, openAddServer: Bool = false) {
        controller?.hide(.action)
        _ = mcpHub?.show(tab: tab, openAddServer: openAddServer)
    }

    public func toggleMcpGateway() {
        controller?.hide(.action)
        _ = mcp?.toggleGateway()
    }

    func shutdownMcp() {
        mcpHub?.close()
        mcpHub = nil
        mcp?.detach()
        mcp = nil
    }
}

import AppKit
import Foundation
import Observation

/// View state for the floating Liquid Glass Flash MCP Hub window.
@MainActor
@Observable
public final class McpHubModel {
    public static let localServerSelectionID = "__flash_local__"

    @ObservationIgnored public let mcp: McpController
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?

    public var selectedTab: McpHubTab = .overview
    public var selectedServerID: String = McpHubModel.localServerSelectionID
    public var showingServerEditor = false
    public var serverDraft = McpServerDraft()
    public var watchServerFilter = ""
    public var watchClientFilter = ""
    public var watchKindFilter = ""
    public var watchSearchText = ""

    public init(mcp: McpController) {
        self.mcp = mcp
    }

    public func selectServer(_ id: String) {
        selectedServerID = id
    }

    public var selectedUpstreamServer: McpServerSummary? {
        guard selectedServerID != Self.localServerSelectionID else { return nil }
        return mcp.state?.servers.first { $0.name == selectedServerID }
    }

    public func openNewServer() {
        serverDraft = McpServerDraft()
        showingServerEditor = true
    }

    public func openEditServer(_ server: McpServerSummary) {
        serverDraft = McpServerDraft(editing: server)
        showingServerEditor = true
    }

    public func saveServerDraft() {
        let savedName = serverDraft.name.trimmingCharacters(in: .whitespacesAndNewlines)
        if mcp.saveServer(serverDraft) {
            showingServerEditor = false
            serverDraft = McpServerDraft()
            if !savedName.isEmpty {
                selectedServerID = savedName
            }
        }
    }

    public func refreshWatchFiltered() {
        mcp.refreshWatch(
            limit: McpMetrics.watchDefaultLimit,
            server: watchServerFilter,
            client: watchClientFilter,
            kind: watchKindFilter)
    }

    public func clearWatchFilters() {
        watchServerFilter = ""
        watchClientFilter = ""
        watchKindFilter = ""
        watchSearchText = ""
        refreshWatchFiltered()
    }

    public func loadForTab(_ tab: McpHubTab) {
        selectedTab = tab
        switch tab {
        case .overview:
            mcp.refresh()
            mcp.refreshLocalTools()
        case .sync:
            mcp.refresh()
            mcp.previewSync()
        case .acl:
            mcp.refresh()
            mcp.loadAcl()
        case .watch:
            refreshWatchFiltered()
        case .doctor:
            _ = mcp.runDoctor(probe: false)
        }
    }
}

/// Owns the floating Liquid Glass Flash MCP Hub window while it is open.
///
/// Appears in Dock / ⌘Tab via `HostedWindows` (`showsInDock: true`). Enables core Live Watch
/// tailing (`watch_set_active(true)`) while open and disables it immediately on close so there
/// is zero background polling when the window is closed.
@MainActor
public final class McpHubWindowController {
    private let hosted: HostedWindowController
    private let mcp: McpController

    public private(set) var model: McpHubModel?
    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }
    public var onOpenSettings: (@MainActor () -> Void)?

    public var orderFront: @MainActor (NSWindow) -> Void {
        get { hosted.orderFront }
        set { hosted.orderFront = newValue }
    }

    public var isKey: @MainActor (NSWindow) -> Bool {
        get { hosted.isKey }
        set { hosted.isKey = newValue }
    }

    public init(
        mcp: McpController, activator: AppActivator, scheduler: Scheduler, probe: TimingProbe?,
        registry: HostedWindows
    ) {
        self.mcp = mcp
        hosted = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Flash MCP Hub", identifier: "flash.mcp.hub",
                size: NSSize(width: McpMetrics.windowWidth, height: McpMetrics.windowHeight),
                autosaveName: "FlashMcpHubWindow",
                minSize: NSSize(width: McpMetrics.windowMinWidth, height: McpMetrics.windowMinHeight),
                unifiedToolbar: true,
                cornerRadius: SettingsSidebarMetrics.windowCornerRadius,
                contentIgnoresSafeArea: true,
                showsInDock: true
            ),
            activator: activator, scheduler: scheduler, probe: probe, registry: registry)
        hosted.onClose = { [weak self] in
            self?.mcp.setWatchActive(false)
            self?.model = nil
        }
    }

    @discardableResult
    public func show(tab: McpHubTab = .overview, openAddServer: Bool = false) -> McpHubModel {
        let active: McpHubModel
        if let model {
            active = model
        } else {
            active = McpHubModel(mcp: mcp)
            active.onOpenSettings = { [weak self] in self?.onOpenSettings?() }
            model = active
        }
        mcp.ensureLoaded()
        mcp.setWatchActive(true)
        active.loadForTab(tab)
        if openAddServer {
            active.openNewServer()
        }
        hosted.show(McpHubView(model: active), model: active)
        if let window = hosted.window {
            window.level = .floating
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        }
        return active
    }

    public func close() {
        hosted.close()
        mcp.setWatchActive(false)
        model = nil
    }
}

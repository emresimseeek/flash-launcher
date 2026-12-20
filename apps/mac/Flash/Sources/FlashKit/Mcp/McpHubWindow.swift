import AppKit
import SwiftUI

/// Main Flash MCP Hub floating Liquid Glass window: compact top status header + segmented tab
/// switcher, master-detail Servers inspector, Client Sync, Access Control, Live Watch, and Doctor.
struct McpHubView: View {
    @Bindable var model: McpHubModel
    @State private var hoveredServerID: String?
    @State private var copiedEndpoint = false

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ZStack {
            FlashStyle.bgWindow
                .ignoresSafeArea()
                .allowsHitTesting(false)
            FlashStyle.settingsWindowFill(dark: isDark)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            VStack(spacing: 0) {
                topStatusBar
                Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
                tabBody
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
                footerBar
            }
            .ignoresSafeArea()
        }
        .scrollEdgeEffectHidden()
        .foregroundStyle(FlashStyle.textPrimary)
        .sheet(isPresented: $model.showingServerEditor) {
            McpServerEditorSheet(model: model)
        }
        .accessibilityIdentifier("flash.mcp.hub")
    }

    // MARK: Unified Top Status Bar

    private var topStatusBar: some View {
        let state = model.mcp.state
        let running = model.mcp.isGatewayRunning
        let driftCount = state?.counts.driftWarnings ?? 0
        return HStack(spacing: McpMetrics.spaceMedium) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Circle()
                    .fill(running ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
                VStack(alignment: .leading, spacing: 0) {
                    Text(state?.modeLabel ?? "Stopped")
                        .font(FlashTextStyle.captionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(McpMetrics.singleLine)
                    Text(
                        verbatim: state.map { "\($0.bindHost):\(String($0.port))" }
                            ?? "127.0.0.1:\(String(McpMetrics.defaultPort))"
                    )
                    .font(McpMetrics.monoSmallFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(McpMetrics.singleLine)
                }

                McpPillButton(
                    title: running ? "Stop" : "Start",
                    symbol: running ? "stop.fill" : "play.fill",
                    prominent: !running,
                    identifier: "flash.mcp.gateway.toggle"
                ) {
                    _ = model.mcp.toggleGateway()
                }

                Menu {
                    if running {
                        Button("Restart Gateway") { _ = model.mcp.restartGateway() }
                    }
                    Button("Copy Auth Token") { _ = model.mcp.copyToken() }
                    Button("Rotate Auth Token") { _ = model.mcp.rotateToken() }
                    Divider()
                    Button("Open MCP Settings") { model.onOpenSettings?() }
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .accessibilityIdentifier("flash.mcp.gateway.more")
            }

            Spacer(minLength: 0)

            segmentedTabBar(driftCount: driftCount)
        }
        .padding(.leading, McpMetrics.trafficLightLeadingClearance)
        .padding(.trailing, McpMetrics.spaceMedium)
        .frame(height: McpMetrics.topBarHeight)
        .background(McpGlassBackdrop(cornerRadius: 0, isDark: isDark, isSidebar: false))
    }

    private func segmentedTabBar(driftCount: Int) -> some View {
        let trackShape = RoundedRectangle(cornerRadius: McpMetrics.segmentRadius, style: .continuous)
        return HStack(spacing: McpMetrics.spaceExtraSmall) {
            ForEach(McpHubTab.allCases) { tab in
                let selected = model.selectedTab == tab
                let label = tab == .overview ? "Servers" : tab.rawValue
                let segShape = RoundedRectangle(cornerRadius: McpMetrics.pillRadius, style: .continuous)
                Button {
                    model.loadForTab(tab)
                } label: {
                    HStack(spacing: McpMetrics.spaceExtraSmall) {
                        Image(systemName: tab.symbol)
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(selected ? FlashStyle.accentText : FlashStyle.textSecondary)
                        Text(label)
                            .font(FlashTextStyle.onboardingCaptionMedium)
                            .foregroundStyle(selected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                            .lineLimit(McpMetrics.singleLine)
                        if tab == .overview && driftCount > 0 {
                            Circle()
                                .fill(FlashStyle.statusWarning)
                                .frame(width: McpMetrics.smallDotSize, height: McpMetrics.smallDotSize)
                        } else if tab == .watch && model.mcp.isWatchActive {
                            Circle()
                                .fill(FlashStyle.statusSuccess)
                                .frame(width: McpMetrics.smallDotSize, height: McpMetrics.smallDotSize)
                        }
                    }
                    .padding(.horizontal, McpMetrics.segmentPadH)
                    .padding(.vertical, McpMetrics.segmentPadV)
                    .background(
                        segShape.fill(selected ? McpMetrics.segmentActiveFill(dark: isDark) : FlashStyle.clear)
                    )
                    .contentShape(segShape)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.mcp.tab.\(tab.axName)")
            }
        }
        .padding(McpMetrics.segmentTrackPad)
        .background(
            trackShape
                .fill(McpMetrics.segmentTrackFill(dark: isDark))
                .overlay(
                    trackShape.strokeBorder(
                        McpMetrics.glassCardBorder(dark: isDark), lineWidth: McpMetrics.dividerWidth))
        )
    }

    private var footerBar: some View {
        HStack(spacing: McpMetrics.spaceSmall) {
            if let error = model.mcp.errorText {
                Text(error)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .lineLimit(McpMetrics.singleLine)
            } else if let notice = model.mcp.noticeText {
                Text(notice)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(McpMetrics.singleLine)
            } else if let counts = model.mcp.state?.counts {
                Text(
                    "\(counts.enabledServers)/\(counts.servers) servers enabled \u{00B7} \(counts.syncedClients) synced clients"
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(McpMetrics.singleLine)
            }
            Spacer(minLength: 0)
            if let path = model.mcp.state?.configPath, !path.isEmpty {
                Text(path)
                    .font(McpMetrics.monoSmallFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(McpMetrics.singleLine)
            }
        }
        .padding(.horizontal, McpMetrics.spaceMedium)
        .frame(height: McpMetrics.footerHeight)
        .background(McpMetrics.glassCardFill(dark: isDark))
    }

    // MARK: Tabs

    @ViewBuilder
    private var tabBody: some View {
        switch model.selectedTab {
        case .overview:
            serversMasterDetailView
        case .sync:
            McpSyncView(model: model)
        case .acl:
            McpAclView(model: model)
        case .watch:
            McpWatchView(model: model)
        case .doctor:
            doctorView
        }
    }

    // MARK: Master-Detail Servers View

    private var serversMasterDetailView: some View {
        let state = model.mcp.state
        return HStack(spacing: 0) {
            serverListPane(state)
                .padding([.top, .leading, .bottom], SettingsSidebarMetrics.inset)
            inspectorPane(state)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .accessibilityIdentifier("flash.mcp.overview")
    }

    private func serverListPane(_ state: McpState?) -> some View {
        let shape = RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
        let servers = state?.servers ?? []
        let localToolsCount = model.mcp.localTools?.tools.count ?? 0
        return VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack {
                Text("Servers")
                    .font(FlashTextStyle.settingsSection)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: 0)
                McpPillButton(
                    title: "Add", symbol: "plus", prominent: true, identifier: "flash.mcp.server.add"
                ) {
                    model.openNewServer()
                }
            }
            .padding(.horizontal, McpMetrics.spaceMedium)
            .padding(.top, McpMetrics.spaceMedium)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    serverListRow(
                        id: McpHubModel.localServerSelectionID,
                        title: "Flash Local MCP",
                        transport: "LOCAL",
                        enabled: state?.localServerEnabled ?? true,
                        toolCount: localToolsCount,
                        hasDrift: false,
                        isBuiltIn: true)

                    if !servers.isEmpty {
                        Text("Upstream Servers")
                            .font(FlashTextStyle.captionMedium)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .padding(.horizontal, McpMetrics.spaceSmall)
                            .padding(.top, McpMetrics.spaceSmall)

                        ForEach(servers) { server in
                            let probedCount = model.mcp.probedTools[server.name]?.tools.count ?? 0
                            let hasDrift = !(state?.drifts[server.name] ?? []).isEmpty
                            serverListRow(
                                id: server.name,
                                title: server.name,
                                transport: server.transportType.uppercased(),
                                enabled: server.enabled,
                                toolCount: probedCount,
                                hasDrift: hasDrift,
                                isBuiltIn: false)
                        }
                    } else {
                        Text("Click Add to connect a stdio or HTTP MCP server.")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .padding(.horizontal, McpMetrics.spaceSmall)
                            .padding(.top, McpMetrics.spaceSmall)
                    }
                }
                .padding(.horizontal, McpMetrics.spaceSmall)
                .padding(.bottom, McpMetrics.spaceMedium)
            }
        }
        .frame(width: McpMetrics.serverListWidth)
        .frame(maxHeight: .infinity, alignment: .top)
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.settingsSidebarRim(dark: isDark), lineWidth: McpMetrics.dividerWidth))
        .background(McpGlassBackdrop(cornerRadius: McpMetrics.cardRadius, isDark: isDark, isSidebar: true))
    }

    private func serverListRow(
        id: String, title: String, transport: String, enabled: Bool, toolCount: Int, hasDrift: Bool, isBuiltIn: Bool
    ) -> some View {
        let selected = model.selectedServerID == id
        let hovered = hoveredServerID == id
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.rowRadius, style: .continuous)
        return Button {
            model.selectServer(id)
        } label: {
            HStack(spacing: McpMetrics.spaceSmall) {
                if isBuiltIn {
                    FlashSquircleIcon(
                        systemName: "bolt.fill", tone: .teal,
                        size: McpMetrics.iconTileSize, cornerRadius: McpMetrics.iconTileRadius)
                } else {
                    Circle()
                        .fill(enabled ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                        .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
                }
                VStack(alignment: .leading, spacing: McpMetrics.dividerWidth) {
                    HStack(spacing: McpMetrics.spaceExtraSmall) {
                        Text(title)
                            .font(FlashTextStyle.settingsRow)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(McpMetrics.singleLine)
                        if hasDrift {
                            Circle()
                                .fill(FlashStyle.statusWarning)
                                .frame(width: McpMetrics.smallDotSize, height: McpMetrics.smallDotSize)
                        }
                    }
                    HStack(spacing: McpMetrics.spaceExtraSmall) {
                        Text(transport)
                            .font(McpMetrics.monoSmallFont)
                            .foregroundStyle(FlashStyle.accentText)
                        if toolCount > 0 {
                            Text("\u{00B7} \(toolCount) tools")
                                .font(FlashTextStyle.settingsCaption)
                                .foregroundStyle(FlashStyle.textTertiary)
                        }
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, McpMetrics.spaceSmall)
            .frame(height: McpMetrics.serverRowHeight)
            .background(
                shape.fill(
                    selected
                        ? FlashStyle.settingsSidebarSelection(dark: isDark)
                        : (hovered ? FlashStyle.settingsSidebarHover(dark: isDark) : FlashStyle.clear))
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            hoveredServerID = inside ? id : (hoveredServerID == id ? nil : hoveredServerID)
        }
        .accessibilityIdentifier("flash.mcp.server.row.\(id)")
    }

    // MARK: Right-Hand Inspector Pane

    private func inspectorPane(_ state: McpState?) -> some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                if let server = model.selectedUpstreamServer {
                    upstreamInspector(server, state: state)
                } else {
                    localServerInspector(state)
                }
            }
            .padding(McpMetrics.inspectorPadding)
        }
    }

    private func localServerInspector(_ state: McpState?) -> some View {
        let enabled = state?.localServerEnabled ?? true
        let writable = state?.localServerWriteEnabled ?? false
        let tools = model.mcp.localTools?.tools ?? []
        let endpoint = "/s/flash"
        return VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
            McpGlassCard(isDark: isDark) {
                HStack(spacing: McpMetrics.spaceSmall) {
                    FlashSquircleIcon(
                        systemName: "server.rack", tone: .teal,
                        size: McpMetrics.iconTileSize, cornerRadius: McpMetrics.iconTileRadius)
                    VStack(alignment: .leading, spacing: McpMetrics.dividerWidth) {
                        Text("Flash Local MCP Server").font(FlashTextStyle.heading)
                        Text("Built-in local tools for Notes, Tasks, Calendar, Clipboard, Snippets, Files & Windows")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                    McpBadge(
                        text: enabled ? "Enabled" : "Disabled",
                        color: enabled ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    McpBadge(
                        text: writable ? "Read + Write" : "Read-Only",
                        color: writable ? FlashStyle.statusWarning : FlashStyle.accentText)
                }
                endpointCopyWell(label: "Endpoint", value: endpoint)
            }

            toolsListCard(
                title: "Exposed Local Tools", tools: tools, emptyHint: "Refresh to list local Flash MCP tools.")
        }
    }

    private func upstreamInspector(_ server: McpServerSummary, state: McpState?) -> some View {
        let driftTools = state?.drifts[server.name] ?? []
        let probed = model.mcp.probedTools[server.name]
        let commandLine = "\(server.target) \(server.args.joined(separator: " "))"
            .trimmingCharacters(in: .whitespaces)
        return VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
            McpGlassCard(isDark: isDark) {
                HStack(spacing: McpMetrics.spaceSmall) {
                    Circle()
                        .fill(server.enabled ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                        .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
                    Text(server.name).font(FlashTextStyle.heading)
                    McpBadge(
                        text: server.enabled ? "Enabled" : "Disabled",
                        color: server.enabled ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    McpBadge(text: server.transportType.uppercased(), color: FlashStyle.accentText)
                    Spacer(minLength: 0)
                }

                HStack(spacing: McpMetrics.spaceSmall) {
                    McpPillButton(
                        title: server.enabled ? "Disable" : "Enable", symbol: "power",
                        identifier: "flash.mcp.server.toggle.\(server.name)"
                    ) {
                        _ = model.mcp.toggleServer(name: server.name, enabled: !server.enabled)
                    }
                    McpPillButton(
                        title: "Probe Tools", symbol: "magnifyingglass", prominent: true,
                        identifier: "flash.mcp.server.probe.\(server.name)"
                    ) {
                        _ = model.mcp.probeServer(name: server.name)
                    }
                    McpPillButton(
                        title: "Edit", symbol: "pencil",
                        identifier: "flash.mcp.server.edit.\(server.name)"
                    ) {
                        model.openEditServer(server)
                    }
                    Spacer(minLength: 0)
                    McpPillButton(
                        title: "", symbol: "trash", destructive: true, help: "Delete Server",
                        identifier: "flash.mcp.server.delete.\(server.name)"
                    ) {
                        if model.mcp.deleteServer(name: server.name) {
                            model.selectServer(McpHubModel.localServerSelectionID)
                        }
                    }
                }
            }

            if !driftTools.isEmpty {
                let shape = RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                HStack(spacing: McpMetrics.spaceMedium) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(FlashTextStyle.heading)
                        .foregroundStyle(FlashStyle.statusWarning)
                    VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                        Text("Tool Definition Drift Detected (\(driftTools.count))")
                            .font(FlashTextStyle.settingsSection)
                        Text(driftTools.joined(separator: ", "))
                            .font(McpMetrics.monoSmallFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(McpMetrics.twoLines)
                    }
                    Spacer(minLength: 0)
                    McpPillButton(
                        title: "Accept Pin", symbol: "checkmark.shield", prominent: true,
                        identifier: "flash.mcp.server.acceptPin.\(server.name)"
                    ) {
                        _ = model.mcp.acceptPin(name: server.name)
                    }
                }
                .padding(McpMetrics.spaceMedium)
                .background(
                    shape
                        .fill(FlashStyle.statusWarning.opacity(McpMetrics.driftBannerFillOpacity))
                        .overlay(
                            shape.strokeBorder(
                                FlashStyle.statusWarning.opacity(McpMetrics.driftBannerBorderOpacity),
                                lineWidth: McpMetrics.dividerWidth))
                )
            }

            McpGlassCard(isDark: isDark) {
                Text("Configuration").font(FlashTextStyle.settingsSection)
                endpointCopyWell(
                    label: server.transportType == "http" ? "Server URL" : "Command",
                    value: commandLine)
                HStack(spacing: McpMetrics.spaceLarge) {
                    metaItem(label: "Gateway Route", value: "/s/\(server.name)")
                    if let cpm = server.callsPerMinute {
                        metaItem(label: "Rate Limit", value: "\(cpm) calls/min")
                    }
                    if !server.tags.isEmpty {
                        metaItem(label: "Tags", value: server.tags.joined(separator: ", "))
                    }
                }
                if !server.envKeys.isEmpty {
                    metaItem(label: "Env Keys (values hidden)", value: server.envKeys.joined(separator: ", "))
                }
                if !server.headerKeys.isEmpty {
                    metaItem(label: "Header Keys (values hidden)", value: server.headerKeys.joined(separator: ", "))
                }
            }

            toolsListCard(
                title: "Probed Tools",
                tools: probed?.tools ?? [],
                emptyHint: "Click Probe Tools to inspect available tools and verify schema pins.")
        }
    }

    private func endpointCopyWell(label: String, value: String) -> some View {
        let shape = RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            Text(label)
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.textTertiary)
            HStack(spacing: McpMetrics.spaceSmall) {
                Text(value)
                    .font(FlashTextStyle.code)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(McpMetrics.twoLines)
                    .textSelection(.enabled)
                Spacer(minLength: 0)
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(value, forType: .string)
                    copiedEndpoint = true
                    Task { @MainActor in
                        try? await Task.sleep(for: McpMetrics.copyResetDelay)
                        copiedEndpoint = false
                    }
                } label: {
                    Image(systemName: copiedEndpoint ? "checkmark" : "doc.on.doc")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(copiedEndpoint ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Copy")
            }
            .padding(McpMetrics.spaceSmall)
            .background(shape.fill(McpMetrics.codeWellFill(dark: isDark)))
            .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: McpMetrics.dividerWidth))
        }
    }

    private func metaItem(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: McpMetrics.dividerWidth) {
            Text(label).font(FlashTextStyle.settingsCaption).foregroundStyle(FlashStyle.textTertiary)
            Text(value).font(McpMetrics.monoSmallFont).foregroundStyle(FlashStyle.textSecondary)
        }
    }

    private func toolsListCard(title: String, tools: [McpToolDescriptor], emptyHint: String) -> some View {
        McpGlassCard(isDark: isDark) {
            HStack {
                Text(title).font(FlashTextStyle.settingsSection)
                Spacer(minLength: 0)
                if !tools.isEmpty {
                    McpBadge(text: "\(tools.count) tools", color: FlashStyle.accentText)
                }
            }
            if tools.isEmpty {
                Text(emptyHint)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
            } else {
                VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
                    ForEach(tools) { tool in
                        VStack(alignment: .leading, spacing: McpMetrics.dividerWidth) {
                            HStack(spacing: McpMetrics.spaceSmall) {
                                Text(tool.name)
                                    .font(FlashTextStyle.code)
                                    .foregroundStyle(FlashStyle.textPrimary)
                                Spacer(minLength: 0)
                                McpBadge(
                                    text: tool.isMutating ? "Write" : "Read",
                                    color: tool.isMutating ? FlashStyle.statusWarning : FlashStyle.statusSuccess)
                            }
                            if !tool.description.isEmpty {
                                Text(tool.description)
                                    .font(FlashTextStyle.settingsCaption)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                    .lineLimit(McpMetrics.twoLines)
                            }
                        }
                        if tool.id != tools.last?.id {
                            Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
                        }
                    }
                }
            }
        }
    }

    // MARK: Doctor

    private var doctorView: some View {
        let summary = model.mcp.doctorReport?.summary
        let allHealthy = (summary?.warn ?? 0) == 0 && (summary?.error ?? 0) == 0 && (summary?.ok ?? 0) > 0
        return ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                McpGlassCard(isDark: isDark) {
                    HStack(spacing: McpMetrics.spaceMedium) {
                        Image(
                            systemName: allHealthy
                                ? "checkmark.seal.fill"
                                : ((summary?.error ?? 0) > 0
                                    ? "xmark.octagon.fill" : "exclamationmark.triangle.fill")
                        )
                        .font(FlashTextStyle.heading)
                        .foregroundStyle(
                            allHealthy
                                ? FlashStyle.statusSuccess
                                : ((summary?.error ?? 0) > 0 ? FlashStyle.statusDanger : FlashStyle.statusWarning))
                        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                            Text(allHealthy ? "All Systems Healthy" : "MCP Doctor")
                                .font(FlashTextStyle.heading)
                            if let summary {
                                Text(
                                    "\(summary.ok) passed \u{00B7} \(summary.warn) warnings \u{00B7} \(summary.error) errors"
                                )
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                            }
                        }
                        Spacer(minLength: 0)
                        McpPillButton(
                            title: "Static Check", symbol: "stethoscope", identifier: "flash.mcp.doctor.static"
                        ) {
                            _ = model.mcp.runDoctor(probe: false)
                        }
                        McpPillButton(
                            title: "Live Probe", symbol: "waveform.path.ecg", prominent: true,
                            identifier: "flash.mcp.doctor.probe"
                        ) {
                            _ = model.mcp.runDoctor(probe: true)
                        }
                    }
                }
                if let checks = model.mcp.doctorReport?.checks {
                    ForEach(checks) { check in
                        doctorCard(check)
                    }
                }
            }
            .padding(McpMetrics.inspectorPadding)
        }
        .accessibilityIdentifier("flash.mcp.doctor")
    }

    private func doctorCard(_ check: McpDoctorCheck) -> some View {
        let (color, symbol): (Color, String) =
            switch check.severity {
            case "error": (FlashStyle.statusDanger, "xmark.octagon.fill")
            case "warn": (FlashStyle.statusWarning, "exclamationmark.triangle.fill")
            default: (FlashStyle.statusSuccess, "checkmark.circle.fill")
            }
        return McpGlassCard(isDark: isDark) {
            HStack(alignment: .top, spacing: McpMetrics.spaceMedium) {
                Image(systemName: symbol)
                    .font(FlashTextStyle.settingsSection)
                    .foregroundStyle(color)
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    HStack(spacing: McpMetrics.spaceSmall) {
                        Text(check.title).font(FlashTextStyle.settingsSection)
                        Spacer(minLength: 0)
                        McpBadge(text: check.category, color: FlashStyle.textSecondary)
                    }
                    Text(check.detail)
                        .font(FlashTextStyle.body)
                        .foregroundStyle(FlashStyle.textSecondary)
                    if let hint = check.fixHint, !hint.isEmpty {
                        HStack(spacing: McpMetrics.spaceExtraSmall) {
                            Text("Fix:")
                                .font(FlashTextStyle.captionMedium)
                                .foregroundStyle(FlashStyle.accentText)
                            Text(hint)
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textPrimary)
                        }
                        .padding(McpMetrics.spaceSmall)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
                                .fill(McpMetrics.badgeFill(FlashStyle.accentText))
                        )
                    }
                }
            }
        }
    }
}

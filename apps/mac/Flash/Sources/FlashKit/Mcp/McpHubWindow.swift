import SwiftUI

/// Main Flash MCP Hub floating dark-glass window: sidebar navigation plus Overview & Servers,
/// Client Sync, Access Control, Live Watch, and Doctor views.
struct McpHubView: View {
    @Bindable var model: McpHubModel

    var body: some View {
        HStack(spacing: 0) {
            sidebar
                .frame(width: McpMetrics.sidebarWidth)
                .background(FlashStyle.bgSidebar)
            Rectangle().fill(FlashStyle.strokeDivider).frame(width: McpMetrics.dividerWidth)
            VStack(spacing: 0) {
                topBar
                Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
                tabBody
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
                footerBar
            }
        }
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
        .sheet(isPresented: $model.showingServerEditor) {
            McpServerEditorSheet(model: model)
        }
        .accessibilityIdentifier("flash.mcp.hub")
    }

    // MARK: Sidebar

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                FlashSquircleIcon(
                    systemName: "server.rack", tone: .teal,
                    size: McpMetrics.iconTileSize, cornerRadius: McpMetrics.iconTileRadius)
                VStack(alignment: .leading, spacing: 0) {
                    Text("MCP Hub").font(FlashTextStyle.heading)
                    Text(model.mcp.state?.modeLabel ?? "Stopped")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            .padding(.bottom, McpMetrics.spaceSmall)

            ForEach(McpHubTab.allCases) { tab in
                sidebarButton(tab)
            }

            Spacer(minLength: 0)

            if let counts = model.mcp.state?.counts {
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    Text("\(counts.enabledServers) of \(counts.servers) servers enabled")
                    Text("\(counts.syncedClients) synced client(s)")
                    if counts.driftWarnings > 0 {
                        Text("\(counts.driftWarnings) tool drift warning(s)")
                            .foregroundStyle(FlashStyle.statusWarning)
                    }
                }
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textTertiary)
            }

            McpPillButton(
                title: "MCP Settings", symbol: "gearshape", identifier: "flash.mcp.openSettings"
            ) {
                model.onOpenSettings?()
            }
        }
        .padding(McpMetrics.spaceMedium)
    }

    private func sidebarButton(_ tab: McpHubTab) -> some View {
        let selected = model.selectedTab == tab
        return Button {
            model.loadForTab(tab)
        } label: {
            HStack(spacing: McpMetrics.spaceSmall) {
                Image(systemName: tab.symbol)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(selected ? FlashStyle.accentText : FlashStyle.textSecondary)
                Text(tab.rawValue)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(McpMetrics.singleLine)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, McpMetrics.spaceSmall)
            .frame(height: McpMetrics.navRowHeight)
            .background(
                RoundedRectangle(cornerRadius: McpMetrics.pillRadius, style: .continuous)
                    .fill(selected ? FlashStyle.fillSelected : FlashStyle.clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.mcp.tab.\(tab.axName)")
    }

    // MARK: Top Bar & Footer

    private var topBar: some View {
        let state = model.mcp.state
        let running = model.mcp.isGatewayRunning
        return HStack(spacing: McpMetrics.spaceSmall) {
            Circle()
                .fill(running ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
            Text(state.map { "\($0.modeLabel) \u{00B7} \($0.bindHost):\($0.port)" } ?? "Gateway Stopped")
                .font(FlashTextStyle.settingsSection)
                .lineLimit(McpMetrics.singleLine)
            Spacer(minLength: 0)
            McpPillButton(
                title: running ? "Stop" : "Start",
                symbol: running ? "stop.fill" : "play.fill",
                prominent: !running,
                identifier: "flash.mcp.gateway.toggle"
            ) {
                _ = model.mcp.toggleGateway()
            }
            if running {
                McpPillButton(title: "Restart", symbol: "arrow.clockwise", identifier: "flash.mcp.gateway.restart") {
                    _ = model.mcp.restartGateway()
                }
            }
            McpPillButton(title: "Copy Token", symbol: "key", identifier: "flash.mcp.token.copy") {
                _ = model.mcp.copyToken()
            }
            McpPillButton(
                title: "Rotate", symbol: "arrow.triangle.2.circlepath", identifier: "flash.mcp.token.rotate"
            ) {
                _ = model.mcp.rotateToken()
            }
        }
        .padding(.horizontal, McpMetrics.spaceMedium)
        .frame(height: McpMetrics.toolbarHeight)
        .background(FlashStyle.bgElevated)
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
            } else if let path = model.mcp.state?.configPath, !path.isEmpty {
                Text(path)
                    .font(FlashTextStyle.code)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(McpMetrics.singleLine)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, McpMetrics.spaceMedium)
        .frame(height: McpMetrics.footerHeight)
        .background(FlashStyle.bgElevated)
    }

    // MARK: Tabs

    @ViewBuilder
    private var tabBody: some View {
        switch model.selectedTab {
        case .overview:
            overviewView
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

    // MARK: Overview & Servers

    private var overviewView: some View {
        let state = model.mcp.state
        return ScrollView {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                localServerCard(state)
                HStack {
                    Text("Upstream MCP Servers").font(FlashTextStyle.heading)
                    Spacer(minLength: 0)
                    McpPillButton(
                        title: "Add Server", symbol: "plus", prominent: true, identifier: "flash.mcp.server.add"
                    ) {
                        model.openNewServer()
                    }
                }
                if let servers = state?.servers, !servers.isEmpty {
                    ForEach(servers) { server in
                        serverCard(server, driftTools: state?.drifts[server.name] ?? [])
                    }
                } else {
                    Text(
                        "No upstream MCP servers configured yet. Add a stdio or HTTP server to route it through Flash."
                    )
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .padding(McpMetrics.spaceMedium)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                            .fill(FlashStyle.bgCard))
                }
            }
            .padding(McpMetrics.spaceLarge)
        }
        .accessibilityIdentifier("flash.mcp.overview")
    }

    private func localServerCard(_ state: McpState?) -> some View {
        let enabled = state?.localServerEnabled ?? true
        let writable = state?.localServerWriteEnabled ?? false
        let toolCount = model.mcp.localTools?.tools.count ?? 0
        return VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Text("Flash Local MCP Server").font(FlashTextStyle.settingsSection)
                McpBadge(
                    text: enabled ? "Enabled" : "Disabled",
                    color: enabled ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                McpBadge(
                    text: writable ? "Read + Write" : "Read-Only",
                    color: writable ? FlashStyle.statusWarning : FlashStyle.accentText)
                Spacer(minLength: 0)
                if toolCount > 0 {
                    Text("\(toolCount) tools")
                        .font(FlashTextStyle.code)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Text(
                "Exposes Flash Notes, Tasks, Calendar, non-concealed Clipboard, Snippets, File Search, and Window Layouts at /s/flash."
            )
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous).fill(FlashStyle.bgCard)
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .strokeBorder(FlashStyle.strokeDivider, lineWidth: McpMetrics.dividerWidth)
        )
    }

    private func serverCard(_ server: McpServerSummary, driftTools: [String]) -> some View {
        let probe = model.mcp.probedTools[server.name]
        return VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Circle()
                    .fill(server.enabled ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    .frame(width: McpMetrics.smallDotSize, height: McpMetrics.smallDotSize)
                Text(server.name).font(FlashTextStyle.settingsSection)
                McpBadge(text: server.transportType.uppercased(), color: FlashStyle.accentText)
                if let cpm = server.callsPerMinute {
                    McpBadge(text: "\(cpm)/min", color: FlashStyle.textSecondary)
                }
                if !driftTools.isEmpty {
                    McpBadge(text: "\(driftTools.count) drift", color: FlashStyle.statusWarning)
                }
                Spacer(minLength: 0)
                McpPillButton(
                    title: server.enabled ? "Disable" : "Enable", symbol: "power",
                    identifier: "flash.mcp.server.toggle.\(server.name)"
                ) {
                    _ = model.mcp.toggleServer(name: server.name, enabled: !server.enabled)
                }
                McpPillButton(
                    title: "Probe", symbol: "magnifyingglass",
                    identifier: "flash.mcp.server.probe.\(server.name)"
                ) {
                    _ = model.mcp.probeServer(name: server.name)
                }
                if !driftTools.isEmpty {
                    McpPillButton(
                        title: "Accept Pin", symbol: "checkmark.shield",
                        identifier: "flash.mcp.server.acceptPin.\(server.name)"
                    ) {
                        _ = model.mcp.acceptPin(name: server.name)
                    }
                }
                McpPillButton(
                    title: "Edit", symbol: "pencil",
                    identifier: "flash.mcp.server.edit.\(server.name)"
                ) {
                    model.openEditServer(server)
                }
                McpPillButton(
                    title: "", symbol: "trash", destructive: true, help: "Delete Server",
                    identifier: "flash.mcp.server.delete.\(server.name)"
                ) {
                    _ = model.mcp.deleteServer(name: server.name)
                }
            }
            Text("\(server.target) \(server.args.joined(separator: " "))".trimmingCharacters(in: .whitespaces))
                .font(FlashTextStyle.code)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(McpMetrics.singleLine)
            if let probe, !probe.tools.isEmpty {
                Text("Tools (\(probe.tools.count)): \(probe.tools.map(\.name).joined(separator: ", "))")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(McpMetrics.twoLines)
            }
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous).fill(FlashStyle.bgCard)
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .strokeBorder(FlashStyle.strokeDivider, lineWidth: McpMetrics.dividerWidth)
        )
    }

    // MARK: Doctor

    private var doctorView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                HStack(spacing: McpMetrics.spaceSmall) {
                    VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                        Text("MCP Doctor").font(FlashTextStyle.heading)
                        if let summary = model.mcp.doctorReport?.summary {
                            Text(
                                "\(summary.ok) passed \u{00B7} \(summary.warn) warnings \u{00B7} \(summary.error) errors"
                            )
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                        }
                    }
                    Spacer(minLength: 0)
                    McpPillButton(title: "Static Check", symbol: "stethoscope", identifier: "flash.mcp.doctor.static") {
                        _ = model.mcp.runDoctor(probe: false)
                    }
                    McpPillButton(
                        title: "Live Probe", symbol: "waveform.path.ecg", prominent: true,
                        identifier: "flash.mcp.doctor.probe"
                    ) {
                        _ = model.mcp.runDoctor(probe: true)
                    }
                }
                if let checks = model.mcp.doctorReport?.checks {
                    ForEach(checks) { check in
                        doctorCard(check)
                    }
                }
            }
            .padding(McpMetrics.spaceLarge)
        }
        .accessibilityIdentifier("flash.mcp.doctor")
    }

    private func doctorCard(_ check: McpDoctorCheck) -> some View {
        let color: Color =
            switch check.severity {
            case "error": FlashStyle.statusDanger
            case "warn": FlashStyle.statusWarning
            default: FlashStyle.statusSuccess
            }
        return VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                McpBadge(text: check.severity.uppercased(), color: color)
                Text(check.title).font(FlashTextStyle.settingsSection)
                Spacer(minLength: 0)
                McpBadge(text: check.category, color: FlashStyle.textSecondary)
            }
            Text(check.detail)
                .font(FlashTextStyle.body)
                .foregroundStyle(FlashStyle.textSecondary)
            if let hint = check.fixHint, !hint.isEmpty {
                Text("Fix: \(hint)")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.accentText)
            }
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous).fill(FlashStyle.bgCard)
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .strokeBorder(FlashStyle.strokeDivider, lineWidth: McpMetrics.dividerWidth)
        )
    }
}

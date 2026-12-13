import SwiftUI

/// Access Control tab: per-client server/max_tools/allow/deny/drift rules and per-server tool rules.
struct McpAclView: View {
    @Bindable var model: McpHubModel
    @State private var selectedClient = "flash-ai"
    @State private var clientServersText = ""
    @State private var clientMaxToolsText = ""
    @State private var clientAllowText = ""
    @State private var clientDenyText = ""
    @State private var clientDrift = "warn"
    @State private var selectedServer = ""
    @State private var serverAllowText = ""
    @State private var serverDenyText = ""
    @State private var serverDrift = "warn"

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private static let driftOptions = [("warn", "Warn"), ("off", "Off")]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                headerRow
                clientAclCard
                serverAclCard
            }
            .padding(McpMetrics.spaceLarge)
        }
        .onAppear { syncEditorsFromAcl() }
        .onChange(of: model.mcp.acl) { _, _ in syncEditorsFromAcl() }
        .accessibilityIdentifier("flash.mcp.acl")
    }

    private var availableClients: [String] {
        var ids = Set(model.mcp.acl.clients.keys)
        ids.insert("flash-ai")
        for client in model.mcp.state?.clients ?? [] { ids.insert(client.id) }
        return ids.sorted()
    }

    private var availableServers: [String] {
        var names = Set(model.mcp.acl.servers.keys)
        for server in model.mcp.state?.servers ?? [] { names.insert(server.name) }
        return names.sorted()
    }

    private var headerRow: some View {
        HStack {
            VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                Text("Access Control").font(FlashTextStyle.heading)
                Text("Scope which servers and tools each client may call, cap total tools, and set pin drift policies.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer(minLength: 0)
            McpPillButton(title: "Reload", symbol: "arrow.clockwise", identifier: "flash.mcp.acl.reload") {
                model.mcp.loadAcl()
            }
        }
    }

    private var clientAclCard: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack {
                Text("Per-Client Policy").font(FlashTextStyle.settingsSection)
                Spacer(minLength: 0)
                Menu {
                    ForEach(availableClients, id: \.self) { id in
                        Button(id) {
                            selectedClient = id
                            loadClientFields()
                        }
                    }
                } label: {
                    StitchMenuPillLabel(title: selectedClient, isDark: isDark)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .accessibilityIdentifier("flash.mcp.acl.clientPicker")
            }

            HStack(spacing: McpMetrics.spaceMedium) {
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    label("Allowed Servers (comma-separated, blank = all)")
                    TextField("flash, github", text: $clientServersText)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .accessibilityIdentifier("flash.mcp.acl.clientServers")
                }
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    label("Max Tools")
                    TextField("40", text: $clientMaxToolsText)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: McpMetrics.maxToolsFieldWidth)
                        .accessibilityIdentifier("flash.mcp.acl.clientMaxTools")
                }
            }

            label("Allow Tool Globs (comma-separated)")
            TextField("flash_*, read_*", text: $clientAllowText)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.mcp.acl.clientAllow")

            label("Deny Tool Globs (comma-separated)")
            TextField("delete_*, drop_*", text: $clientDenyText)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.mcp.acl.clientDeny")

            HStack {
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    label("Drift Policy")
                    StitchSegmentedControl(
                        options: Self.driftOptions, selection: $clientDrift, isDark: isDark,
                        identifier: "flash.mcp.acl.clientDrift")
                }
                Spacer(minLength: 0)
                McpPillButton(
                    title: "Save Client Rule", symbol: "checkmark", prominent: true,
                    identifier: "flash.mcp.acl.saveClient"
                ) {
                    saveClientRule()
                }
            }
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .fill(McpMetrics.glassCardFill(dark: isDark))
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .strokeBorder(McpMetrics.glassCardBorder(dark: isDark), lineWidth: McpMetrics.dividerWidth)
        )
    }

    private var serverAclCard: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack {
                Text("Per-Server Tool Rules").font(FlashTextStyle.settingsSection)
                Spacer(minLength: 0)
                if !availableServers.isEmpty {
                    Menu {
                        ForEach(availableServers, id: \.self) { name in
                            Button(name) {
                                selectedServer = name
                                loadServerFields()
                            }
                        }
                    } label: {
                        StitchMenuPillLabel(
                            title: selectedServer.isEmpty ? "Select Server" : selectedServer, isDark: isDark)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .accessibilityIdentifier("flash.mcp.acl.serverPicker")
                }
            }

            if availableServers.isEmpty {
                Text("Add a server in Overview to configure per-server allow, deny, and drift rules.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            } else {
                label("Allow Tool Globs (comma-separated)")
                TextField("get_*, list_*", text: $serverAllowText)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.mcp.acl.serverAllow")

                label("Deny Tool Globs (comma-separated)")
                TextField("delete_*", text: $serverDenyText)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.mcp.acl.serverDeny")

                HStack {
                    VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                        label("Drift Policy")
                        StitchSegmentedControl(
                            options: Self.driftOptions, selection: $serverDrift, isDark: isDark,
                            identifier: "flash.mcp.acl.serverDrift")
                    }
                    Spacer(minLength: 0)
                    McpPillButton(
                        title: "Save Server Rule", symbol: "checkmark", prominent: true,
                        identifier: "flash.mcp.acl.saveServer"
                    ) {
                        saveServerRule()
                    }
                }
            }
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .fill(McpMetrics.glassCardFill(dark: isDark))
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .strokeBorder(McpMetrics.glassCardBorder(dark: isDark), lineWidth: McpMetrics.dividerWidth)
        )
    }

    private func label(_ text: String) -> some View {
        Text(text).font(FlashTextStyle.captionMedium).foregroundStyle(FlashStyle.textSecondary)
    }

    private func syncEditorsFromAcl() {
        if selectedServer.isEmpty, let first = availableServers.first {
            selectedServer = first
        }
        loadClientFields()
        loadServerFields()
    }

    private func loadClientFields() {
        let rule = model.mcp.acl.clients[selectedClient] ?? McpClientAcl()
        clientServersText = rule.servers.joined(separator: ", ")
        clientMaxToolsText = rule.maxTools.map(String.init) ?? ""
        clientAllowText = rule.tools.allow.joined(separator: ", ")
        clientDenyText = rule.tools.deny.joined(separator: ", ")
        clientDrift = rule.tools.drift
    }

    private func loadServerFields() {
        let rule = model.mcp.acl.servers[selectedServer] ?? McpToolRules()
        serverAllowText = rule.allow.joined(separator: ", ")
        serverDenyText = rule.deny.joined(separator: ", ")
        serverDrift = rule.drift
    }

    private func saveClientRule() {
        var clients = model.mcp.acl.clients
        let maxTools = Int(clientMaxToolsText.trimmingCharacters(in: .whitespaces))
        clients[selectedClient] = McpClientAcl(
            servers: McpServerDraft.parseCSV(clientServersText),
            maxTools: maxTools.flatMap { $0 > 0 ? $0 : nil },
            tools: McpToolRules(
                allow: McpServerDraft.parseCSV(clientAllowText),
                deny: McpServerDraft.parseCSV(clientDenyText),
                drift: clientDrift))
        _ = model.mcp.saveAcl(clients: clients, servers: model.mcp.acl.servers)
    }

    private func saveServerRule() {
        guard !selectedServer.isEmpty else { return }
        var servers = model.mcp.acl.servers
        servers[selectedServer] = McpToolRules(
            allow: McpServerDraft.parseCSV(serverAllowText),
            deny: McpServerDraft.parseCSV(serverDenyText),
            drift: serverDrift)
        _ = model.mcp.saveAcl(clients: model.mcp.acl.clients, servers: servers)
    }
}

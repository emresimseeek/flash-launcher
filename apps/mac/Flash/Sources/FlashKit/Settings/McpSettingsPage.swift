import SwiftUI

/// Settings > MCP Hub: gateway listener, Flash Local MCP Server, Flash AI tools, traffic capture,
/// and canonical `mcpgw` config path.
struct McpSettingsPage: View {
    @Bindable var model: McpSettingsModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.mcpHub.rawValue) {
            gatewayCard
            localServerCard
            aiToolsCard
            storageCard
            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityIdentifier("flash.settings.mcpHub")
        .onAppear { model.reload() }
    }

    private var gatewaySubtitle: String {
        guard let state = model.gatewayState else { return "Loopback Streamable HTTP gateway" }
        return state.isGatewayActive
            ? "\(state.modeLabel) on \(state.bindHost):\(state.port)"
            : "Stopped \u{00B7} \(state.counts.servers) server(s) configured"
    }

    private var gatewayCard: some View {
        StitchSectionCard(
            "MCP Gateway",
            footer:
                "Binds loopback only. Bearer tokens live in 0600 gateway.token and are never written to config.toml."
        ) {
            StitchSettingRow("Flash MCP Hub", subtitle: gatewaySubtitle, compact: true) {
                StitchPillButton(title: "Open MCP Hub", isDark: isDark, identifier: "flash.settings.mcp.openHub") {
                    model.openHub()
                }
            }
            StitchToggleRow(
                "Enable MCP Hub",
                subtitle: "Enable gateway controls, client sync, ACLs, and diagnostics",
                isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) }),
                identifier: "flash.settings.mcp.enabled")
            StitchToggleRow(
                "Autostart Gateway on Launch",
                subtitle: "Off by default so Flash opens no listener until you start it",
                isOn: Binding(get: { model.gatewayAutostart }, set: { model.setGatewayAutostart($0) }),
                identifier: "flash.settings.mcp.autostart")
            StitchToggleRow(
                "Require Bearer Authentication",
                subtitle: "Require a 43-character loopback bearer token for gateway requests",
                isOn: Binding(get: { model.requireAuth }, set: { model.setRequireAuth($0) }),
                identifier: "flash.settings.mcp.requireAuth")
            StitchSettingRow("Bind Host", subtitle: "Loopback only (127.0.0.1, localhost, or ::1)", compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("127.0.0.1", text: $model.bindHost)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: McpMetrics.hostFieldWidth)
                        .onSubmit { model.saveBindHost() }
                        .accessibilityIdentifier("flash.settings.mcp.bindHost")
                    StitchPillButton(title: "Save", isDark: isDark) { model.saveBindHost() }
                }
            }
            StitchSettingRow("Gateway Port", subtitle: "Canonical mcpgw default is 8137 (1024-65535)", compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("8137", text: $model.portText)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: McpMetrics.portFieldWidth)
                        .onSubmit { model.savePort() }
                        .accessibilityIdentifier("flash.settings.mcp.port")
                    StitchPillButton(title: "Save", isDark: isDark) { model.savePort() }
                }
            }
        }
    }

    private var localServerCard: some View {
        StitchSectionCard(
            "Flash Local MCP Server",
            footer: "Concealed clipboard items and secrets are always excluded from local MCP tools."
        ) {
            StitchToggleRow(
                "Expose Flash Local Tools",
                subtitle: "Notes, Tasks, Calendar, Clipboard, Snippets, File Search, and Window Layouts",
                isOn: Binding(get: { model.localServerEnabled }, set: { model.setLocalServerEnabled($0) }),
                identifier: "flash.settings.mcp.localEnabled")
            StitchToggleRow(
                "Allow Write Tools",
                subtitle: "Off by default (read-only); enables creating/updating notes and toggling tasks",
                isOn: Binding(get: { model.localServerWriteEnabled }, set: { model.setLocalServerWriteEnabled($0) }),
                identifier: "flash.settings.mcp.localWrite")
        }
    }

    private var aiToolsCard: some View {
        StitchSectionCard(
            "Flash AI Integration",
            footer: "Every tool call triggered by @mcp pauses for explicit Allow Once or Deny confirmation."
        ) {
            StitchToggleRow(
                "Enable @mcp Tools in Flash AI",
                subtitle: "Allows Quick AI and AI Chat to propose ACL-filtered MCP tools when @mcp is attached",
                isOn: Binding(get: { model.aiToolsEnabled }, set: { model.setAiToolsEnabled($0) }),
                identifier: "flash.settings.mcp.aiTools")
        }
    }

    private var storageCard: some View {
        StitchSectionCard(
            "Traffic Capture & Config",
            footer: "Leave Config Path empty to use the canonical ~/.config/mcpgw/config.toml."
        ) {
            StitchMenuPicker(
                "Traffic Capture Mode",
                subtitle: "Sensitive keys and bearer tokens are always redacted before truncation",
                options: [("redacted", "Redacted (Recommended)"), ("off", "Off")],
                selection: Binding(get: { model.captureMode }, set: { model.setCaptureMode($0) }),
                identifier: "flash.settings.mcp.captureMode")
            StitchSettingRow("Config Path", subtitle: "Optional override for mcpgw config.toml", compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("~/.config/mcpgw/config.toml", text: $model.configPath)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .onSubmit { model.saveConfigPath() }
                        .accessibilityIdentifier("flash.settings.mcp.configPath")
                    StitchPillButton(title: "Save", isDark: isDark) { model.saveConfigPath() }
                }
            }
        }
    }
}

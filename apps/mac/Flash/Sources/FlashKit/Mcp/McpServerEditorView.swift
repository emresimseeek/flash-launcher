import SwiftUI

/// Reusable rounded pill button for Flash MCP Hub views.
struct McpPillButton: View {
    let title: String
    let symbol: String
    var prominent = false
    var destructive = false
    var help = ""
    var identifier = ""
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: McpMetrics.spaceExtraSmall) {
                if !symbol.isEmpty {
                    Image(systemName: symbol).font(FlashTextStyle.badge)
                }
                if !title.isEmpty {
                    Text(title).font(FlashTextStyle.onboardingCaptionMedium)
                }
            }
            .foregroundStyle(foreground)
            .padding(.horizontal, McpMetrics.pillPadH)
            .frame(height: McpMetrics.pillHeight)
            .background(
                RoundedRectangle(cornerRadius: McpMetrics.pillRadius, style: .continuous).fill(background)
            )
            .overlay(
                RoundedRectangle(cornerRadius: McpMetrics.pillRadius, style: .continuous)
                    .strokeBorder(border, lineWidth: McpMetrics.dividerWidth)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .help(help)
        .accessibilityIdentifier(identifier)
    }

    private var foreground: Color {
        if destructive { return FlashStyle.statusDanger }
        if prominent { return FlashStyle.accentOnFill }
        return FlashStyle.textPrimary
    }

    private var background: Color {
        if destructive { return McpMetrics.badgeFill(FlashStyle.statusDanger) }
        if prominent { return FlashStyle.accentFill }
        return FlashStyle.fillControl
    }

    private var border: Color {
        if destructive { return McpMetrics.badgeFill(FlashStyle.statusDanger) }
        if prominent { return FlashStyle.clear }
        return FlashStyle.strokeControl
    }
}

/// Compact pill badge used across MCP Hub views (transport, status, severity, Read/Write).
struct McpBadge: View {
    let text: String
    let color: Color

    var body: some View {
        Text(text)
            .font(FlashTextStyle.badge)
            .foregroundStyle(color)
            .padding(.horizontal, McpMetrics.badgePadH)
            .padding(.vertical, McpMetrics.badgePadV)
            .background(
                RoundedRectangle(cornerRadius: McpMetrics.badgeRadius, style: .continuous)
                    .fill(McpMetrics.badgeFill(color))
            )
            .lineLimit(McpMetrics.singleLine)
    }
}

/// Reusable Liquid Glass card container for MCP Hub panes.
struct McpGlassCard<Content: View>: View {
    let isDark: Bool
    @ViewBuilder let content: Content

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            content
        }
        .padding(McpMetrics.spaceMedium)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(shape.fill(McpMetrics.glassCardFill(dark: isDark)))
        .overlay(shape.strokeBorder(McpMetrics.glassCardBorder(dark: isDark), lineWidth: McpMetrics.dividerWidth))
    }
}

/// Real Liquid Glass backdrop used in MCP Hub's server list sidebar and top bar.
struct McpGlassBackdrop: NSViewRepresentable {
    let cornerRadius: CGFloat
    let isDark: Bool
    var isSidebar: Bool = true

    func makeNSView(context: Context) -> GlassBackdropView {
        if isSidebar {
            return GlassBackdropView(
                cornerRadius: cornerRadius,
                fill: { FlashStyle.settingsSidebarGlassFill(for: $0) })
        }
        return GlassBackdropView(
            cornerRadius: cornerRadius,
            fill: { McpMetrics.topBarGlassFill(for: $0) })
    }

    func updateNSView(_ view: GlassBackdropView, context: Context) {
        view.applyColors()
    }
}

/// Sheet for adding or editing a stdio or HTTP MCP server.
struct McpServerEditorSheet: View {
    @Bindable var model: McpHubModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
            HStack {
                Text(model.serverDraft.isEditing ? "Edit MCP Server" : "Add MCP Server")
                    .font(FlashTextStyle.heading)
                Spacer(minLength: 0)
                McpPillButton(title: "Cancel", symbol: "", identifier: "flash.mcp.editor.cancel") {
                    model.showingServerEditor = false
                }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
                    fieldLabel("Server Name")
                    TextField("github", text: $model.serverDraft.name)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .disabled(model.serverDraft.isEditing)
                        .accessibilityIdentifier("flash.mcp.editor.name")

                    HStack(spacing: McpMetrics.spaceMedium) {
                        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                            fieldLabel("Transport")
                            StitchSegmentedControl(
                                options: [("stdio", "Stdio"), ("http", "HTTP")],
                                selection: $model.serverDraft.transportType,
                                isDark: isDark,
                                identifier: "flash.mcp.editor.transport")
                        }
                        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                            fieldLabel("Enabled")
                            StitchToggle(
                                isOn: $model.serverDraft.enabled, isDark: isDark,
                                identifier: "flash.mcp.editor.enabled")
                        }
                        Spacer(minLength: 0)
                    }

                    if model.serverDraft.transportType == "http" {
                        fieldLabel("URL")
                        TextField("https://example.com/mcp", text: $model.serverDraft.url)
                            .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                            .accessibilityIdentifier("flash.mcp.editor.url")

                        fieldLabel("Headers (KEY=VALUE per line; blank keeps existing)")
                        TextEditor(text: $model.serverDraft.headersText)
                            .font(FlashTextStyle.code)
                            .frame(minHeight: McpMetrics.codeEditorMinHeight, maxHeight: McpMetrics.codeEditorMaxHeight)
                            .padding(McpMetrics.spaceExtraSmall)
                            .background(
                                RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
                                    .fill(FlashStyle.fillField))
                    } else {
                        fieldLabel("Command Binary")
                        TextField("npx", text: $model.serverDraft.command)
                            .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                            .accessibilityIdentifier("flash.mcp.editor.command")

                        fieldLabel("Arguments (space-separated)")
                        TextField("-y @modelcontextprotocol/server-github", text: $model.serverDraft.argsText)
                            .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                            .accessibilityIdentifier("flash.mcp.editor.args")

                        fieldLabel("Environment (KEY=VALUE per line; blank keeps existing)")
                        TextEditor(text: $model.serverDraft.envText)
                            .font(FlashTextStyle.code)
                            .frame(minHeight: McpMetrics.codeEditorMinHeight, maxHeight: McpMetrics.codeEditorMaxHeight)
                            .padding(McpMetrics.spaceExtraSmall)
                            .background(
                                RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
                                    .fill(FlashStyle.fillField))
                    }

                    HStack(spacing: McpMetrics.spaceMedium) {
                        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                            fieldLabel("Tags (comma-separated)")
                            TextField("vcs, dev", text: $model.serverDraft.tagsText)
                                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        }
                        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                            fieldLabel("Calls / min")
                            TextField("60", text: $model.serverDraft.callsPerMinuteText)
                                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                                .frame(width: McpMetrics.cpmFieldWidth)
                        }
                    }

                    if let error = model.mcp.errorText {
                        Text(error).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
                    }
                }
            }
            HStack {
                Spacer(minLength: 0)
                McpPillButton(
                    title: "Save Server", symbol: "checkmark", prominent: true, identifier: "flash.mcp.editor.save"
                ) {
                    model.saveServerDraft()
                }
            }
        }
        .padding(McpMetrics.spaceLarge)
        .frame(width: McpMetrics.sheetWidth, height: McpMetrics.sheetHeight)
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
    }

    private func fieldLabel(_ text: String) -> some View {
        Text(text).font(FlashTextStyle.captionMedium).foregroundStyle(FlashStyle.textSecondary)
    }
}

import SwiftUI

/// Collapsible MCP tool-call pills shared by live streams and persisted assistant messages.
/// Collapsed by default so replies stay clean; clicking expands a recessed monospace details drawer.
struct AiToolEventsView: View {
    let toolEvents: [AiToolEvent]
    @State private var expandedIDs: Set<String> = []
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
            ForEach(toolEvents) { event in
                pillRow(event)
            }
        }
    }

    private func pillRow(_ event: AiToolEvent) -> some View {
        let expanded = expandedIDs.contains(event.id)
        let shape = RoundedRectangle(cornerRadius: AiMetrics.toolPillRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: 0) {
            Button {
                if expanded {
                    expandedIDs.remove(event.id)
                } else {
                    expandedIDs.insert(event.id)
                }
            } label: {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    Image(systemName: eventSymbol(event.status))
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(eventColor(event.status))
                    Text("\(event.server) \u{00B7} \(event.tool)")
                        .font(AiMetrics.codeLanguageFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(AiMetrics.singleLine)
                    if event.durationMs > 0 {
                        Text("\u{00B7} \(event.durationMs)ms")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textTertiary)
                    } else if event.status == "running" {
                        Text("Running\u{2026}")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textTertiary)
                    }
                    Spacer(minLength: 0)
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .padding(.horizontal, AiMetrics.toolPillPadH)
                .padding(.vertical, AiMetrics.toolPillPadV)
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if expanded {
                Rectangle()
                    .fill(FlashStyle.strokeDivider)
                    .frame(height: AiMetrics.dividerWidth)
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                        HStack(spacing: AiMetrics.spaceSmall) {
                            McpBadge(text: event.server, color: FlashStyle.accentText)
                            McpBadge(text: event.status.capitalized, color: eventColor(event.status))
                            if event.durationMs > 0 {
                                Text("\(event.durationMs) ms")
                                    .font(FlashTextStyle.note)
                                    .foregroundStyle(FlashStyle.textTertiary)
                            }
                        }
                        if !event.summary.isEmpty {
                            Text(event.summary)
                                .font(FlashTextStyle.code)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        } else {
                            Text("No tool summary returned.")
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textTertiary)
                        }
                    }
                    .padding(AiMetrics.spaceSmall)
                }
                .frame(maxHeight: AiMetrics.toolDrawerMaxHeight)
                .background(AiMetrics.codeCardFill(dark: isDark))
            }
        }
        .background(shape.fill(AiMetrics.quietSurfaceFill(dark: isDark)))
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
        .accessibilityIdentifier("flash.ai.tool.event.\(event.callId)")
    }

    private func eventSymbol(_ status: String) -> String {
        switch status {
        case "completed": return "checkmark.circle.fill"
        case "running": return "circle.dotted"
        case "denied": return "xmark.circle.fill"
        default: return "exclamationmark.triangle.fill"
        }
    }

    private func eventColor(_ status: String) -> Color {
        switch status {
        case "completed": return FlashStyle.statusSuccess
        case "running": return FlashStyle.accentText
        case "denied": return FlashStyle.statusWarning
        default: return FlashStyle.statusDanger
        }
    }
}

/// Inline MCP Tool Approval Cards and collapsible completed/denied tool event pills rendered
/// inside Quick AI and AI Chat whenever MCP tool calls are proposed or executed.
struct AiToolApprovalView: View {
    let streamId: UInt64
    let pendingCalls: [AiPendingToolCall]
    let toolEvents: [AiToolEvent]
    var allowsReadOnlySession: Bool = false
    let onDecision: (_ callId: String, _ allow: Bool, _ allowReadOnlySession: Bool) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            if !toolEvents.isEmpty {
                AiToolEventsView(toolEvents: toolEvents)
            }
            ForEach(pendingCalls) { call in
                approvalCard(call)
            }
        }
    }

    private func approvalCard(_ call: AiPendingToolCall) -> some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Image(systemName: "server.rack")
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(call.isMutating ? FlashStyle.statusWarning : FlashStyle.accentText)
                Text(call.isMutating ? "Write Tool Approval Required" : "Tool Approval Required")
                    .font(FlashTextStyle.settingsSection)
                Spacer(minLength: 0)
                McpBadge(text: call.server, color: FlashStyle.accentText)
                McpBadge(
                    text: call.isMutating ? "Write" : "Read",
                    color: call.isMutating ? FlashStyle.statusWarning : FlashStyle.statusSuccess)
            }

            Text(call.tool)
                .font(FlashTextStyle.code)
                .foregroundStyle(FlashStyle.textPrimary)
                .textSelection(.enabled)

            if !call.aclAllowed {
                Text("Blocked by current flash-ai access control policy.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
            }

            if !call.argumentsPreview.isEmpty {
                ScrollView {
                    Text(call.argumentsPreview)
                        .font(FlashTextStyle.code)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                }
                .frame(maxHeight: McpMetrics.toolPreviewMaxHeight)
                .padding(McpMetrics.spaceSmall)
                .background(
                    RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
                        .fill(FlashStyle.fillField))
            }

            HStack(spacing: McpMetrics.spaceSmall) {
                Spacer(minLength: 0)
                McpPillButton(
                    title: "Deny", symbol: "xmark", destructive: true,
                    identifier: "flash.ai.tool.deny.\(call.callId)"
                ) {
                    onDecision(call.callId, false, false)
                }
                // Mutating/write tools remain strictly per-call; only read-only tools offer session grant.
                if allowsReadOnlySession && !call.isMutating {
                    McpPillButton(
                        title: "Allow Read-Only for Chat", symbol: "checkmark.shield",
                        identifier: "flash.ai.tool.allowReadOnly.\(call.callId)"
                    ) {
                        onDecision(call.callId, true, true)
                    }
                    .disabled(!call.aclAllowed)
                }
                McpPillButton(
                    title: "Allow Once", symbol: "checkmark", prominent: true,
                    identifier: "flash.ai.tool.allow.\(call.callId)"
                ) {
                    onDecision(call.callId, true, false)
                }
                .disabled(!call.aclAllowed)
            }
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .fill(FlashStyle.bgCard)
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                .strokeBorder(
                    McpMetrics.approvalCardBorder(isMutating: call.isMutating), lineWidth: McpMetrics.dividerWidth)
        )
        .accessibilityIdentifier("flash.ai.tool.card.\(call.callId)")
    }
}

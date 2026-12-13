import SwiftUI

/// Inline MCP Tool Approval Cards and completed/denied tool event pills rendered inside Quick AI
/// and AI Chat whenever `@mcp` tool calls are proposed or executed.
struct AiToolApprovalView: View {
    let streamId: UInt64
    let pendingCalls: [AiPendingToolCall]
    let toolEvents: [AiToolEvent]
    let onDecision: (_ callId: String, _ allow: Bool) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            if !toolEvents.isEmpty {
                eventPills
            }
            ForEach(pendingCalls) { call in
                approvalCard(call)
            }
        }
    }

    private var eventPills: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            ForEach(toolEvents) { event in
                HStack(spacing: McpMetrics.spaceExtraSmall) {
                    Image(systemName: eventSymbol(event.status))
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(eventColor(event.status))
                    Text("\(event.server) / \(event.tool)")
                        .font(FlashTextStyle.code)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(McpMetrics.singleLine)
                    McpBadge(text: event.status.capitalized, color: eventColor(event.status))
                    if event.durationMs > 0 {
                        Text("\(event.durationMs) ms")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textTertiary)
                    }
                    if !event.summary.isEmpty {
                        Text(event.summary)
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(McpMetrics.singleLine)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, McpMetrics.spaceSmall)
                .padding(.vertical, McpMetrics.spaceExtraSmall)
                .background(
                    RoundedRectangle(cornerRadius: McpMetrics.pillRadius, style: .continuous)
                        .fill(FlashStyle.bgElevated)
                )
                .accessibilityIdentifier("flash.ai.tool.event.\(event.callId)")
            }
        }
    }

    private func approvalCard(_ call: AiPendingToolCall) -> some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Image(systemName: "server.rack")
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.accentText)
                Text("Tool Approval Required")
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
                    onDecision(call.callId, false)
                }
                McpPillButton(
                    title: "Allow Once", symbol: "checkmark", prominent: true,
                    identifier: "flash.ai.tool.allow.\(call.callId)"
                ) {
                    onDecision(call.callId, true)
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

    private func eventSymbol(_ status: String) -> String {
        switch status {
        case "completed": return "checkmark.circle.fill"
        case "denied": return "xmark.circle.fill"
        default: return "exclamationmark.triangle.fill"
        }
    }

    private func eventColor(_ status: String) -> Color {
        switch status {
        case "completed": return FlashStyle.statusSuccess
        case "denied": return FlashStyle.statusWarning
        default: return FlashStyle.statusDanger
        }
    }
}

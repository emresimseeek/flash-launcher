import SwiftUI

/// Live Watch tab: bounded redacted traffic feed with server, client, and kind filters.
struct McpWatchView: View {
    @Bindable var model: McpHubModel
    @State private var expandedID: String?
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(spacing: 0) {
            filterBar
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
            ScrollView {
                VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
                    if model.mcp.watchEvents.isEmpty {
                        Text(
                            "No traffic recorded yet. Sensitive values are redacted before capture, and Live Watch pauses automatically when this window closes."
                        )
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .padding(McpMetrics.spaceMedium)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous)
                                .fill(FlashStyle.bgCard))
                    } else {
                        ForEach(model.mcp.watchEvents) { event in
                            eventCard(event)
                        }
                    }
                }
                .padding(McpMetrics.spaceLarge)
            }
        }
        .accessibilityIdentifier("flash.mcp.watch")
    }

    private var filterBar: some View {
        HStack(spacing: McpMetrics.spaceSmall) {
            Circle()
                .fill(model.mcp.isWatchActive ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
            Text(model.mcp.isWatchActive ? "Live" : "Paused")
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.textSecondary)
            TextField("Server", text: $model.watchServerFilter)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: McpMetrics.filterFieldWidth)
                .onSubmit { model.refreshWatchFiltered() }
                .accessibilityIdentifier("flash.mcp.watch.serverFilter")
            TextField("Client", text: $model.watchClientFilter)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: McpMetrics.filterFieldWidth)
                .onSubmit { model.refreshWatchFiltered() }
                .accessibilityIdentifier("flash.mcp.watch.clientFilter")
            TextField("Kind", text: $model.watchKindFilter)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: McpMetrics.filterFieldWidth)
                .onSubmit { model.refreshWatchFiltered() }
                .accessibilityIdentifier("flash.mcp.watch.kindFilter")
            Spacer(minLength: 0)
            McpPillButton(title: "Refresh", symbol: "arrow.clockwise", identifier: "flash.mcp.watch.refresh") {
                model.refreshWatchFiltered()
            }
        }
        .padding(.horizontal, McpMetrics.spaceLarge)
        .padding(.vertical, McpMetrics.spaceSmall)
        .background(FlashStyle.bgElevated)
    }

    private func eventCard(_ event: McpWatchEvent) -> some View {
        let isExpanded = expandedID == event.id
        return VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            Button {
                expandedID = isExpanded ? nil : event.id
            } label: {
                HStack(spacing: McpMetrics.spaceSmall) {
                    Circle()
                        .fill(event.ok ? FlashStyle.statusSuccess : FlashStyle.statusDanger)
                        .frame(width: McpMetrics.smallDotSize, height: McpMetrics.smallDotSize)
                    McpBadge(text: event.kind, color: kindColor(event.kind))
                    Text(event.server).font(FlashTextStyle.settingsSection)
                    if let tool = event.tool, !tool.isEmpty {
                        Text(tool).font(FlashTextStyle.code).foregroundStyle(FlashStyle.textPrimary)
                    }
                    if let client = event.client, !client.isEmpty {
                        McpBadge(text: client, color: FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                    Text("\(event.durationMs) ms")
                        .font(FlashTextStyle.code)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if let error = event.error, !error.isEmpty {
                Text(error).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
            }

            if isExpanded {
                if let args = event.args, !args.isEmpty {
                    redactedBlock(title: "Arguments (redacted)", content: args)
                }
                if let response = event.response, !response.isEmpty {
                    redactedBlock(title: "Response (redacted)", content: response)
                }
            }
        }
        .padding(McpMetrics.spaceSmall)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous).fill(FlashStyle.bgCard)
        )
        .overlay(
            RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
                .strokeBorder(FlashStyle.strokeDivider, lineWidth: McpMetrics.dividerWidth)
        )
    }

    private func redactedBlock(title: String, content: String) -> some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            Text(title).font(FlashTextStyle.badge).foregroundStyle(FlashStyle.textTertiary)
            ScrollView {
                Text(content)
                    .font(FlashTextStyle.code)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .frame(maxHeight: McpMetrics.watchArgsMaxHeight)
            .padding(McpMetrics.spaceExtraSmall)
            .background(
                RoundedRectangle(cornerRadius: McpMetrics.badgeRadius, style: .continuous).fill(FlashStyle.fillField))
        }
    }

    private func kindColor(_ kind: String) -> Color {
        switch kind {
        case "denied", "throttled": return FlashStyle.statusDanger
        case "drift": return FlashStyle.statusWarning
        case "call": return FlashStyle.accentText
        default: return FlashStyle.textSecondary
        }
    }
}

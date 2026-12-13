import SwiftUI

/// Client Sync tab: detected MCP clients, dry-run diff preview, Sync, and Eject.
struct McpSyncView: View {
    @Bindable var model: McpHubModel

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                headerRow
                if previews.isEmpty {
                    emptyCard
                } else {
                    ForEach(previews) { preview in
                        clientCard(preview)
                    }
                }
                if !model.mcp.syncOutcomes.isEmpty {
                    outcomesCard
                }
            }
            .padding(McpMetrics.spaceLarge)
        }
        .accessibilityIdentifier("flash.mcp.sync")
    }

    private var previews: [McpSyncPreview] { model.mcp.syncPreviews }

    private var headerRow: some View {
        HStack(spacing: McpMetrics.spaceSmall) {
            VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                Text("Client Sync").font(FlashTextStyle.heading)
                Text(
                    "Writes gateway endpoints into installed clients while preserving foreign entries and 0600 backups."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer(minLength: 0)
            McpPillButton(title: "Preview", symbol: "eye", identifier: "flash.mcp.sync.preview") {
                model.mcp.previewSync()
            }
            McpPillButton(
                title: "Sync Detected", symbol: "arrow.triangle.2.circlepath", prominent: true,
                identifier: "flash.mcp.sync.applyAll"
            ) {
                _ = model.mcp.applySync()
            }
        }
    }

    private var emptyCard: some View {
        Text("No client sync preview loaded yet. Choose Preview to scan installed MCP clients.")
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
            .padding(McpMetrics.spaceMedium)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous).fill(FlashStyle.bgCard))
    }

    private func clientCard(_ preview: McpSyncPreview) -> some View {
        let clientInfo = model.mcp.state?.clients.first { $0.id == preview.id }
        return VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Text(preview.name).font(FlashTextStyle.settingsSection)
                McpBadge(
                    text: preview.detected ? "Detected" : "Not Installed",
                    color: preview.detected ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                if clientInfo?.synced == true {
                    McpBadge(text: "Synced", color: FlashStyle.accentText)
                }
                Spacer(minLength: 0)
                McpPillButton(
                    title: "Sync", symbol: "arrow.triangle.2.circlepath",
                    identifier: "flash.mcp.sync.apply.\(preview.id)"
                ) {
                    _ = model.mcp.applySync(clients: [preview.id])
                }
                if clientInfo?.synced == true {
                    McpPillButton(
                        title: "Eject", symbol: "eject", destructive: true,
                        identifier: "flash.mcp.sync.eject.\(preview.id)"
                    ) {
                        _ = model.mcp.ejectClients(clients: [preview.id])
                    }
                }
            }
            if !preview.configPath.isEmpty {
                Text(preview.configPath)
                    .font(FlashTextStyle.code)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(McpMetrics.singleLine)
            }
            diffLine(label: "Add", items: preview.add, color: FlashStyle.statusSuccess)
            diffLine(label: "Update", items: preview.update, color: FlashStyle.accentText)
            diffLine(label: "Remove", items: preview.remove, color: FlashStyle.statusWarning)
            diffLine(label: "Foreign Preserved", items: preview.foreignPreserved, color: FlashStyle.textSecondary)
            ForEach(preview.warnings, id: \.self) { warning in
                Text(warning).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusWarning)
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

    @ViewBuilder
    private func diffLine(label: String, items: [String], color: Color) -> some View {
        if !items.isEmpty {
            HStack(spacing: McpMetrics.spaceSmall) {
                McpBadge(text: label, color: color)
                Text(items.joined(separator: ", "))
                    .font(FlashTextStyle.caption)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(McpMetrics.twoLines)
            }
        }
    }

    private var outcomesCard: some View {
        VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            Text("Last Sync Results").font(FlashTextStyle.captionMedium).foregroundStyle(FlashStyle.textSecondary)
            ForEach(model.mcp.syncOutcomes) { outcome in
                HStack(spacing: McpMetrics.spaceSmall) {
                    McpBadge(
                        text: outcome.ok ? "OK" : "Error",
                        color: outcome.ok ? FlashStyle.statusSuccess : FlashStyle.statusDanger)
                    Text(outcome.id).font(FlashTextStyle.settingsRow)
                    Text("+\(outcome.added) ~\(outcome.updated) -\(outcome.removed)")
                        .font(FlashTextStyle.code)
                        .foregroundStyle(FlashStyle.textSecondary)
                    if let error = outcome.error, !error.isEmpty {
                        Text(error).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
                    }
                    Spacer(minLength: 0)
                }
            }
        }
        .padding(McpMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.cardRadius, style: .continuous).fill(FlashStyle.bgElevated))
    }
}

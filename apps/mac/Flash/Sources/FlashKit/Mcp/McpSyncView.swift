import SwiftUI

/// Client Sync tab: detected MCP clients grouped cleanly above not-installed clients, dry-run diff
/// chips, and 1-click Sync / Eject controls.
struct McpSyncView: View {
    @Bindable var model: McpHubModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var previews: [McpSyncPreview] { model.mcp.syncPreviews }
    private var detectedPreviews: [McpSyncPreview] { previews.filter(\.detected) }
    private var missingPreviews: [McpSyncPreview] { previews.filter { !$0.detected } }

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: McpMetrics.spaceMedium) {
                headerCard
                if previews.isEmpty {
                    emptyCard
                } else {
                    if !detectedPreviews.isEmpty {
                        sectionHeading("Detected Clients (\(detectedPreviews.count))")
                        ForEach(detectedPreviews) { clientCard($0, muted: false) }
                    }
                    if !missingPreviews.isEmpty {
                        sectionHeading("Not Installed (\(missingPreviews.count))")
                        ForEach(missingPreviews) { clientCard($0, muted: true) }
                    }
                }
                if !model.mcp.syncOutcomes.isEmpty {
                    outcomesCard
                }
            }
            .padding(McpMetrics.inspectorPadding)
        }
        .accessibilityIdentifier("flash.mcp.sync")
    }

    private func sectionHeading(_ title: String) -> some View {
        Text(title)
            .font(FlashTextStyle.captionMedium)
            .foregroundStyle(FlashStyle.textTertiary)
    }

    private var headerCard: some View {
        let syncedCount = model.mcp.state?.counts.syncedClients ?? 0
        return McpGlassCard(isDark: isDark) {
            HStack(spacing: McpMetrics.spaceSmall) {
                VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
                    Text("Client Sync").font(FlashTextStyle.heading)
                    Text(
                        "\(detectedPreviews.count) detected \u{00B7} \(syncedCount) synced \u{00B7} preserves foreign entries with 0600 backups"
                    )
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                McpPillButton(title: "Refresh Preview", symbol: "eye", identifier: "flash.mcp.sync.preview") {
                    model.mcp.previewSync()
                }
                McpPillButton(
                    title: "Sync All Detected", symbol: "arrow.triangle.2.circlepath", prominent: true,
                    identifier: "flash.mcp.sync.applyAll"
                ) {
                    _ = model.mcp.applySync()
                }
            }
        }
    }

    private var emptyCard: some View {
        McpGlassCard(isDark: isDark) {
            Text("No client sync preview loaded yet. Choose Refresh Preview to scan installed MCP clients.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
        }
    }

    private func clientCard(_ preview: McpSyncPreview, muted: Bool) -> some View {
        let clientInfo = model.mcp.state?.clients.first { $0.id == preview.id }
        let isSynced = clientInfo?.synced == true
        let hasPendingChanges = !preview.add.isEmpty || !preview.update.isEmpty || !preview.remove.isEmpty
        let dotColor: Color =
            if !preview.detected {
                FlashStyle.textTertiary
            } else if isSynced && !hasPendingChanges {
                FlashStyle.statusSuccess
            } else if hasPendingChanges {
                FlashStyle.statusWarning
            } else {
                FlashStyle.accentText
            }
        return McpGlassCard(isDark: isDark) {
            HStack(spacing: McpMetrics.spaceSmall) {
                Circle()
                    .fill(dotColor)
                    .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
                VStack(alignment: .leading, spacing: McpMetrics.dividerWidth) {
                    HStack(spacing: McpMetrics.spaceSmall) {
                        Text(preview.name).font(FlashTextStyle.settingsSection)
                        if isSynced {
                            McpBadge(text: "Synced", color: FlashStyle.statusSuccess)
                        } else if preview.detected {
                            McpBadge(text: "Detected", color: FlashStyle.accentText)
                        } else {
                            McpBadge(text: "Not Installed", color: FlashStyle.textTertiary)
                        }
                    }
                    if !preview.configPath.isEmpty {
                        Text(preview.configPath)
                            .font(McpMetrics.monoSmallFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .lineLimit(McpMetrics.singleLine)
                    }
                }
                Spacer(minLength: 0)
                McpPillButton(
                    title: "Sync", symbol: "arrow.triangle.2.circlepath",
                    prominent: preview.detected && !isSynced,
                    identifier: "flash.mcp.sync.apply.\(preview.id)"
                ) {
                    _ = model.mcp.applySync(clients: [preview.id])
                }
                if isSynced {
                    McpPillButton(
                        title: "Eject", symbol: "eject", destructive: true,
                        identifier: "flash.mcp.sync.eject.\(preview.id)"
                    ) {
                        _ = model.mcp.ejectClients(clients: [preview.id])
                    }
                }
            }

            if hasPendingChanges || !preview.foreignPreserved.isEmpty {
                HStack(spacing: McpMetrics.spaceSmall) {
                    if !preview.add.isEmpty {
                        McpBadge(text: "+\(preview.add.count) Add", color: FlashStyle.statusSuccess)
                    }
                    if !preview.update.isEmpty {
                        McpBadge(text: "~\(preview.update.count) Update", color: FlashStyle.accentText)
                    }
                    if !preview.remove.isEmpty {
                        McpBadge(text: "-\(preview.remove.count) Remove", color: FlashStyle.statusWarning)
                    }
                    if !preview.foreignPreserved.isEmpty {
                        McpBadge(
                            text: "\(preview.foreignPreserved.count) Foreign Preserved",
                            color: FlashStyle.textSecondary)
                    }
                }
            }

            ForEach(preview.warnings, id: \.self) { warning in
                Text(warning).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusWarning)
            }
        }
        .opacity(muted ? McpMetrics.mutedCardOpacity : McpMetrics.fullOpacity)
    }

    private var outcomesCard: some View {
        McpGlassCard(isDark: isDark) {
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
    }
}

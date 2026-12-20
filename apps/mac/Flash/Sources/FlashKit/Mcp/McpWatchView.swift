import AppKit
import SwiftUI

/// Live Watch tab: sleek live-filtered timeline of redacted MCP traffic with status/latency pills
/// and expandable redacted JSON payload inspector.
struct McpWatchView: View {
    @Bindable var model: McpHubModel
    @State private var expandedID: String?
    @State private var copiedBlockID: String?
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var serverOptions: [String] {
        var set = Set(model.mcp.watchEvents.map(\.server))
        for server in model.mcp.state?.servers ?? [] { set.insert(server.name) }
        set.insert("flash")
        return set.filter { !$0.isEmpty }.sorted()
    }

    private var clientOptions: [String] {
        var set = Set(model.mcp.watchEvents.compactMap(\.client))
        for client in model.mcp.state?.clients ?? [] { set.insert(client.id) }
        set.insert("flash-ai")
        return set.filter { !$0.isEmpty }.sorted()
    }

    private static let kindOptions = ["call", "denied", "throttled", "drift", "list"]

    private var filteredEvents: [McpWatchEvent] {
        let query = model.watchSearchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return model.mcp.watchEvents.filter { event in
            if !model.watchServerFilter.isEmpty,
                event.server.caseInsensitiveCompare(model.watchServerFilter) != .orderedSame
            {
                return false
            }
            if !model.watchClientFilter.isEmpty,
                (event.client ?? "").caseInsensitiveCompare(model.watchClientFilter) != .orderedSame
            {
                return false
            }
            if !model.watchKindFilter.isEmpty,
                event.kind.caseInsensitiveCompare(model.watchKindFilter) != .orderedSame
            {
                return false
            }
            if !query.isEmpty {
                let hay = "\(event.server) \(event.tool ?? "") \(event.client ?? "") \(event.kind) \(event.error ?? "")"
                    .lowercased()
                return hay.contains(query)
            }
            return true
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            filterBar
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: McpMetrics.dividerWidth)
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: McpMetrics.spaceSmall) {
                    if filteredEvents.isEmpty {
                        McpGlassCard(isDark: isDark) {
                            Text(
                                model.mcp.watchEvents.isEmpty
                                    ? "No traffic recorded yet. Sensitive values are redacted before capture, and Live Watch pauses automatically when this window closes."
                                    : "No watch events match the active filters."
                            )
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                        }
                    } else {
                        ForEach(filteredEvents) { event in
                            eventCard(event)
                        }
                    }
                }
                .padding(McpMetrics.inspectorPadding)
            }
        }
        .accessibilityIdentifier("flash.mcp.watch")
    }

    private var filterBar: some View {
        let hasFilters =
            !model.watchServerFilter.isEmpty || !model.watchClientFilter.isEmpty
            || !model.watchKindFilter.isEmpty || !model.watchSearchText.isEmpty
        return HStack(spacing: McpMetrics.spaceSmall) {
            HStack(spacing: McpMetrics.spaceExtraSmall) {
                Circle()
                    .fill(model.mcp.isWatchActive ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                    .frame(width: McpMetrics.statusDotSize, height: McpMetrics.statusDotSize)
                Text(model.mcp.isWatchActive ? "Live" : "Paused")
                    .font(FlashTextStyle.captionMedium)
                    .foregroundStyle(model.mcp.isWatchActive ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
            }

            filterMenu(
                label: "Server",
                value: model.watchServerFilter,
                options: serverOptions,
                identifier: "flash.mcp.watch.serverFilter"
            ) {
                model.watchServerFilter = $0
                model.refreshWatchFiltered()
            }

            filterMenu(
                label: "Client",
                value: model.watchClientFilter,
                options: clientOptions,
                identifier: "flash.mcp.watch.clientFilter"
            ) {
                model.watchClientFilter = $0
                model.refreshWatchFiltered()
            }

            filterMenu(
                label: "Kind",
                value: model.watchKindFilter,
                options: Self.kindOptions,
                identifier: "flash.mcp.watch.kindFilter"
            ) {
                model.watchKindFilter = $0
                model.refreshWatchFiltered()
            }

            TextField("Filter tools or errors\u{2026}", text: $model.watchSearchText)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: McpMetrics.searchFieldWidth)
                .accessibilityIdentifier("flash.mcp.watch.search")

            Spacer(minLength: 0)

            if hasFilters {
                McpPillButton(title: "Clear", symbol: "xmark", identifier: "flash.mcp.watch.clear") {
                    model.clearWatchFilters()
                }
            }
            McpPillButton(title: "Refresh", symbol: "arrow.clockwise", identifier: "flash.mcp.watch.refresh") {
                model.refreshWatchFiltered()
            }
        }
        .padding(.horizontal, McpMetrics.inspectorPadding)
        .padding(.vertical, McpMetrics.spaceSmall)
        .background(McpMetrics.glassCardFill(dark: isDark))
    }

    private func filterMenu(
        label: String, value: String, options: [String], identifier: String,
        onSelect: @escaping (String) -> Void
    ) -> some View {
        Menu {
            Button("All") { onSelect("") }
            Divider()
            ForEach(options, id: \.self) { option in
                Button(option) { onSelect(option) }
            }
        } label: {
            StitchMenuPillLabel(
                title: value.isEmpty ? "\(label): All" : "\(label): \(value)",
                isDark: isDark)
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .accessibilityIdentifier(identifier)
    }

    private func eventCard(_ event: McpWatchEvent) -> some View {
        let isExpanded = expandedID == event.id
        let shape = RoundedRectangle(cornerRadius: McpMetrics.controlRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            Button {
                expandedID = isExpanded ? nil : event.id
            } label: {
                HStack(spacing: McpMetrics.spaceSmall) {
                    Text(shortTime(event.ts))
                        .font(McpMetrics.monoSmallFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .frame(width: McpMetrics.timestampWidth, alignment: .leading)
                    McpBadge(
                        text: event.ok ? "OK" : "ERR",
                        color: event.ok ? FlashStyle.statusSuccess : FlashStyle.statusDanger)
                    McpBadge(text: event.kind, color: kindColor(event.kind))
                    Text(event.tool.map { "\(event.server) \u{00B7} \($0)" } ?? event.server)
                        .font(FlashTextStyle.code)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(McpMetrics.singleLine)
                    if let client = event.client, !client.isEmpty {
                        McpBadge(text: client, color: FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                    McpBadge(text: "\(event.durationMs) ms", color: latencyColor(event.durationMs))
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if let error = event.error, !error.isEmpty {
                Text(error).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
            }

            if isExpanded {
                if let args = event.args, !args.isEmpty {
                    redactedBlock(id: "\(event.id)-args", title: "Arguments (redacted)", content: args)
                }
                if let response = event.response, !response.isEmpty {
                    redactedBlock(id: "\(event.id)-res", title: "Response (redacted)", content: response)
                }
            }
        }
        .padding(McpMetrics.spaceSmall)
        .background(shape.fill(McpMetrics.glassCardFill(dark: isDark)))
        .overlay(shape.strokeBorder(McpMetrics.glassCardBorder(dark: isDark), lineWidth: McpMetrics.dividerWidth))
    }

    private func redactedBlock(id: String, title: String, content: String) -> some View {
        let isCopied = copiedBlockID == id
        let shape = RoundedRectangle(cornerRadius: McpMetrics.badgeRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: McpMetrics.spaceExtraSmall) {
            HStack {
                Text(title).font(FlashTextStyle.badge).foregroundStyle(FlashStyle.textTertiary)
                Spacer(minLength: 0)
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(content, forType: .string)
                    copiedBlockID = id
                    Task { @MainActor in
                        try? await Task.sleep(for: McpMetrics.copyResetDelay)
                        if copiedBlockID == id { copiedBlockID = nil }
                    }
                } label: {
                    Label(isCopied ? "Copied" : "Copy", systemImage: isCopied ? "checkmark" : "doc.on.doc")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(isCopied ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
            ScrollView {
                Text(content)
                    .font(FlashTextStyle.code)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .frame(maxHeight: McpMetrics.watchArgsMaxHeight)
            .padding(McpMetrics.spaceSmall)
            .background(shape.fill(McpMetrics.codeWellFill(dark: isDark)))
            .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: McpMetrics.dividerWidth))
        }
    }

    private func shortTime(_ ts: String) -> String {
        if let tIdx = ts.firstIndex(of: "T") {
            let afterT = ts[ts.index(after: tIdx)...]
            return String(afterT.prefix(8))
        }
        return String(ts.prefix(8))
    }

    private func latencyColor(_ ms: UInt64) -> Color {
        if ms >= McpMetrics.slowLatencyMs { return FlashStyle.statusDanger }
        if ms >= McpMetrics.fastLatencyMs { return FlashStyle.statusWarning }
        return FlashStyle.statusSuccess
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

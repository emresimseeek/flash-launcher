import SwiftUI

// MARK: - Focus Timer Card

struct FocusTimerWidgetCard: View {
    let card: WidgetCardDTO
    let liveTimer: FloatingTimerSnapshot?
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }

    private var timerState: String {
        if let liveTimer {
            switch liveTimer.state {
            case .idle: return "idle"
            case .running: return "live"
            case .paused: return "paused"
            case .completed: return "done"
            }
        }
        return card.statusKind
    }

    private var readout: String {
        if let liveTimer, liveTimer.state != .idle {
            return liveTimer.readout
        }
        return card.badge
    }

    private var progress01: Double {
        liveTimer?.progress01 ?? 0
    }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "Timer",
            statusBadge: timerState == "idle" ? "Ready" : readout,
            statusKind: timerState,
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            switch timerState {
            case "live", "paused":
                runningContent
            case "done":
                completedContent
            default:
                idlePresetsContent
            }
        }
    }

    private var idlePresetsContent: some View {
        let presets: [(label: String, secs: String)] =
            isCompact
            ? [("15m", "900"), ("25m", "1500")]
            : [("5m", "300"), ("15m", "900"), ("25m", "1500"), ("45m", "2700")]
        return VStack(alignment: .leading, spacing: WidgetMetrics.tightGap) {
            Text(isCompact ? "Start Focus" : "Quick Pomodoro & Countdown")
                .font(WidgetMetrics.cardSubtitleFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
            HStack(spacing: WidgetMetrics.microGap) {
                ForEach(presets, id: \.secs) { preset in
                    WidgetInlineControlButton(
                        label: preset.label,
                        symbol: nil,
                        style: preset.secs == "1500" ? "primary" : "secondary",
                        tone: card.accentTone,
                        accessibilityText: "Start \(preset.label) Timer"
                    ) {
                        onEvent(.inlineAction(card: card, actionId: "timer_preset", target: preset.secs))
                    }
                }
            }
        }
    }

    private var runningContent: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.microGap) {
            HStack(spacing: WidgetMetrics.innerGap) {
                Text(readout)
                    .font(WidgetMetrics.heroFont)
                    .tracking(WidgetMetrics.heroTracking)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: 0)
                HStack(spacing: WidgetMetrics.microGap) {
                    WidgetInlineControlButton(
                        label: "",
                        symbol: timerState == "live" ? "pause.fill" : "play.fill",
                        style: "primary",
                        tone: card.accentTone,
                        accessibilityText: timerState == "live" ? "Pause Timer" : "Resume Timer"
                    ) {
                        onEvent(.inlineAction(card: card, actionId: "timer_toggle", target: ""))
                    }
                    if !isCompact {
                        WidgetInlineControlButton(
                            label: "+5m",
                            symbol: nil,
                            style: "secondary",
                            tone: card.accentTone,
                            accessibilityText: "Add 5 Minutes"
                        ) {
                            onEvent(.inlineAction(card: card, actionId: "timer_extend", target: "300"))
                        }
                    }
                    WidgetInlineControlButton(
                        label: "",
                        symbol: "arrow.counterclockwise",
                        style: "secondary",
                        tone: card.accentTone,
                        accessibilityText: "Reset Timer"
                    ) {
                        onEvent(.inlineAction(card: card, actionId: "timer_reset", target: ""))
                    }
                }
            }
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(WidgetMetrics.progressTrackColor(dark: isDark))
                    Capsule()
                        .fill(WidgetMetrics.toneColor(card.accentTone, dark: isDark))
                        .frame(width: max(geo.size.width * CGFloat(progress01), 0))
                }
            }
            .frame(height: WidgetMetrics.progressBarHeight)
        }
    }

    private var completedContent: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            Text("Done!")
                .font(WidgetMetrics.heroFont)
                .foregroundStyle(
                    WidgetMetrics.statusPillForeground(tone: card.accentTone, statusKind: "done", dark: isDark))
            Spacer(minLength: 0)
            WidgetInlineControlButton(
                label: "Break 5m",
                symbol: nil,
                style: "primary",
                tone: card.accentTone,
                accessibilityText: "Start 5 Minute Break"
            ) {
                onEvent(.inlineAction(card: card, actionId: "timer_preset", target: "300"))
            }
            WidgetInlineControlButton(
                label: "",
                symbol: "arrow.counterclockwise",
                style: "secondary",
                tone: card.accentTone,
                accessibilityText: "Reset Timer"
            ) {
                onEvent(.inlineAction(card: card, actionId: "timer_reset", target: ""))
            }
        }
    }
}

// MARK: - Quick Notes & Tasks Card

struct NotesTasksWidgetCard: View {
    let card: WidgetCardDTO
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }
    private var isWide: Bool { card.colSpan >= 10 }

    private struct TaskEntry: Identifiable {
        let id: String
        let title: String
        let completed: Bool
    }

    private var mode: String { card.payload["mode"]?.stringValue ?? "auto" }
    private var pinnedNote: [String: WidgetJSONValue]? { card.payload["pinned_note"]?.objectValue }
    private var tasks: [TaskEntry] {
        guard let arr = card.payload["tasks"]?.arrayValue else { return [] }
        return arr.compactMap { item in
            guard let id = item["id"]?.stringValue, let title = item["title"]?.stringValue else { return nil }
            return TaskEntry(id: id, title: title, completed: item["completed"]?.boolValue ?? false)
        }
    }

    private var shouldShowTasksPrimary: Bool {
        (mode == "tasks" && !tasks.isEmpty) || (mode == "auto" && pinnedNote == nil && !tasks.isEmpty)
    }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "Notes & Tasks",
            statusBadge: card.badge,
            statusKind: "idle",
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            if isWide, pinnedNote != nil, !tasks.isEmpty {
                HStack(spacing: WidgetMetrics.innerGap) {
                    noteExcerptColumn
                    Rectangle()
                        .fill(WidgetMetrics.hairlineDivider(dark: isDark))
                        .frame(width: WidgetMetrics.borderWidth)
                    tasksListColumn(limit: 2)
                }
            } else if shouldShowTasksPrimary {
                HStack(spacing: WidgetMetrics.tightGap) {
                    tasksListColumn(limit: isCompact ? 1 : 2)
                    if !isCompact {
                        quickAddButton
                    }
                }
            } else {
                HStack(spacing: WidgetMetrics.tightGap) {
                    noteExcerptColumn
                    if !isCompact {
                        quickAddButton
                    }
                }
            }
        }
    }

    private var noteExcerptColumn: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
            Text(pinnedNote?["title"]?.stringValue ?? card.title)
                .font(WidgetMetrics.cardTitleFont)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(1)
            Text(pinnedNote?["excerpt"]?.stringValue ?? card.subtitle)
                .font(WidgetMetrics.cardSubtitleFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(2)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func tasksListColumn(limit: Int) -> some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.microGap) {
            ForEach(Array(tasks.prefix(limit))) { task in
                Button {
                    onEvent(.inlineAction(card: card, actionId: "toggle_task", target: task.id))
                } label: {
                    HStack(spacing: WidgetMetrics.tightGap) {
                        Image(systemName: task.completed ? "checkmark.circle.fill" : "circle")
                            .font(WidgetMetrics.secondaryGlyphFont)
                            .foregroundStyle(
                                task.completed
                                    ? WidgetMetrics.toneColor(card.accentTone, dark: isDark)
                                    : FlashStyle.textTertiary
                            )
                        Text(task.title)
                            .font(WidgetMetrics.cardSubtitleFont)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(1)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Toggle task \(task.title)")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var quickAddButton: some View {
        WidgetInlineControlButton(
            label: "",
            symbol: "plus",
            style: "secondary",
            tone: card.accentTone,
            accessibilityText: "Quick Add Note"
        ) {
            onEvent(.inlineAction(card: card, actionId: "quick_add_note", target: ""))
        }
    }
}

// MARK: - Recent Clipboard Card

struct ClipboardWidgetCard: View {
    let card: WidgetCardDTO
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var hasClip: Bool { card.payload["has_clip"]?.boolValue ?? false }
    private var clipId: String { card.payload["clip_id"]?.stringValue ?? card.actionTarget }
    private var clipType: String { card.payload["clip_type"]?.stringValue ?? "text" }
    private var colorHex: String { card.payload["color_hex"]?.stringValue ?? "" }
    private var urlHost: String { card.payload["url_host"]?.stringValue ?? "" }
    private var isCompact: Bool { card.colSpan <= 3 }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "Clipboard",
            statusBadge: card.badge,
            statusKind: "idle",
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            HStack(spacing: WidgetMetrics.innerGap) {
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    HStack(spacing: WidgetMetrics.tightGap) {
                        if clipType == "color", let swatch = WidgetMetrics.colorFromHex(colorHex) {
                            Circle()
                                .fill(swatch)
                                .frame(width: WidgetMetrics.colorSwatchSize, height: WidgetMetrics.colorSwatchSize)
                        } else if clipType == "url" {
                            Image(systemName: "globe")
                                .font(WidgetMetrics.secondaryGlyphFont)
                                .foregroundStyle(FlashStyle.textSecondary)
                        } else if clipType == "image" {
                            Image(systemName: "photo")
                                .font(WidgetMetrics.secondaryGlyphFont)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                        Text(card.title)
                            .font(WidgetMetrics.cardTitleFont)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(1)
                    }
                    Text(urlHost.isEmpty ? card.subtitle : urlHost)
                        .font(WidgetMetrics.cardSubtitleFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                if hasClip && !clipId.isEmpty {
                    WidgetInlineControlButton(
                        label: isCompact ? "" : "Copy",
                        symbol: "doc.on.doc",
                        style: "primary",
                        tone: card.accentTone,
                        accessibilityText: "Copy Recent Clip"
                    ) {
                        onEvent(.inlineAction(card: card, actionId: "copy_clip", target: clipId))
                    }
                }
            }
        }
    }
}

// MARK: - Flash AI & Plugin Slot Cards

struct AiSessionsWidgetCard: View {
    let card: WidgetCardDTO
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isCompact: Bool { card.colSpan <= 3 }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "Flash AI",
            statusBadge: card.badge,
            statusKind: "idle",
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            HStack(spacing: WidgetMetrics.innerGap) {
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text(card.title)
                        .font(WidgetMetrics.cardTitleFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text(card.subtitle)
                        .font(WidgetMetrics.cardSubtitleFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                WidgetInlineControlButton(
                    label: isCompact ? "" : "+ New",
                    symbol: isCompact ? "plus" : nil,
                    style: "primary",
                    tone: card.accentTone,
                    accessibilityText: "New AI Chat"
                ) {
                    onEvent(.inlineAction(card: card, actionId: "new_ai_chat", target: ""))
                }
            }
        }
    }
}

struct PluginWidgetCard: View {
    let card: WidgetCardDTO
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isCompact: Bool { card.colSpan <= 3 }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "Plugin",
            statusBadge: card.badge,
            statusKind: card.statusKind,
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            HStack(spacing: WidgetMetrics.innerGap) {
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text(card.title)
                        .font(WidgetMetrics.cardTitleFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text(card.subtitle)
                        .font(WidgetMetrics.cardSubtitleFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                if !isCompact {
                    WidgetInlineControlButton(
                        label: "Open",
                        symbol: "arrow.up.right",
                        style: "secondary",
                        tone: card.accentTone,
                        accessibilityText: "Open \(card.title)"
                    ) {
                        onEvent(.primary(card))
                    }
                }
            }
        }
    }
}

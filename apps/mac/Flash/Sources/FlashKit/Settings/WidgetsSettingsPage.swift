import SwiftUI

/// Settings > Widgets: studio-grade configuration for the opt-in Liquid Glass Root Search Bento
/// Widgets with a Live Launcher Canvas Preview, Layout & Shortcut controls, drag-and-drop Active
/// Widgets Board, and 2-column Visual Widget Gallery.
struct WidgetsSettingsPage: View {
    @Bindable var model: ThemeStudioModel
    @State private var previewPage: Int = 0
    @State private var draggedWidgetId: String?

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var previewCards: [WidgetCardDTO] {
        if model.widgetsEnabled && !model.widgetCards.isEmpty {
            return model.widgetCards
        }
        return Self.syntheticPreviewCards(for: model)
    }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.widgets.rawValue) {
            liveCanvasCard
            displayControlsCard
            WidgetsActiveBoardCard(model: model, draggedWidgetId: $draggedWidgetId)
            WidgetsVisualGallerySection(model: model)
            StitchSettingsNote(error: model.errorText, warning: nil)
        }
        .accessibilityIdentifier("flash.settings.widgets")
        .onAppear { model.reload() }
    }

    // MARK: - Live Launcher Canvas Preview

    private var liveCanvasCard: some View {
        StitchSectionCard(
            "Live Launcher Canvas",
            footer: model.widgetsEnabled
                ? "Changes to layout, widget order, sizes, and configuration reflect instantaneously."
                : "Strictly opt-in: 0 px layout overhead and 0 background CPU while disabled."
        ) {
            let shellShape = RoundedRectangle(cornerRadius: WidgetMetrics.canvasCornerRadius, style: .continuous)
            ZStack {
                VStack(spacing: 0) {
                    fauxSearchBar
                    Rectangle()
                        .fill(WidgetMetrics.hairlineDivider(dark: isDark))
                        .frame(height: WidgetMetrics.borderWidth)
                    WidgetBentoSurfaceView(
                        cards: previewCards,
                        layoutMode: model.widgetsLayout,
                        shortcutDisplay: model.widgetsShortcutDisplay,
                        isModifierHeld: false,
                        liveCoordinator: nil,
                        isInteractive: false,
                        themeRevision: 0,
                        currentPage: $previewPage,
                        onEvent: { _ in }
                    )
                    .padding(.horizontal, WidgetMetrics.cardPaddingH)
                    .padding(.top, WidgetMetrics.stripPadTop)
                    .padding(.bottom, WidgetMetrics.cardPaddingV)
                }
                .background(shellShape.fill(WidgetMetrics.canvasShellFill(dark: isDark)))
                .clipShape(shellShape)
                .overlay(
                    shellShape.strokeBorder(
                        WidgetMetrics.canvasBorder(dark: isDark),
                        lineWidth: WidgetMetrics.borderWidth)
                )
                .opacity(model.widgetsEnabled ? WidgetMetrics.fullOpacity : WidgetMetrics.dimOpacity)

                if !model.widgetsEnabled {
                    enableOverlayPill
                }
            }
            .accessibilityIdentifier("flash.settings.widgets.preview")
        }
    }

    private var fauxSearchBar: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            Image(systemName: "magnifyingglass")
                .font(WidgetMetrics.cardTitleFont)
                .foregroundStyle(FlashStyle.textTertiary)
            Text("Search Flash\u{2026}")
                .font(WidgetMetrics.cardTitleFont)
                .foregroundStyle(FlashStyle.textTertiary)
            Spacer(minLength: 0)
            Text("Clipboard \u{21E5}")
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textTertiary)
        }
        .padding(.horizontal, WidgetMetrics.cardPaddingH)
        .frame(height: WidgetMetrics.canvasSearchHeight)
    }

    private var enableOverlayPill: some View {
        let pillShape = Capsule()
        return Button {
            model.setWidgetsEnabled(true)
        } label: {
            HStack(spacing: WidgetMetrics.tightGap) {
                Image(systemName: "square.grid.2x2.fill")
                    .font(WidgetMetrics.secondaryGlyphFont)
                Text("Enable Root Search Widgets")
                    .font(WidgetMetrics.cardTitleFont)
            }
            .foregroundStyle(FlashStyle.textPrimary)
            .padding(.horizontal, WidgetMetrics.canvasOverlayPadH)
            .padding(.vertical, WidgetMetrics.canvasOverlayPadV)
            .background(
                pillShape
                    .fill(WidgetMetrics.canvasOverlayGlassFill(dark: isDark))
                    .overlay(
                        pillShape.strokeBorder(
                            WidgetMetrics.canvasBorder(dark: isDark),
                            lineWidth: WidgetMetrics.borderWidth))
            )
            .contentShape(pillShape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.settings.widgets.enableOverlay")
    }

    // MARK: - Display & Shortcut Controls

    private var displayControlsCard: some View {
        StitchSectionCard(
            "Display & Shortcuts",
            footer:
                "Press \u{2325}\u{2318}1\u{2013}9 while Root Search is empty to trigger any widget directly. Hold \u{2325}\u{2318} keeps live badges clean at rest."
        ) {
            StitchToggleRow(
                "Show Root Search Widgets",
                subtitle: "Display live Liquid Glass Bento cards above empty Root Search results",
                isOn: Binding(get: { model.widgetsEnabled }, set: { model.setWidgetsEnabled($0) }),
                identifier: "flash.settings.widgets.enabled")

            StitchSettingRow(
                "Layout Style",
                subtitle: "Single horizontal strip or balanced 2-row Bento grid"
            ) {
                StitchSegmentedControl(
                    options: [
                        (value: "strip", title: "Compact Strip"),
                        (value: "grid", title: "Bento Grid"),
                    ],
                    selection: Binding(
                        get: { model.widgetsLayout },
                        set: { model.setWidgetsLayout($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.widgets.layout"
                )
            }

            StitchSettingRow(
                "Shortcut Keycaps",
                subtitle: "Show 1\u{2013}9 slot overlays only while holding \u{2325}\u{2318}, always, or off"
            ) {
                StitchSegmentedControl(
                    options: [
                        (value: "on_modifier", title: "Hold \u{2325}\u{2318}"),
                        (value: "always", title: "Always"),
                        (value: "off", title: "Off"),
                    ],
                    selection: Binding(
                        get: { model.widgetsShortcutDisplay },
                        set: { model.setWidgetsShortcutDisplay($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.widgets.shortcutDisplay"
                )
            }
        }
    }

    // MARK: - Preview Fallback Synthesis (when widgets are disabled)

    private static func syntheticPreviewCards(for model: ThemeStudioModel) -> [WidgetCardDTO] {
        let ids =
            model.activeWidgetSlotIds.isEmpty
            ? ["now_playing", "next_event", "weather", "system_monitor"]
            : model.activeWidgetSlotIds
        let count = min(ids.count, 4)
        let span: UInt8 = count <= 1 ? 12 : (count == 2 ? 6 : (count == 3 ? 4 : 3))
        return ids.prefix(4).enumerated().map { idx, id in
            syntheticCard(id: id, slot: UInt8(idx + 1), span: span, size: model.resolvedWidgetSize(for: id))
        }
    }

    private static func syntheticCard(id: String, slot: UInt8, span: UInt8, size: String) -> WidgetCardDTO {
        switch id {
        case "now_playing":
            return WidgetCardDTO(
                id: id, kind: id, slot: slot, title: "Midnight City", subtitle: "M83", badge: "Playing",
                icon: "music", active: true, actionId: "media_toggle", actionTarget: "spotify",
                size: size, colSpan: span, rowIndex: 0, accentTone: "rose", statusKind: "live",
                payload: .object(["playing": .bool(true), "app_name": .string("Spotify")]))
        case "next_event":
            return WidgetCardDTO(
                id: id, kind: id, slot: slot, title: "Design Sync", subtitle: "15:00 \u{00B7} Work",
                badge: "In 12m", icon: "calendar", active: true, actionId: "join_meeting", actionTarget: "",
                size: size, colSpan: span, rowIndex: 0, accentTone: "indigo", statusKind: "live",
                payload: .object([
                    "upcoming_count": .int(2), "calendar_name": .string("Work"),
                    "join_url": .string("https://meet.google.com/abc"), "video_provider": .string("Meet"),
                ]))
        case "weather":
            return WidgetCardDTO(
                id: id, kind: id, slot: slot, title: "Istanbul", subtitle: "Partly Cloudy", badge: "22\u{00B0}C",
                icon: "cloud.sun", active: false, actionId: "open_widget_config", actionTarget: "weather",
                size: size, colSpan: span, rowIndex: 0, accentTone: "sky", statusKind: "idle",
                payload: .object(["city": .string("Istanbul"), "unit": .string("c")]))
        case "system_monitor":
            return WidgetCardDTO(
                id: id, kind: id, slot: slot, title: "CPU 18%", subtitle: "RAM 62% \u{00B7} BAT 88%",
                badge: "18%", icon: "cpu", active: false, actionId: "open_monitor", actionTarget: "",
                size: size, colSpan: span, rowIndex: 0, accentTone: "emerald", statusKind: "live",
                payload: .object(["cpu_percent": .int(18), "ram_percent": .int(62), "battery_percent": .int(88)]))
        default:
            let desc = ThemeStudioModel.allWidgetDescriptors.first(where: { $0.id == id })
            return WidgetCardDTO(
                id: id, kind: id.hasPrefix("plugin:") ? "plugin" : id, slot: slot,
                title: desc?.title ?? id, subtitle: desc?.subtitle ?? "Ready", badge: "Ready",
                icon: desc?.symbol ?? "puzzle", active: false, actionId: "", actionTarget: "",
                size: size, colSpan: span, rowIndex: 0, accentTone: id, statusKind: "idle")
        }
    }
}

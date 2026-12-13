import SwiftUI

/// Settings > Widgets: dedicated configuration page for the opt-in Liquid Glass Root Search Widget
/// Strip, complete with a live visual preview, master & layout toggles, and per-widget ordering.
struct WidgetsSettingsPage: View {
    @Bindable var model: ThemeStudioModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var previewDescriptors: [WidgetOptionDescriptor] {
        let enabled = model.orderedWidgetDescriptors.filter { model.isWidgetEnabled($0.id) }
        return enabled.isEmpty ? ThemeStudioModel.allWidgetDescriptors : enabled
    }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.widgets.rawValue) {
            previewCard
            displayCard
            builtInWidgetsCard
            StitchSettingsNote(error: model.errorText, warning: nil)
        }
        .accessibilityIdentifier("flash.settings.widgets")
        .onAppear { model.reload() }
    }

    // MARK: Live Preview

    private var previewCard: some View {
        StitchSectionCard(
            "Preview",
            footer: model.widgetsEnabled
                ? "Shown above the empty Root Search list when you open Flash."
                : "Root Search Widgets are currently off (0 px layout overhead)."
        ) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: WidgetMetrics.cardGap) {
                    ForEach(Array(previewDescriptors.enumerated()), id: \.element.id) { index, desc in
                        previewMiniCard(desc: desc, slot: index + 1)
                    }
                }
                .padding(.trailing, AiMetrics.chipFadeTrailingInset)
            }
            .mask(AiMetrics.chipTrailingFadeMask)
            .opacity(model.widgetsEnabled ? StudioMetrics.fullOpacity : StudioMetrics.mutedPreviewOpacity)
            .accessibilityIdentifier("flash.settings.widgets.preview")
        }
    }

    private func previewMiniCard(desc: WidgetOptionDescriptor, slot: Int) -> some View {
        let cardShape = RoundedRectangle(cornerRadius: WidgetMetrics.cardRadius, style: .continuous)
        let iconShape = RoundedRectangle(cornerRadius: WidgetMetrics.iconBoxRadius, style: .continuous)
        let keyShape = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return HStack(spacing: WidgetMetrics.innerGap) {
            ZStack {
                iconShape.fill(WidgetMetrics.previewIconBoxFill(widgetID: desc.id, dark: isDark))
                Image(systemName: desc.symbol)
                    .font(WidgetMetrics.previewIconFont)
                    .foregroundStyle(WidgetMetrics.previewIconColor(widgetID: desc.id, dark: isDark))
            }
            .frame(width: WidgetMetrics.iconBoxSize, height: WidgetMetrics.iconBoxSize)

            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text(desc.title)
                    .font(WidgetMetrics.previewTitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                HStack(spacing: WidgetMetrics.trailingGap) {
                    Text(previewSubtitle(for: desc.id))
                        .font(WidgetMetrics.previewSubtitleFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    if model.widgetsShowShortcuts {
                        Text("\u{2325}\u{2318}\(slot)")
                            .font(WidgetMetrics.previewShortcutFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .fixedSize()
                            .padding(.horizontal, WidgetMetrics.shortcutPadH)
                            .padding(.vertical, WidgetMetrics.shortcutPadV)
                            .background(
                                keyShape
                                    .fill(WidgetMetrics.previewShortcutFill(dark: isDark))
                                    .overlay(
                                        keyShape.strokeBorder(
                                            WidgetMetrics.previewShortcutBorder(dark: isDark),
                                            lineWidth: PageMetrics.dividerWidth))
                            )
                    }
                }
            }
        }
        .padding(.horizontal, WidgetMetrics.cardPaddingH)
        .padding(.vertical, WidgetMetrics.cardPaddingV)
        .frame(minWidth: WidgetMetrics.cardMinWidth, maxWidth: WidgetMetrics.cardMaxWidth)
        .frame(height: WidgetMetrics.cardHeight)
        .background(
            cardShape
                .fill(WidgetMetrics.previewCardFill(dark: isDark))
                .overlay(
                    cardShape.strokeBorder(
                        WidgetMetrics.previewCardBorder(dark: isDark),
                        lineWidth: PageMetrics.dividerWidth))
        )
    }

    private func previewSubtitle(for id: String) -> String {
        if let live = model.widgetCards.first(where: { $0.id == id }), !live.subtitle.isEmpty {
            return live.subtitle
        }
        switch id {
        case "next_event": return "Design Sync \u{00B7} In 12m"
        case "now_playing": return "Playing in Music"
        case "pinned_notes": return "Quick scratchpad"
        case "ai_sessions": return "Resume latest chat"
        default: return "Ready"
        }
    }

    // MARK: Display Settings

    private var displayCard: some View {
        StitchSectionCard(
            "Root Search Strip",
            footer:
                "Strictly opt-in (off by default). Press \u{2325}\u{2318}1\u{2013}9 while Root Search is empty to trigger any widget directly."
        ) {
            StitchToggleRow(
                "Show Root Search Widgets",
                subtitle: "Display Liquid Glass mini-cards above empty Root Search results",
                isOn: Binding(get: { model.widgetsEnabled }, set: { model.setWidgetsEnabled($0) }),
                identifier: "flash.settings.widgets.enabled")

            if model.widgetsEnabled {
                StitchToggleRow(
                    "Compact Single-Row Strip",
                    subtitle: "Keep cards sleek so launcher rows remain immediately visible",
                    isOn: Binding(get: { model.widgetsCompact }, set: { model.setWidgetsCompact($0) }),
                    identifier: "flash.settings.widgets.compact")

                StitchToggleRow(
                    "Show Shortcut Badges (\u{2325}\u{2318}1\u{2013}9)",
                    subtitle: "Display subtle slot keycaps on each widget card",
                    isOn: Binding(
                        get: { model.widgetsShowShortcuts },
                        set: { model.setWidgetsShowShortcuts($0) }),
                    identifier: "flash.settings.widgets.showShortcuts")
            }
        }
    }

    // MARK: Built-In Widgets

    private var builtInWidgetsCard: some View {
        StitchSectionCard(
            "Built-in Widgets",
            footer: "Toggle widgets on or off and arrange the left-to-right slot order."
        ) {
            ForEach(model.orderedWidgetDescriptors) { desc in
                let enabled = model.isWidgetEnabled(desc.id)
                let idx = model.widgetOrder.firstIndex(of: desc.id)
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    FlashSquircleIcon(
                        systemName: desc.symbol,
                        tone: WidgetMetrics.iconTone(for: desc.id),
                        size: SettingsMetrics.rowIconBox,
                        cornerRadius: SettingsMetrics.keycapRadius)
                    VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                        Text(desc.title)
                            .font(FlashTextStyle.settingsRow)
                            .foregroundStyle(FlashStyle.textPrimary)
                        Text(desc.subtitle)
                            .font(FlashTextStyle.settingsCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 0)
                    HStack(spacing: StudioMetrics.compactGap) {
                        if let idx {
                            reorderButton("chevron.up", label: "Move \(desc.title) Up", disabled: idx == 0) {
                                model.moveWidget(desc.id, up: true)
                            }
                            reorderButton(
                                "chevron.down", label: "Move \(desc.title) Down",
                                disabled: idx + 1 >= model.widgetOrder.count
                            ) {
                                model.moveWidget(desc.id, up: false)
                            }
                        }
                        StitchToggle(
                            isOn: Binding(
                                get: { enabled },
                                set: { model.toggleWidget(desc.id, enabled: $0) }),
                            isDark: isDark,
                            identifier: "flash.settings.widgets.toggle.\(desc.id)")
                    }
                }
            }
        }
    }

    private func reorderButton(_ symbol: String, label: String, disabled: Bool, action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(disabled ? FlashStyle.textTertiary : FlashStyle.textSecondary)
                .frame(width: StudioMetrics.reorderButtonSize, height: StudioMetrics.reorderButtonSize)
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(disabled)
        .accessibilityLabel(label)
    }
}

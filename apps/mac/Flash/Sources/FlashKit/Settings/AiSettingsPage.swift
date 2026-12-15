import SwiftUI

/// Settings > AI: 4-tab segmented workspace (Providers & Models, Presets & Commands,
/// Shortcuts & Behavior, Personalization) with a master Flash AI enable toggle.
struct AiSettingsPage: View {
    @Bindable var model: AiSettingsModel
    var settings: SettingsModel?

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var tabOptions: [(value: AiSettingsTab, title: String)] {
        AiSettingsTab.allCases.map { ($0, $0.title) }
    }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.ai.rawValue) {
            masterHeaderCard

            VStack(alignment: .leading, spacing: SettingsMetrics.cardGap) {
                switch model.selectedTab {
                case .providers:
                    AiSettingsProvidersTab(model: model, settings: settings, isDark: isDark)
                case .presets:
                    AiSettingsPresetsTab(model: model, settings: settings, isDark: isDark)
                case .behavior:
                    AiSettingsBehaviorTab(model: model, settings: settings, isDark: isDark)
                case .personalization:
                    AiSettingsPersonalizationTab(model: model, isDark: isDark)
                }
            }
            .opacity(model.isEnabled ? AiMetrics.visible : AiMetrics.settingsDisabledOpacity)
            .disabled(!model.isEnabled)

            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityIdentifier("flash.settings.ai")
        .onAppear { model.probeOnAppear() }
    }

    private var masterHeaderCard: some View {
        StitchGlassCard(isDark: isDark) {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                StitchSettingRow(
                    "Flash AI",
                    subtitle: "Quick AI, Selection AI, AI Chat, and Custom Presets",
                    compact: true
                ) {
                    StitchToggle(
                        isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) }),
                        isDark: isDark,
                        identifier: "flash.settings.ai.enabled"
                    )
                }
                StitchDivider(isDark: isDark)
                ScrollView(.horizontal, showsIndicators: false) {
                    StitchSegmentedControl(
                        options: tabOptions,
                        selection: $model.selectedTab,
                        isDark: isDark,
                        identifier: "flash.settings.ai.tabs"
                    )
                }
                .padding(.horizontal, SettingsMetrics.cardPadH)
                .padding(.bottom, SettingsMetrics.cardCompactPadV)
            }
        }
    }
}

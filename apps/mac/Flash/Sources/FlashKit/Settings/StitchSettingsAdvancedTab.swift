import FlashCore
import SwiftUI

/// Tab 5, Advanced (`app-settings-advanced-dark.html`): Backup/Config card + Developer/Nav/Calc card + bottom actions.
struct StitchAdvancedTab: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(spacing: SettingsMetrics.cardGap) {
                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow(
                        "Import & Export", subtitle: "Back up or move your settings, snippets, and quicklinks"
                    ) {
                        HStack(spacing: OnboardingMetrics.smallGap) {
                            StitchPillButton(
                                title: "Import\u{2026}", isDark: isDark, identifier: "flash.settings.import.file"
                            ) {
                                model.importExport.pickImportFile()
                            }
                            StitchPillButton(
                                title: "Export\u{2026}", isDark: isDark, identifier: "flash.settings.export.backup"
                            ) {
                                model.importExport.saveExport(.backup)
                            }
                            StitchPillButton(
                                title: "Restore\u{2026}", isDark: isDark, identifier: "flash.settings.restore.backup"
                            ) {
                                model.importExport.pickRestoreBackup()
                            }
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Settings File", subtitle: "Edit Flash's settings file in a text editor") {
                        StitchPillButton(title: "Open File", isDark: isDark) {
                            model.onOpenConfig?()
                        }
                    }
                }

                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow(
                        "Developer Mode", subtitle: "Load local extensions and view extra logs", compact: true
                    ) {
                        StitchToggle(
                            isOn: Binding(get: { model.isDeveloperMode }, set: { model.setDeveloperMode($0) }),
                            isDark: isDark)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Learn from Usage", subtitle: "Boost frequently opened apps and commands", compact: true
                    ) {
                        StitchToggle(
                            isOn: Binding(get: { model.isLearning }, set: { model.setLearning($0) }),
                            isDark: isDark)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Navigation Keys", subtitle: "Arrow keys plus macOS or Vim movement", compact: true
                    ) {
                        StitchSegmentedControl(
                            options: [("standard", "macOS"), ("vim", "Vim")],
                            selection: Binding(get: { model.navigationKeys }, set: { model.setNavigationKeys($0) }),
                            isDark: isDark)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Calculator History", subtitle: "Remember copied results & fetch online rates", compact: true
                    ) {
                        StitchToggle(
                            isOn: Binding(get: { model.calcHistory }, set: { model.setCalcHistory($0) }),
                            isDark: isDark,
                            identifier: "flash.calculator.history")
                    }
                }

                // Bottom Diagnostics & Danger Actions
                HStack(spacing: SettingsMetrics.cardPadV) {
                    HStack(spacing: SettingsMetrics.cardPadV) {
                        Button("Open Logs") { model.onOpenLogFolder?() }
                            .buttonStyle(StitchPlainButtonStyle())
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)

                        Rectangle()
                            .fill(FlashStyle.onboardingDivider(dark: isDark))
                            .frame(width: PageMetrics.dividerWidth, height: SettingsMetrics.cardPadV)

                        Button("Clear Calc History") { model.isAskingToClearCalcHistory = true }
                            .buttonStyle(StitchPlainButtonStyle())
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .accessibilityIdentifier("flash.calculator.clear")
                    }
                    Spacer(minLength: 0)
                    Button("Clear Learned History\u{2026}") { model.isAskingToClear = true }
                        .buttonStyle(StitchPlainButtonStyle())
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.statusDanger)
                        .accessibilityIdentifier("flash.settings.clear-history")
                }
                .padding(.horizontal, OnboardingMetrics.tinyGap)
                .padding(.top, OnboardingMetrics.tinyGap)
            }
            .frame(maxWidth: SettingsMetrics.advancedMaxWidth)
            .frame(maxWidth: .infinity)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
        .accessibilityIdentifier("flash.settings.page.advanced")
        .confirmationDialog(
            "Clear learned history?",
            isPresented: $model.isAskingToClear,
            titleVisibility: .visible
        ) {
            Button("Clear", role: .destructive) { model.clearHistory() }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            "Clear calculator history?",
            isPresented: $model.isAskingToClearCalcHistory,
            titleVisibility: .visible
        ) {
            Button("Clear", role: .destructive) { model.confirmClearCalcHistory() }
            Button("Cancel", role: .cancel) {}
        }
    }
}

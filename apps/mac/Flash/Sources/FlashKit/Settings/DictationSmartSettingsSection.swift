import SwiftUI

/// Settings > Dictation: Zero-touch Tier 1/2 Smart Recognition controls and custom
/// `heard -> replacement` rules.
struct DictationSmartSettingsSection: View {
    @Bindable var model: DictationSettingsModel
    let isDark: Bool

    var body: some View {
        VStack(spacing: SettingsMetrics.rowSpacing) {
            smartCard
            replacementsCard
        }
    }

    private var smartCard: some View {
        StitchSectionCard(
            "Smart Recognition",
            footer:
                "All smart tiers work automatically without manual setup. Spoken text and context hints are never logged."
        ) {
            StitchToggleRow(
                "Smart Tech & Phonetic Correction",
                subtitle: "Built-in 220+ developer terms, Turkish/English phonetic fixes, and N-best recovery",
                isOn: Binding(
                    get: { model.phoneticCorrection },
                    set: { model.setPhoneticCorrection($0) }),
                identifier: "flash.settings.dictation.smart.phonetic")

            StitchToggleRow(
                "Auto Context Hints",
                subtitle: "Temporarily uses active app metadata in RAM to improve technical term accuracy",
                isOn: Binding(
                    get: { model.autoContext },
                    set: { model.setAutoContext($0) }),
                identifier: "flash.settings.dictation.smart.autoContext")

            StitchToggleRow(
                "Auto-download Base model (142 MB)",
                subtitle: "Silently fetches Base (142 MB) in the background when Smart Hybrid is active",
                isOn: Binding(
                    get: { model.autoDownloadTurbo },
                    set: { model.setAutoDownloadTurbo($0) }),
                identifier: "flash.settings.dictation.smart.autoDownloadTurbo")
        }
    }

    private var replacementsCard: some View {
        StitchSectionCard(
            "Custom Replacements",
            footer: "Fixes repeated mishearings automatically (for example: \"enciniks\" \u{2192} \"Nginx\")."
        ) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Heard (enciniks)", text: $model.replacementHeardInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.dictation.replacementHeard")
                Text("\u{2192}")
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textTertiary)
                TextField("Replacement (Nginx)", text: $model.replacementTargetInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.addReplacement() }
                    .accessibilityIdentifier("flash.settings.dictation.replacementTarget")
                StitchPillButton(
                    title: "Add", isDark: isDark,
                    identifier: "flash.settings.dictation.replacementAdd"
                ) {
                    model.addReplacement()
                }
            }
            ForEach(model.replacements) { rule in
                StitchSettingRow(
                    rule.heard,
                    subtitle: "\u{2192} \(rule.replacement)",
                    compact: true
                ) {
                    StitchPillButton(title: "Remove", isDark: isDark) {
                        model.removeReplacement(rule.heard)
                    }
                }
            }
        }
    }
}

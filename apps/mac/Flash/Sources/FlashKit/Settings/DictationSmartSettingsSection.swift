import SwiftUI

/// Settings > Dictation: Zero-touch Tier 1/2/3 Smart Recognition controls and custom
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
                "All smart tiers work automatically without manual setup. Spoken text, context hints, and AI prompts are never logged."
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

            StitchSettingRow(
                "AI Cleanup",
                subtitle: cleanupSubtitle,
                compact: true
            ) {
                HStack(spacing: DictationMetrics.statusPillGap) {
                    smartStatusPill(cleanupBadgeTitle, color: cleanupBadgeColor)
                        .accessibilityIdentifier("flash.settings.dictation.smart.aiStatus")
                    Menu {
                        ForEach(DictationAICleanupMode.allCases, id: \.self) { mode in
                            Button(mode.title) {
                                model.setAICleanupMode(mode)
                            }
                        }
                    } label: {
                        StitchMenuPillLabel(title: model.aiCleanupMode.title, isDark: isDark)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .accessibilityIdentifier("flash.settings.dictation.smart.aiCleanup")
                }
            }

            StitchToggleRow(
                "Auto-Download Turbo Model in Hybrid Mode",
                subtitle: "Silently fetches Large v3 Turbo (547 MB) in the background when Smart Hybrid is active",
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

    private var cleanupSubtitle: String {
        guard let avail = model.cleanupAvailability else {
            return "Fixes misheard technical words after speaking"
        }
        switch model.aiCleanupMode {
        case .off:
            return "Only deterministic Tier 1 rules run"
        case .auto:
            return avail.onDeviceFoundationReady
                ? avail.onDeviceFoundationReason
                : avail.localAiAvailable
                    ? "Uses already-running local AI (Ollama / LM Studio / MLX)"
                    : "\(avail.onDeviceFoundationReason); falls back smoothly to Tier 1"
        case .onDevice:
            return avail.onDeviceFoundationReady || avail.localAiAvailable
                ? "Runs strictly on this Mac with zero cloud calls"
                : avail.onDeviceFoundationReason
        case .flashAI:
            return avail.flashAiAvailable
                ? "Uses your configured Flash AI quick provider"
                : "Configure a provider in Settings > AI to enable Flash AI cleanup"
        }
    }

    private var cleanupBadgeTitle: String {
        model.cleanupAvailability?.badgeText(for: model.aiCleanupMode) ?? model.aiCleanupMode.title
    }

    private var cleanupBadgeColor: Color {
        guard let avail = model.cleanupAvailability else { return FlashStyle.textSecondary }
        switch model.aiCleanupMode {
        case .off:
            return FlashStyle.textSecondary
        case .auto:
            return (avail.onDeviceFoundationReady || avail.localAiAvailable)
                ? FlashStyle.statusSuccess
                : FlashStyle.accentText
        case .onDevice:
            return (avail.onDeviceFoundationReady || avail.localAiAvailable)
                ? FlashStyle.statusSuccess
                : FlashStyle.statusWarning
        case .flashAI:
            return avail.flashAiAvailable ? FlashStyle.statusSuccess : FlashStyle.statusWarning
        }
    }

    private func smartStatusPill(_ title: String, color: Color) -> some View {
        let shape = RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
        return Text(title)
            .font(FlashTextStyle.onboardingBadge)
            .foregroundStyle(color)
            .padding(.horizontal, StudioMetrics.badgePadH)
            .padding(.vertical, StudioMetrics.badgePadV)
            .background(
                shape.fill(StudioColorCodec.statusPillFill(color))
                    .overlay(
                        shape.strokeBorder(
                            StudioColorCodec.statusPillBorder(color),
                            lineWidth: PageMetrics.dividerWidth))
            )
    }
}

import SwiftUI

/// Tab 4 of Settings > AI: User profile & custom global system prompt with debounced auto-save,
/// searchable opt-in local memories, and history cleanup controls.
struct AiSettingsPersonalizationTab: View {
    @Bindable var model: AiSettingsModel
    let isDark: Bool

    @State private var memoryFilter = ""

    private var filteredMemories: [AiMemory] {
        let needle = memoryFilter.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return model.memories }
        return model.memories.filter { $0.content.lowercased().contains(needle) }
    }

    var body: some View {
        profileAndPromptCard
        memoryCard
        historyCard
    }

    private var profileAndPromptCard: some View {
        StitchSectionCard(
            "Profile & System Prompt",
            footer: "Changes auto-save locally. Profile stays on this Mac and is appended to every prompt."
        ) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                HStack {
                    Text("About You")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Spacer(minLength: 0)
                    saveBadge(model.profileSaveState)
                }
                TextField(
                    "Name, role, preferred languages, and answer style",
                    text: $model.profile,
                    axis: .vertical
                )
                .lineLimit(AiMetrics.personalizationMinLines...AiMetrics.personalizationMaxLines)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .onChange(of: model.profile) { _, _ in model.scheduleProfileAutoSave() }
                .accessibilityIdentifier("flash.settings.ai.profile")
            }

            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                HStack {
                    Text("Custom Global System Prompt")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Spacer(minLength: 0)
                    saveBadge(model.systemPromptSaveState)
                }
                TextField(
                    "Optional instructions prepended to Quick AI and AI Chat prompts",
                    text: $model.systemPrompt,
                    axis: .vertical
                )
                .lineLimit(AiMetrics.personalizationMinLines...AiMetrics.personalizationMaxLines)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .onChange(of: model.systemPrompt) { _, _ in model.scheduleSystemPromptAutoSave() }
                .accessibilityIdentifier("flash.settings.ai.systemPrompt")
            }
        }
    }

    @ViewBuilder
    private func saveBadge(_ state: AiAutoSaveState) -> some View {
        switch state {
        case .idle:
            EmptyView()
        case .saving:
            Text("Saving\u{2026}")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textTertiary)
        case .saved:
            Text("\u{2713} Saved")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.statusSuccess)
        }
    }

    private var memoryCard: some View {
        StitchSectionCard(
            "Local Memories (\(model.memories.count) / \(AiSettingsModel.maxMemories))",
            footer: "Off by default. Memories stay on this Mac and are only included when enabled."
        ) {
            StitchToggleRow(
                "Use Memories in Prompts",
                isOn: Binding(get: { model.memoryEnabled }, set: { model.setMemoryEnabled($0) }),
                identifier: "flash.settings.ai.memoryEnabled"
            )
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Something Flash AI should remember", text: $model.memoryInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.addMemory() }
                    .accessibilityIdentifier("flash.settings.ai.memoryField")
                StitchPillButton(title: "Add", isDark: isDark, identifier: "flash.settings.ai.memoryAdd") {
                    model.addMemory()
                }
            }
            if !model.memories.isEmpty {
                TextField("Filter memories\u{2026}", text: $memoryFilter)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.ai.memoryFilter")
                ForEach(filteredMemories) { memory in
                    StitchSettingRow(memory.content, compact: true) {
                        StitchPillButton(title: "Delete", isDark: isDark) { model.deleteMemory(memory.id) }
                    }
                }
                HStack {
                    Spacer(minLength: 0)
                    StitchPillButton(
                        title: "Clear All Memories",
                        isDark: isDark,
                        identifier: "flash.settings.ai.memoryClear"
                    ) { model.clearMemories() }
                }
            }
        }
    }

    private var historyCard: some View {
        StitchSectionCard(
            "History & Privacy",
            footer: "Flash never logs prompts, replies, or file attachments."
        ) {
            StitchSettingRow(
                "Quick AI History",
                subtitle: "\(model.quickHistoryCount) saved exchange(s) on this Mac",
                compact: true
            ) {
                StitchPillButton(
                    title: "Clear Quick AI History",
                    isDark: isDark,
                    isDisabled: model.quickHistoryCount == 0,
                    identifier: "flash.settings.ai.clearHistory"
                ) { model.clearQuickHistory() }
            }
        }
    }
}

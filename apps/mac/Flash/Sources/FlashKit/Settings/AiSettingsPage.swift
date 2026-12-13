import SwiftUI

/// Settings > AI: general options, local engines and Keychain keys, AI Commands, profile and memory.
struct AiSettingsPage: View {
    @Bindable var model: AiSettingsModel

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.ai.rawValue) {
            generalCard
            cliAgentsCard
            localCard
            keysCard
            commandsCard
            commandEditorCard
            profileCard
            memoryCard
            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityIdentifier("flash.settings.ai")
        .onAppear { model.reload() }
    }

    // MARK: General

    private var providerOptions: [(value: String, label: String)] {
        (AiProviderID.cli + AiProviderID.local + AiProviderID.cloud).map { ($0, AiProviderID.displayName($0)) }
    }

    private var generalCard: some View {
        StitchSectionCard(
            "General",
            footer:
                "Use installed local agent CLIs, local HTTP engines (Ollama/LM Studio/MLX), or your own cloud API keys."
        ) {
            StitchToggleRow(
                "Flash AI", subtitle: "Quick AI, AI Chat and AI Commands",
                isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) }),
                identifier: "flash.settings.ai.enabled")
            StitchToggleRow(
                "Press Tab in Root Search to Ask AI",
                subtitle: "Off: Tab opens Clipboard History as before",
                isOn: Binding(get: { model.quickAiTab }, set: { model.setQuickAiTab($0) }),
                identifier: "flash.settings.ai.quickAiTab")
            StitchMenuPicker(
                "Default Provider", options: providerOptions,
                selection: Binding(get: { model.defaultProvider }, set: { model.setDefaultProvider($0) }),
                identifier: "flash.settings.ai.provider")
            StitchMenuPicker(
                "Default Model", subtitle: "Detect Local Models to list what your engines serve",
                options: model.modelsForDefaultProvider.map { ($0, $0) },
                selection: Binding(get: { model.defaultModel }, set: { model.setDefaultModel($0) }),
                identifier: "flash.settings.ai.model")
            StitchMenuPicker(
                "Temperature", subtitle: "Lower is focused, higher is creative",
                options: AiSettingsModel.temperatures.map { ($0, $0) },
                selection: Binding(get: { model.temperature }, set: { model.setTemperature($0) }),
                identifier: "flash.settings.ai.temperature")
            StitchMenuPicker(
                "Reasoning Effort", subtitle: "For models that think before they answer",
                options: AiSettingsModel.reasoningEfforts.map { ($0, $0.capitalized) },
                selection: Binding(get: { model.reasoningEffort }, set: { model.setReasoningEffort($0) }),
                identifier: "flash.settings.ai.reasoning")
        }
    }

    // MARK: Local Agent CLIs (Zero API Key)

    private var cliAgentsCard: some View {
        StitchSectionCard(
            "Local Agent CLIs (Zero API Key)",
            footer:
                "Runs your signed-in local CLI tools directly (argv-only, zero shell) with no API key required."
        ) {
            ForEach(model.cliProviders) { provider in
                cliAgentRow(provider)
            }
            HStack {
                if let discovery = model.discoveryText {
                    Text(discovery)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(AiMetrics.singleLine)
                }
                Spacer(minLength: 0)
                StitchPillButton(
                    title: model.isDiscovering ? "Detecting\u{2026}" : "Detect", isDark: isDark,
                    isDisabled: model.isDiscovering, identifier: "flash.settings.ai.cliDetect"
                ) { model.detectLocalModels() }
            }
        }
    }

    private func cliAgentRow(_ provider: AiProviderStatus) -> some View {
        let normalized = AiProviderID.normalized(provider.id)
        let binary = AiProviderID.binaryName(normalized) ?? normalized
        let isDefault = model.defaultProvider == normalized
        let statusColor = provider.cliInstalled ? FlashStyle.statusSuccess : FlashStyle.textTertiary
        let statusLabel: String =
            if provider.cliInstalled {
                if let version = provider.cliVersion, !version.isEmpty {
                    "Installed \u{00B7} \(version)"
                } else {
                    "Installed"
                }
            } else {
                "Not Found"
            }
        return StitchSettingRow(
            "\(AiProviderID.displayName(normalized)) (\(binary))",
            subtitle: statusLabel,
            compact: true
        ) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    Circle()
                        .fill(statusColor)
                        .frame(width: AiMetrics.statusDotSize, height: AiMetrics.statusDotSize)
                    Text(provider.cliInstalled ? "Ready" : "Missing")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(statusColor)
                }
                .padding(.horizontal, StudioMetrics.badgePadH)
                .padding(.vertical, StudioMetrics.badgePadV)
                .background(
                    RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
                        .fill(StudioColorCodec.statusPillFill(statusColor))
                        .overlay(
                            RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
                                .strokeBorder(
                                    StudioColorCodec.statusPillBorder(statusColor),
                                    lineWidth: PageMetrics.dividerWidth))
                )

                if isDefault {
                    Text("Default")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.accentText)
                        .padding(.horizontal, StudioMetrics.badgePadH)
                        .padding(.vertical, StudioMetrics.badgePadV)
                        .background(
                            RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
                                .fill(StudioColorCodec.statusPillFill(FlashStyle.accentText))
                        )
                } else {
                    StitchPillButton(
                        title: "Use as Default", isDark: isDark,
                        identifier: "flash.settings.ai.useDefault.\(normalized)"
                    ) {
                        model.useAsDefaultProvider(normalized)
                    }
                }
            }
        }
    }

    // MARK: Local engines

    private var localCard: some View {
        StitchSectionCard(
            "Local Engines", footer: model.discoveryText ?? "Flash only talks to these on this Mac."
        ) {
            localRow(AiProviderID.ollama, text: $model.ollamaURL)
            localRow(AiProviderID.lmStudio, text: $model.lmStudioURL)
            localRow(AiProviderID.mlx, text: $model.mlxURL)
            HStack {
                Spacer(minLength: 0)
                StitchPillButton(
                    title: model.isDiscovering ? "Detecting\u{2026}" : "Detect Local Models", isDark: isDark,
                    isDisabled: model.isDiscovering, identifier: "flash.settings.ai.detect"
                ) { model.detectLocalModels() }
            }
        }
    }

    private func localRow(_ provider: String, text: Binding<String>) -> some View {
        let reachable = model.reachableLocal.contains(provider)
        return StitchSettingRow(
            AiProviderID.displayName(provider), subtitle: reachable ? "Running" : nil, compact: true
        ) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("http://127.0.0.1", text: text)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.saveLocalURL(provider) }
                    .accessibilityIdentifier("flash.settings.ai.url.\(provider)")
                StitchPillButton(title: "Save", isDark: isDark) { model.saveLocalURL(provider) }
            }
        }
    }

    // MARK: Keys

    private var keysCard: some View {
        StitchSectionCard(
            "API Keys", footer: "Stored in the macOS Keychain. Flash never shows a saved key again."
        ) {
            ForEach(AiProviderID.cloud, id: \.self) { provider in
                keyRow(provider)
            }
        }
    }

    private func keyRow(_ provider: String) -> some View {
        let saved = model.hasKey(provider)
        return StitchSettingRow(
            AiProviderID.displayName(provider), subtitle: saved ? "Saved in Keychain" : "No key", compact: true
        ) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                SecureField(
                    saved ? "Replace key" : "Paste key",
                    text: Binding(get: { model.keyInputs[provider] ?? "" }, set: { model.keyInputs[provider] = $0 })
                )
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .onSubmit { model.saveKey(provider) }
                .accessibilityIdentifier("flash.settings.ai.key.\(provider)")
                StitchPillButton(
                    title: "Save", isDark: isDark, identifier: "flash.settings.ai.keySave.\(provider)"
                ) { model.saveKey(provider) }
                if saved {
                    StitchPillButton(
                        title: "Remove", isDark: isDark, identifier: "flash.settings.ai.keyRemove.\(provider)"
                    ) { model.removeKey(provider) }
                }
            }
        }
    }

    // MARK: Commands

    private var commandsCard: some View {
        StitchSectionCard("AI Commands", footer: "Run them from the launcher or AI Commands.") {
            ForEach(model.builtinCommands) { command in
                StitchSettingRow(command.title, subtitle: "Built-in", compact: true) { EmptyView() }
            }
            ForEach(model.customCommands) { command in
                StitchSettingRow(
                    command.title, subtitle: command.model.isEmpty ? "Custom" : command.model, compact: true
                ) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        StitchPillButton(title: "Edit", isDark: isDark) { model.edit(command) }
                        StitchPillButton(
                            title: "Delete", isDark: isDark, identifier: "flash.settings.ai.commandDelete.\(command.id)"
                        ) { model.deleteCommand(command.id) }
                    }
                }
            }
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Spacer(minLength: 0)
                StitchPillButton(title: "Import JSON", isDark: isDark, identifier: "flash.settings.ai.import") {
                    model.importCommands()
                }
                StitchPillButton(
                    title: "Export JSON", isDark: isDark, isDisabled: model.customCommands.isEmpty,
                    identifier: "flash.settings.ai.export"
                ) { model.exportCommands() }
            }
        }
    }

    private var commandEditorCard: some View {
        StitchSectionCard(
            model.draft.isEditing ? "Edit Command" : "New Command",
            footer: "Use {selection}, {clipboard} and {argument} in the prompt."
        ) {
            TextField("Title", text: $model.draft.title)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.settings.ai.draftTitle")
            TextField("Prompt", text: $model.draft.prompt, axis: .vertical)
                .lineLimit(AiMetrics.promptMinLines...AiMetrics.promptMaxLines)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.settings.ai.draftPrompt")
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Model (optional)", text: $model.draft.model)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                TextField("Temperature (optional)", text: $model.draft.temperature)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
            }
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Spacer(minLength: 0)
                if model.draft.isEditing || !model.draft.title.isEmpty || !model.draft.prompt.isEmpty {
                    StitchPillButton(title: "Cancel", isDark: isDark) { model.cancelDraft() }
                }
                StitchPillButton(
                    title: model.draft.isEditing ? "Save" : "Add", isDark: isDark,
                    identifier: "flash.settings.ai.draftSave"
                ) { model.saveDraft() }
            }
        }
    }

    // MARK: Profile and memory

    private var profileCard: some View {
        StitchSectionCard("Profile", footer: "Kept on this Mac and added to every prompt.") {
            TextField("About you: name, role, how you like answers", text: $model.profile, axis: .vertical)
                .lineLimit(AiMetrics.promptMinLines...AiMetrics.promptMaxLines)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.settings.ai.profile")
            TextField("Custom system prompt", text: $model.systemPrompt, axis: .vertical)
                .lineLimit(AiMetrics.promptMinLines...AiMetrics.promptMaxLines)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.settings.ai.systemPrompt")
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Spacer(minLength: 0)
                StitchPillButton(title: "Save Profile", isDark: isDark, identifier: "flash.settings.ai.profileSave") {
                    model.saveProfile()
                }
                StitchPillButton(title: "Save System Prompt", isDark: isDark) { model.saveSystemPrompt() }
            }
        }
    }

    private var memoryCard: some View {
        StitchSectionCard("Memory", footer: "Off by default. Memories never leave this Mac except inside a prompt.") {
            StitchToggleRow(
                "Use Memories in Prompts",
                isOn: Binding(get: { model.memoryEnabled }, set: { model.setMemoryEnabled($0) }),
                identifier: "flash.settings.ai.memoryEnabled")
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Something Flash AI should remember", text: $model.memoryInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.addMemory() }
                    .accessibilityIdentifier("flash.settings.ai.memoryField")
                StitchPillButton(title: "Add", isDark: isDark) { model.addMemory() }
            }
            ForEach(model.memories) { memory in
                StitchSettingRow(memory.content, compact: true) {
                    StitchPillButton(title: "Delete", isDark: isDark) { model.deleteMemory(memory.id) }
                }
            }
            if !model.memories.isEmpty {
                HStack {
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Clear All", isDark: isDark, identifier: "flash.settings.ai.memoryClear") {
                        model.clearMemories()
                    }
                }
            }
        }
    }
}

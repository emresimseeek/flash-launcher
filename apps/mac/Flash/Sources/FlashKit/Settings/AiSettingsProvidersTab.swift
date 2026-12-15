import SwiftUI

/// Tab 1 of Settings > AI: Model Routing (Chat vs Quick AI), Visual Provider Cards
/// (Cloud BYOK + Custom OpenAI-Compatible, Local HTTP Engines, Local Agent CLIs),
/// and Local-First Privacy / Sync transparency banner.
struct AiSettingsProvidersTab: View {
    @Bindable var model: AiSettingsModel
    var settings: SettingsModel?
    let isDark: Bool

    @State private var customModelInput = ""

    private var tempPresets: [(value: String, title: String)] {
        [("0.2", "Precise 0.2"), ("0.7", "Balanced 0.7"), ("1.1", "Creative 1.1")]
    }

    private var reasoningOptions: [(value: String, title: String)] {
        AiSettingsModel.reasoningEfforts.map { ($0, $0.capitalized) }
    }

    var body: some View {
        modelRoutingCard
        cloudProvidersCard
        localEnginesCard
        cliAgentsCard
        privacyBannerCard
    }

    // MARK: Model Routing

    private var modelRoutingCard: some View {
        StitchSectionCard(
            "Model Routing",
            footer:
                "Only ready, installed, or API-keyed providers appear in model pickers. Enter any custom model ID below."
        ) {
            StitchSettingRow(
                "Default Chat Model",
                subtitle: "Flagship model used in AI Chat threads",
                compact: true
            ) {
                routeMenu(
                    label: chatRouteLabel,
                    includeSameAsChat: false,
                    identifier: "flash.settings.ai.chatRoute"
                ) { provider, modelID in
                    model.setChatRoute(provider: provider, model: modelID)
                }
            }

            StitchSettingRow(
                "Fast Quick-AI Model",
                subtitle: "Used by Launcher Quick AI and Selection AI actions",
                compact: true
            ) {
                routeMenu(
                    label: quickRouteLabel,
                    includeSameAsChat: true,
                    identifier: "flash.settings.ai.quickRoute"
                ) { provider, modelID in
                    model.setQuickRoute(provider: provider, model: modelID)
                }
            }

            StitchSettingRow(
                "Custom Model ID",
                subtitle: "Apply any model ID directly to \(model.displayName(for: model.defaultProvider))",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField(model.defaultModel.isEmpty ? "model-id" : model.defaultModel, text: $customModelInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: AiMetrics.customModelFieldWidth)
                        .onSubmit { applyCustomModel() }
                        .accessibilityIdentifier("flash.settings.ai.customModelId")
                    StitchPillButton(
                        title: "Use Model",
                        isDark: isDark,
                        isDisabled: customModelInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                        identifier: "flash.settings.ai.customModelApply"
                    ) { applyCustomModel() }
                }
            }

            StitchSettingRow("Temperature", subtitle: "Lower is focused, higher is creative", compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchSegmentedControl(
                        options: tempPresets,
                        selection: Binding(get: { model.temperature }, set: { model.setTemperature($0) }),
                        isDark: isDark,
                        identifier: "flash.settings.ai.temperature"
                    )
                }
            }

            StitchSettingRow(
                "Reasoning Effort",
                subtitle: "For reasoning-capable models",
                compact: true
            ) {
                StitchSegmentedControl(
                    options: reasoningOptions,
                    selection: Binding(get: { model.reasoningEffort }, set: { model.setReasoningEffort($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.ai.reasoning"
                )
            }
        }
    }

    private func applyCustomModel() {
        let trimmed = customModelInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        model.setDefaultModel(trimmed)
        customModelInput = ""
    }

    private var chatRouteLabel: String {
        let providerLabel = model.displayName(for: model.defaultProvider)
        if model.defaultModel.isEmpty { return providerLabel }
        return "\(providerLabel) \u{00B7} \(model.defaultModel)"
    }

    private var quickRouteLabel: String {
        if model.quickProvider.isEmpty {
            return "Same as Chat"
        }
        let providerLabel = model.displayName(for: model.quickProvider)
        if model.quickModel.isEmpty { return providerLabel }
        return "\(providerLabel) \u{00B7} \(model.quickModel)"
    }

    private func routeMenu(
        label: String,
        includeSameAsChat: Bool,
        identifier: String,
        onSelect: @escaping (String, String) -> Void
    ) -> some View {
        let grouped = groupedReadyModels
        return Menu {
            if includeSameAsChat {
                Button("Same as Chat") { onSelect("", "") }
                Divider()
            }
            if grouped.isEmpty {
                Text("Configure an API key or start a local engine below")
            } else {
                ForEach(grouped, id: \.providerID) { group in
                    Section(group.providerName) {
                        ForEach(group.models, id: \.key) { item in
                            Button(item.name.isEmpty ? item.id : "\(item.name) (\(item.id))") {
                                onSelect(group.providerID, item.id)
                            }
                        }
                    }
                }
            }
        } label: {
            StitchMenuPillLabel(title: label, isDark: isDark)
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .accessibilityIdentifier(identifier)
    }

    private var groupedReadyModels: [(providerID: String, providerName: String, models: [AiModelInfo])] {
        let ready = model.readyModels
        var seen: [String] = []
        var byProvider: [String: [AiModelInfo]] = [:]
        for item in ready {
            let pid = item.providerID
            if byProvider[pid] == nil { seen.append(pid) }
            byProvider[pid, default: []].append(item)
        }
        return seen.compactMap { pid in
            guard let list = byProvider[pid], !list.isEmpty else { return nil }
            return (providerID: pid, providerName: model.displayName(for: pid), models: list)
        }
    }

    // MARK: Provider Sections

    private var cloudProvidersCard: some View {
        StitchSectionCard(
            "Cloud & Custom BYOK Providers",
            footer:
                "API keys are stored in macOS Keychain. Click any provider to enter a key, test latency, or fetch live models."
        ) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                ForEach(model.cloudProviders) { provider in
                    AiSettingsProviderCard(model: model, provider: provider, isDark: isDark)
                }
            }
        }
    }

    private var localEnginesCard: some View {
        StitchSectionCard(
            "Local Engines (100% Free & Offline)",
            footer: model.discoveryText
                ?? "Flash auto-probes loopback engines on this Mac and never sends local prompts to the web."
        ) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                HStack {
                    Text("Loopback HTTP Servers")
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer(minLength: 0)
                    StitchPillButton(
                        title: model.isDiscovering ? "Probing\u{2026}" : "Refresh All",
                        isDark: isDark,
                        isDisabled: model.isDiscovering,
                        identifier: "flash.settings.ai.detect"
                    ) { model.detectLocalModels() }
                }
                ForEach(model.localProviders) { provider in
                    AiSettingsProviderCard(model: model, provider: provider, isDark: isDark)
                }
            }
        }
    }

    private var cliAgentsCard: some View {
        StitchSectionCard(
            "Local Agent CLIs (Zero API Key)",
            footer: "Invokes your signed-in local CLI tools directly (argv-only, zero shell) without API keys."
        ) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                ForEach(model.cliProviders) { provider in
                    AiSettingsProviderCard(model: model, provider: provider, isDark: isDark)
                }
            }
        }
    }

    // MARK: Local-First & Privacy Notice

    private var privacyBannerCard: some View {
        let syncLine: String =
            if settings?.account.isSyncEnabled == true {
                "Flash Cloud Sync active: Custom AI Presets can sync encrypted; API keys stay strictly in macOS Keychain."
            } else {
                "Offline & Local-First: Custom AI Presets stay local until you enable Sync; API keys never leave macOS Keychain."
            }
        return StitchSectionCard("Local-First & Privacy") {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                HStack(spacing: AiMetrics.spaceSmall) {
                    Image(systemName: "lock.shield")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.statusSuccess)
                    Text("BYOK & Zero Proxy")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                }
                Text(
                    "Flash connects directly to your local engines or chosen BYOK providers. Prompts, replies, and API keys are never logged and never sent to Flash servers."
                )
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                Text(syncLine)
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
        }
    }
}

import SwiftUI

/// Expandable visual provider card for BYOK Cloud, Custom OpenAI-Compatible, Local HTTP Engines,
/// and Local Agent CLIs with live connection testing and model discovery.
struct AiSettingsProviderCard: View {
    @Bindable var model: AiSettingsModel
    let provider: AiProviderStatus
    let isDark: Bool
    @State private var expanded = false

    private var normID: String { AiProviderID.normalized(provider.id) }
    private var isCustom: Bool { normID == AiProviderID.customOpenAI }
    private var isTesting: Bool { model.testingProviders.contains(normID) }
    private var isFetching: Bool { model.fetchingProviders.contains(normID) }
    private var probe: ProviderTestResult? { model.testResults[normID] }
    private var providerModels: [AiModelInfo] { model.models(for: normID) }
    private var displayName: String { model.displayName(for: normID) }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.providerCardRadius, style: .continuous)
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            headerRow
            if expanded {
                StitchDivider(isDark: isDark)
                expandedBody
            }
        }
        .padding(AiMetrics.providerCardPad)
        .background(
            shape
                .fill(AiMetrics.providerCardFill(expanded: expanded, dark: isDark))
                .overlay(
                    shape.strokeBorder(
                        AiMetrics.providerCardBorder(expanded: expanded, dark: isDark),
                        lineWidth: AiMetrics.dividerWidth)
                )
        )
        .accessibilityIdentifier("flash.settings.ai.providerCard.\(normID)")
    }

    private var headerRow: some View {
        HStack(alignment: .center, spacing: SettingsMetrics.rowSpacing) {
            Button {
                withAnimation(.easeOut) { expanded.toggle() }
            } label: {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    ZStack {
                        RoundedRectangle(cornerRadius: AiMetrics.providerIconRadius, style: .continuous)
                            .fill(AiMetrics.neutralBadgeFill(dark: isDark))
                        Image(systemName: AiProviderID.symbolName(normID))
                            .font(FlashTextStyle.captionMedium)
                            .foregroundStyle(provider.isReady ? FlashStyle.accentText : FlashStyle.textSecondary)
                    }
                    .frame(width: AiMetrics.providerIconSize, height: AiMetrics.providerIconSize)

                    VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                        HStack(spacing: AiMetrics.spaceSmall) {
                            Text(displayName)
                                .font(FlashTextStyle.settingsRow)
                                .foregroundStyle(FlashStyle.textPrimary)
                            statusBadge
                        }
                        Text(subtitleText)
                            .font(FlashTextStyle.settingsCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(AiMetrics.singleLine)
                    }
                    Spacer(minLength: 0)
                }
            }
            .buttonStyle(StitchPlainButtonStyle())

            actionButtons

            Button {
                withAnimation(.easeOut) { expanded.toggle() }
            } label: {
                Image(systemName: expanded ? "chevron.up" : "chevron.down")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .padding(AiMetrics.spaceExtraSmall)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityLabel(expanded ? "Collapse \(displayName)" : "Expand \(displayName)")
        }
    }

    @ViewBuilder
    private var actionButtons: some View {
        if provider.isCli {
            if provider.cliInstalled {
                StitchPillButton(
                    title: model.defaultProvider == normID ? "Chat Default" : "Use for Chat",
                    isDark: isDark,
                    isDisabled: model.defaultProvider == normID,
                    identifier: "flash.settings.ai.useDefault.\(normID)"
                ) { model.useAsDefaultProvider(normID) }
                StitchPillButton(
                    title: "Quick AI",
                    isDark: isDark,
                    identifier: "flash.settings.ai.useQuick.\(normID)"
                ) { model.useForQuickAI(normID) }
            }
        } else {
            StitchPillButton(
                title: isTesting ? "Testing\u{2026}" : "Test",
                isDark: isDark,
                isDisabled: isTesting,
                identifier: "flash.settings.ai.test.\(normID)"
            ) {
                let urlOverride =
                    isCustom ? model.customOpenAIURL : (provider.isLocal ? model.localURL(for: normID) : nil)
                model.testProvider(normID, baseURL: urlOverride)
            }
            StitchPillButton(
                title: isFetching ? "Fetching\u{2026}" : "Fetch Models",
                isDark: isDark,
                isDisabled: isFetching,
                identifier: "flash.settings.ai.fetch.\(normID)"
            ) {
                let urlOverride =
                    isCustom ? model.customOpenAIURL : (provider.isLocal ? model.localURL(for: normID) : nil)
                model.fetchModels(normID, baseURL: urlOverride)
            }
        }
    }

    private var statusBadge: some View {
        let info = statusInfo
        return HStack(spacing: AiMetrics.spaceExtraSmall) {
            Circle()
                .fill(info.color)
                .frame(width: AiMetrics.statusDotSize, height: AiMetrics.statusDotSize)
            Text(info.label)
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(info.color)
                .lineLimit(AiMetrics.singleLine)
        }
        .padding(.horizontal, StudioMetrics.badgePadH)
        .padding(.vertical, StudioMetrics.badgePadV)
        .background(
            RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
                .fill(StudioColorCodec.statusPillFill(info.color))
                .overlay(
                    RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
                        .strokeBorder(
                            StudioColorCodec.statusPillBorder(info.color),
                            lineWidth: PageMetrics.dividerWidth)
                )
        )
    }

    private var statusInfo: (label: String, color: Color) {
        if isTesting { return ("Testing\u{2026}", FlashStyle.textSecondary) }
        if let probe {
            if probe.ok {
                let countText = probe.modelCount > 0 ? " \u{00B7} \(probe.modelCount) models" : ""
                return ("\u{2713} \(probe.latencyMs) ms\(countText)", FlashStyle.statusSuccess)
            }
            switch probe.errorKind {
            case "auth": return ("Auth Failed", FlashStyle.statusDanger)
            case "quota": return ("Quota Exceeded", FlashStyle.statusWarning)
            case "config": return ("Check Config", FlashStyle.statusWarning)
            default: return ("Unreachable", FlashStyle.statusDanger)
            }
        }
        if let errKind = provider.lastErrorKind, !provider.reachable {
            switch errKind {
            case "auth": return ("Auth Failed", FlashStyle.statusDanger)
            case "quota": return ("Quota Exceeded", FlashStyle.statusWarning)
            case "config": return ("Check Config", FlashStyle.statusWarning)
            default: return ("Unreachable", FlashStyle.statusDanger)
            }
        }
        if provider.isCli {
            if provider.cliInstalled {
                let ver = provider.cliVersion.map { " \u{00B7} \($0)" } ?? ""
                return ("Ready\(ver)", FlashStyle.statusSuccess)
            }
            return ("Not Found", FlashStyle.textTertiary)
        }
        if provider.isLocal {
            if provider.reachable {
                let countText = provider.modelCount > 0 ? " \u{00B7} \(provider.modelCount) models" : ""
                return ("Running\(countText)", FlashStyle.statusSuccess)
            }
            return ("Not Running", FlashStyle.textTertiary)
        }
        if isCustom {
            if !provider.baseUrl.isEmpty {
                let countText = provider.modelCount > 0 ? " \u{00B7} \(provider.modelCount) models" : ""
                return ("Configured\(countText)", FlashStyle.statusSuccess)
            }
            return ("Not Configured", FlashStyle.textTertiary)
        }
        if provider.hasKey {
            if let latency = provider.latencyMs, provider.reachable {
                return ("Connected \u{00B7} \(latency) ms", FlashStyle.statusSuccess)
            }
            return ("Keychain Ready", FlashStyle.statusSuccess)
        }
        return ("Not Configured", FlashStyle.textTertiary)
    }

    private var subtitleText: String {
        if let msg = probe?.message, !msg.isEmpty { return msg }
        if provider.isCli {
            let binary = AiProviderID.binaryName(normID) ?? normID
            return provider.cliInstalled
                ? "Binary: \(binary) \u{00B7} Text Streaming (No Vision or MCP Tools)"
                : "Install `\(binary)` in PATH to use without an API key"
        }
        if provider.isLocal {
            return provider.reachable
                ? "\(provider.baseUrl) \u{00B7} 100% Free & Offline"
                : "\(provider.baseUrl) \u{00B7} Start local server and click Refresh"
        }
        if isCustom {
            return provider.baseUrl.isEmpty
                ? "Groq, DeepSeek, Together, Mistral, xAI, LiteLLM, or any HTTPS OpenAI API"
                : provider.baseUrl
        }
        return provider.hasKey ? "API key stored securely in macOS Keychain" : "Paste your own API key (BYOK)"
    }

    @ViewBuilder
    private var expandedBody: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            if isCustom {
                customOpenAIFields
            } else if provider.isLocal {
                localURLField
            } else if !provider.isCli {
                apiKeyField
            }

            if !providerModels.isEmpty {
                let preview = providerModels.prefix(AiMetrics.promptMaxLines).map(\.id).joined(separator: " \u{00B7} ")
                let overflow =
                    providerModels.count > AiMetrics.promptMaxLines
                    ? " +\(providerModels.count - AiMetrics.promptMaxLines) more" : ""
                Text("Models: \(preview)\(overflow)")
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(AiMetrics.presetLines)
            }
        }
    }

    private var apiKeyField: some View {
        let saved = provider.hasKey
        return HStack(spacing: SettingsMetrics.rowSpacing) {
            SecureField(
                saved ? "Replace saved API key" : "Paste API key",
                text: Binding(
                    get: { model.keyInputs[normID] ?? "" },
                    set: { model.keyInputs[normID] = $0 })
            )
            .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
            .onSubmit { model.saveKey(normID) }
            .accessibilityIdentifier("flash.settings.ai.key.\(normID)")

            StitchPillButton(
                title: "Save", isDark: isDark, identifier: "flash.settings.ai.keySave.\(normID)"
            ) { model.saveKey(normID) }

            if saved {
                StitchPillButton(
                    title: "Remove", isDark: isDark, identifier: "flash.settings.ai.keyRemove.\(normID)"
                ) { model.removeKey(normID) }
            }
        }
    }

    private var customOpenAIFields: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Display Name (e.g. Groq)", text: $model.customOpenAIName)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.ai.customName")
                TextField("https://api.groq.com/openai/v1", text: $model.customOpenAIURL)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.saveCustomOpenAI() }
                    .accessibilityIdentifier("flash.settings.ai.customUrl")
                StitchPillButton(
                    title: "Save Endpoint", isDark: isDark, identifier: "flash.settings.ai.customSave"
                ) { model.saveCustomOpenAI() }
            }
            apiKeyField
        }
    }

    private var localURLField: some View {
        let binding: Binding<String> =
            switch normID {
            case AiProviderID.ollama: $model.ollamaURL
            case AiProviderID.lmStudio: $model.lmStudioURL
            default: $model.mlxURL
            }
        return HStack(spacing: SettingsMetrics.rowSpacing) {
            TextField("http://127.0.0.1", text: binding)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .onSubmit { model.saveLocalURL(normID) }
                .accessibilityIdentifier("flash.settings.ai.url.\(normID)")
            StitchPillButton(title: "Save URL", isDark: isDark) { model.saveLocalURL(normID) }
        }
    }
}

import FlashCore
import SwiftUI

/// Renders all declared settings of the selected external plugin across the 5 setting kinds
/// (`text`, `secret`, `number`, `toggle`, `choice`).
struct PluginSettingsForm: View {
    @Bindable var plugins: PluginsSettingsModel
    let pluginId: String
    @FocusState private var focusedKey: String?

    var body: some View {
        ForEach(plugins.settings) { setting in
            PluginSettingRow(
                plugins: plugins,
                pluginId: pluginId,
                setting: setting,
                focusedKey: $focusedKey
            )
        }
        .onAppear {
            if let target = plugins.focusedFieldKey {
                focusedKey = target
            }
        }
        .onChange(of: plugins.focusedFieldKey) { _, target in
            if let target {
                focusedKey = target
            }
        }
    }
}

private struct PluginSettingRow: View {
    @Bindable var plugins: PluginsSettingsModel
    let pluginId: String
    let setting: PluginSetting
    var focusedKey: FocusState<String?>.Binding

    @State private var draftText = ""
    @State private var secretDraft = ""

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.notesBulletGap) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Text(setting.title)
                    .font(FlashTextStyle.body)
                if setting.isRequired {
                    Text(setting.isMissing ? "Required" : "Required • Set")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(setting.isMissing ? FlashStyle.statusDanger : FlashStyle.textSecondary)
                }
            }
            control
            if !setting.description.isEmpty {
                Text(setting.description)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            if setting.isStoredInvalid {
                Text("The saved value isn't valid. Enter a new value to replace it.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
            }
            ControlNote(error: plugins.settingErrors[setting.key], warning: nil)
        }
        .onAppear { syncDraft() }
        .onChange(of: setting.value) { _, _ in syncDraft() }
    }

    @ViewBuilder
    private var control: some View {
        switch setting.kind {
        case .text:
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField(setting.placeholder, text: $draftText)
                    .focused(focusedKey, equals: setting.key)
                    .accessibilityIdentifier("flash.plugins.setting.\(setting.key)")
                    .onSubmit { commitText() }
                Button("Save") { commitText() }
                    .accessibilityIdentifier("flash.plugins.setting.\(setting.key).save")
            }
        case .secret:
            let isSecretStored = setting.isSecretProvided || plugins.storedSecretKeys.contains(setting.key)
            HStack(spacing: SettingsMetrics.rowSpacing) {
                SecureField(
                    isSecretStored ? "Stored in Keychain (enter new value to replace)" : setting.placeholder,
                    text: $secretDraft
                )
                .focused(focusedKey, equals: setting.key)
                .accessibilityIdentifier("flash.plugins.setting.\(setting.key)")
                .onSubmit { commitSecret() }
                Button("Save") { commitSecret() }
                    .disabled(secretDraft.isEmpty)
                    .accessibilityIdentifier("flash.plugins.setting.\(setting.key).save")
                if isSecretStored {
                    Button("Clear") {
                        secretDraft = ""
                        plugins.saveSecretSetting(pluginId: pluginId, key: setting.key, value: "")
                    }
                    .accessibilityIdentifier("flash.plugins.setting.\(setting.key).clear")
                }
            }
        case .number:
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField(setting.placeholder, text: $draftText)
                    .focused(focusedKey, equals: setting.key)
                    .accessibilityIdentifier("flash.plugins.setting.\(setting.key)")
                    .onSubmit { commitNumber() }
                Button("Save") { commitNumber() }
                    .accessibilityIdentifier("flash.plugins.setting.\(setting.key).save")
            }
        case .toggle:
            Toggle(
                setting.title,
                isOn: Binding(
                    get: { setting.value == "true" },
                    set: { plugins.saveToggleSetting(pluginId: pluginId, key: setting.key, isOn: $0) }
                )
            )
            .labelsHidden()
            .accessibilityIdentifier("flash.plugins.setting.\(setting.key)")
        case .choice:
            Picker(
                setting.title,
                selection: Binding(
                    get: { TomlList.decodeString(setting.value) ?? setting.choices.first ?? "" },
                    set: { plugins.saveChoiceSetting(pluginId: pluginId, key: setting.key, choice: $0) }
                )
            ) {
                ForEach(setting.choices, id: \.self) { choice in
                    Text(choice).tag(choice)
                }
            }
            .labelsHidden()
            .accessibilityIdentifier("flash.plugins.setting.\(setting.key)")
        }
    }

    private func syncDraft() {
        switch setting.kind {
        case .text:
            draftText = TomlList.decodeString(setting.value) ?? ""
        case .number:
            draftText = setting.value
        case .secret, .toggle, .choice:
            break
        }
    }

    private func commitText() {
        plugins.saveTextSetting(pluginId: pluginId, key: setting.key, text: draftText)
    }

    private func commitNumber() {
        plugins.saveNumberSetting(pluginId: pluginId, key: setting.key, text: draftText)
    }

    private func commitSecret() {
        let value = secretDraft
        guard !value.isEmpty else { return }
        secretDraft = ""
        plugins.saveSecretSetting(pluginId: pluginId, key: setting.key, value: value)
    }
}

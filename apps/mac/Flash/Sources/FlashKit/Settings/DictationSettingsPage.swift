import SwiftUI

/// Settings > Dictation: engine and models, hotkey and sound, styles, vocabulary and history.
struct DictationSettingsPage: View {
    @Bindable var model: DictationSettingsModel

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.dictation.rawValue) {
            engineCard
            if model.engine == .whisperLocal {
                whisperCard
            }
            behaviourCard
            stylesCard
            vocabularyCard
            historyCard
            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityIdentifier("flash.settings.dictation")
        .onAppear { model.reload() }
    }

    private var engineCard: some View {
        StitchSectionCard("Engine", footer: "Speech never leaves this Mac.") {
            StitchToggleRow(
                "Dictation", subtitle: "Dictate into any app or into a Flash Note",
                isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) }),
                identifier: "flash.settings.dictation.enabled")
            StitchSegmentedControl(
                options: DictationEngineKind.allCases.map { ($0, $0.title) },
                selection: Binding(get: { model.engine }, set: { model.setEngine($0) }),
                isDark: isDark)
        }
    }

    private var whisperCard: some View {
        StitchSectionCard(
            "whisper.cpp Models",
            footer: model.hasWhisperBinary
                ? "whisper-cli found; Apple silicon builds run on the GPU with Metal."
                : "whisper-cli not found: install whisper.cpp (brew install whisper-cpp)."
        ) {
            ForEach(WhisperModelSize.allCases, id: \.self) { size in
                StitchSettingRow(size.title, subtitle: subtitle(for: size), compact: true) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        if model.installedModels.contains(size) {
                            if model.whisperModel != size {
                                StitchPillButton(title: "Use", isDark: isDark) { model.setWhisperModel(size) }
                            }
                            StitchPillButton(
                                title: "Delete", isDark: isDark, identifier: "flash.settings.dictation.delete.\(size)"
                            ) { model.deleteModel(size) }
                        } else {
                            StitchPillButton(
                                title: model.downloadingModels.contains(size) ? "Downloading\u{2026}" : "Download",
                                isDark: isDark, isDisabled: model.downloadingModels.contains(size),
                                identifier: "flash.settings.dictation.download.\(size)"
                            ) { model.download(size) }
                        }
                    }
                }
            }
        }
    }

    private func subtitle(for size: WhisperModelSize) -> String {
        let state = model.installedModels.contains(size) ? "Installed" : "Not downloaded"
        return model.whisperModel == size ? "\(state) \u{00B7} In use" : state
    }

    private var behaviourCard: some View {
        StitchSectionCard("Hotkey & Sound") {
            StitchMenuPicker(
                "Hotkey Mode", subtitle: "Set the key itself under Shortcuts > Dictate",
                options: DictationTriggerMode.allCases.map { (value: $0, label: $0.title) },
                selection: Binding(get: { model.triggerMode }, set: { model.setTriggerMode($0) }),
                identifier: "flash.settings.dictation.hotkeyMode")
            StitchMenuPicker(
                "While Listening", subtitle: "Lower or mute the Mac's sound; it always comes back",
                options: DictationDuckMode.allCases.map { (value: $0, label: $0.title) },
                selection: Binding(get: { model.duckMode }, set: { model.setDuckMode($0) }),
                identifier: "flash.settings.dictation.duck")
            StitchToggleRow(
                "Keep History", subtitle: "Saved on this Mac only",
                isOn: Binding(get: { model.keepHistory }, set: { model.setKeepHistory($0) }),
                identifier: "flash.settings.dictation.keepHistory")
        }
    }

    private var stylesCard: some View {
        StitchSectionCard("Styles") {
            StitchToggleRow(
                "Auto-Styling", subtitle: "Formal in mail, casual in chat, code in editors",
                isOn: Binding(get: { model.autoStyling }, set: { model.setAutoStyling($0) }),
                identifier: "flash.settings.dictation.autoStyling")
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("com.example.App", text: $model.styleBundleInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.addStyleRule() }
                    .accessibilityIdentifier("flash.settings.dictation.styleField")
                Menu {
                    ForEach(DictationStyle.allCases, id: \.self) { style in
                        Button(style.title) { model.styleInput = style }
                    }
                } label: {
                    StitchMenuPillLabel(title: model.styleInput.title, isDark: isDark)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                StitchPillButton(title: "Add", isDark: isDark, identifier: "flash.settings.dictation.styleAdd") {
                    model.addStyleRule()
                }
            }
            ForEach(model.styleRules) { rule in
                StitchSettingRow(rule.bundleID, subtitle: rule.style.title, compact: true) {
                    StitchPillButton(title: "Remove", isDark: isDark) { model.removeStyleRule(rule.bundleID) }
                }
            }
        }
    }

    private var vocabularyCard: some View {
        StitchSectionCard("Vocabulary", footer: "\(model.defaultVocabulary.count) built-in terms are always known.") {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Add a word or name", text: $model.vocabularyInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .onSubmit { model.addTerm() }
                    .accessibilityIdentifier("flash.settings.dictation.termField")
                StitchPillButton(title: "Add", isDark: isDark, identifier: "flash.settings.dictation.termAdd") {
                    model.addTerm()
                }
            }
            ForEach(model.vocabulary, id: \.self) { term in
                StitchSettingRow(term, compact: true) {
                    StitchPillButton(title: "Remove", isDark: isDark) { model.removeTerm(term) }
                }
            }
            Text(model.defaultVocabulary.joined(separator: " \u{00B7} "))
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var historyCard: some View {
        StitchSectionCard("History") {
            if model.history.isEmpty {
                Text("No dictations yet")
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            ForEach(model.history) { item in
                StitchSettingRow(
                    item.text, subtitle: "\(item.style.capitalized) \u{00B7} \(item.createdAt.formatted())",
                    compact: true
                ) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        StitchPillButton(title: "Copy", isDark: isDark) { model.copy(item) }
                        StitchPillButton(title: "Paste", isDark: isDark) { model.paste(item) }
                        StitchPillButton(title: "Delete", isDark: isDark) { model.delete(item) }
                    }
                }
            }
            if !model.history.isEmpty {
                HStack {
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Clear All", isDark: isDark, identifier: "flash.settings.dictation.clear") {
                        model.clearHistory()
                    }
                }
            }
        }
    }
}

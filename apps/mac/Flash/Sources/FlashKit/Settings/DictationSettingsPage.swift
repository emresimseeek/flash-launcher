import SwiftUI

/// Settings > Dictation: live readiness & language picker, engine cards (Apple Speech / Apple
/// Strictly Offline / Local whisper.cpp), permissions card, models, hotkey, styles, vocabulary,
/// and history.
struct DictationSettingsPage: View {
    @Bindable var model: DictationSettingsModel

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.dictation.rawValue) {
            readinessAndLanguageCard
            engineCard
            if model.engine == .whisperLocal || model.engine == .hybridWhisper {
                whisperCard
            }
            DictationSmartSettingsSection(model: model, isDark: isDark)
            permissionsCard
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
        .onAppear {
            model.reload()
            model.refreshCapabilities()
        }
    }

    // MARK: Readiness & Language

    private var readinessAndLanguageCard: some View {
        StitchSectionCard(
            "Language & Readiness",
            footer:
                "Apple Speech uses on-device packs whenever installed and falls back automatically if a language pack is missing."
        ) {
            StitchToggleRow(
                "Enable Dictation", subtitle: "Dictate into any app or into a Flash Note",
                isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) }),
                identifier: "flash.settings.dictation.enabled")

            StitchSettingRow(
                "Dictation Language",
                subtitle: languageSubtitle,
                compact: true
            ) {
                HStack(spacing: DictationMetrics.statusPillGap) {
                    statusPill(localeBadgeTitle, color: localeBadgeColor)
                        .accessibilityIdentifier("flash.settings.dictation.localeStatus")
                    Menu {
                        ForEach(model.localeOptions) { option in
                            Button(option.label) {
                                model.setLanguage(option.id)
                            }
                        }
                    } label: {
                        StitchMenuPillLabel(title: model.selectedLanguageLabel, isDark: isDark)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .accessibilityIdentifier("flash.settings.dictation.language")
                }
            }

            if model.needsOfflinePackAttention {
                offlinePackBanner
            }

            StitchSettingRow(
                "macOS Dictation Language Packs",
                subtitle: "Manage offline Apple Speech packs in System Settings > Keyboard > Dictation",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: "Refresh", isDark: isDark, identifier: "flash.settings.dictation.refreshCapabilities"
                    ) {
                        model.refreshCapabilities()
                    }
                    StitchPillButton(
                        title: "Open Keyboard Settings\u{2026}", isDark: isDark,
                        identifier: "flash.settings.dictation.openKeyboardSettings"
                    ) {
                        model.openSystemDictationSettings()
                    }
                }
            }
        }
    }

    private var offlinePackBanner: some View {
        let shape = RoundedRectangle(cornerRadius: DictationMetrics.bannerRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            HStack(spacing: DictationMetrics.statusPillGap) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(FlashTextStyle.captionMedium)
                    .foregroundStyle(FlashStyle.statusWarning)
                Text("Offline Apple Speech pack is not installed for \(model.selectedLanguageLabel)")
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
            Text(
                "Switch to Apple Speech (automatic fallback), use Local whisper.cpp (multilingual offline), or download the macOS language pack."
            )
            .font(FlashTextStyle.settingsCaption)
            .foregroundStyle(FlashStyle.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: SettingsMetrics.rowSpacing) {
                StitchPillButton(
                    title: "Use Apple Speech", isDark: isDark,
                    identifier: "flash.settings.dictation.useAppleSpeech"
                ) {
                    model.setEngine(.appleSpeech)
                }
                StitchPillButton(
                    title: "Use Local whisper.cpp (Base)", isDark: isDark,
                    identifier: "flash.settings.dictation.useWhisperBase"
                ) {
                    model.switchToWhisperMultilingual()
                }
                StitchPillButton(title: "Keyboard Settings\u{2026}", isDark: isDark) {
                    model.openSystemDictationSettings()
                }
            }
        }
        .padding(DictationMetrics.engineCardPadH)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            shape
                .fill(FlashStyle.statusWarning.opacity(DictationMetrics.warningBannerFillOpacity))
                .overlay(
                    shape.strokeBorder(
                        FlashStyle.statusWarning.opacity(DictationMetrics.warningBannerBorderOpacity),
                        lineWidth: PageMetrics.dividerWidth))
        )
    }

    private var languageSubtitle: String {
        switch model.engine {
        case .whisperLocal:
            return model.whisperModel == .tiny
                ? "Tiny model is English-only; select Base (recommended) or Small for multilingual transcription"
                : "Passed to local whisper.cpp (\(DictationLocaleCapabilities.whisperLanguageCode(for: model.language)))"
        case .hybridWhisper:
            return model.installedModels.contains(.base)
                ? "Apple Speech live feedback + pause-refined Whisper Base (\(DictationLocaleCapabilities.whisperLanguageCode(for: model.language)))"
                : "Apple Speech live feedback now; Whisper Base refines automatically once downloaded"
        case .appleSpeech:
            return model.localeStatus == .installedOnDevice
                ? "On-device Apple Speech pack installed"
                : "On-device pack missing; Apple Speech will automatically use online fallback"
        case .appleOnDevice:
            return model.localeStatus == .installedOnDevice
                ? "On-device Apple Speech pack installed (100% offline)"
                : "Requires downloading the language pack in macOS Keyboard Settings"
        }
    }

    private var localeBadgeTitle: String {
        if model.engine == .whisperLocal {
            return "Offline"
        }
        if model.engine == .hybridWhisper {
            return model.installedModels.contains(.base) ? "Base Ready" : "Live + Auto"
        }
        return model.localeStatus.badgeTitle
    }

    private var localeBadgeColor: Color {
        if model.engine == .whisperLocal {
            return FlashStyle.statusSuccess
        }
        if model.engine == .hybridWhisper {
            return model.installedModels.contains(.base) ? FlashStyle.statusSuccess : FlashStyle.accentText
        }
        switch model.localeStatus {
        case .installedOnDevice: return FlashStyle.statusSuccess
        case .onlineOnly: return model.engine == .appleOnDevice ? FlashStyle.statusWarning : FlashStyle.accentText
        case .unsupported: return FlashStyle.statusDanger
        }
    }

    // MARK: Engine Cards

    private var engineCard: some View {
        StitchSectionCard(
            "Recognition Engine",
            footer: "Choose between Apple Speech (smart fallback), strictly offline Apple Speech, or local whisper.cpp."
        ) {
            VStack(spacing: SettingsMetrics.rowSpacing) {
                ForEach(DictationEngineKind.allCases, id: \.self) { kind in
                    engineOptionCard(kind)
                }
            }
        }
    }

    private func engineOptionCard(_ kind: DictationEngineKind) -> some View {
        let selected = model.engine == kind
        let shape = RoundedRectangle(cornerRadius: DictationMetrics.engineCardRadius, style: .continuous)
        return Button {
            model.setEngine(kind)
        } label: {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(selected ? FlashStyle.accentFill : FlashStyle.textTertiary)
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    HStack(spacing: DictationMetrics.statusPillGap) {
                        Text(kind.title)
                            .font(FlashTextStyle.settingsRow)
                            .foregroundStyle(FlashStyle.textPrimary)
                        statusPill(engineTag(for: kind), color: engineTagColor(for: kind))
                    }
                    Text(kind.subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, DictationMetrics.engineCardPadH)
            .padding(.vertical, DictationMetrics.engineCardPadV)
            .background(
                shape
                    .fill(DictationMetrics.engineCardFill(selected: selected, dark: isDark))
                    .overlay(
                        shape.strokeBorder(
                            DictationMetrics.engineCardBorder(selected: selected, dark: isDark),
                            lineWidth: PageMetrics.dividerWidth))
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.settings.dictation.engine.\(kind.rawValue)")
    }

    private func engineTag(for kind: DictationEngineKind) -> String {
        switch kind {
        case .appleSpeech: "Recommended"
        case .appleOnDevice: "Strictly Offline"
        case .hybridWhisper: "Best TR+EN Tech"
        case .whisperLocal: "Multilingual Offline"
        }
    }

    private func engineTagColor(for kind: DictationEngineKind) -> Color {
        switch kind {
        case .appleSpeech: FlashStyle.accentText
        case .appleOnDevice: FlashStyle.statusSuccess
        case .hybridWhisper: FlashStyle.statusSuccess
        case .whisperLocal: FlashStyle.statusSuccess
        }
    }

    // MARK: Local Whisper Models

    private var whisperCard: some View {
        StitchSectionCard(
            "whisper.cpp Models",
            footer: model.hasWhisperBinary
                ? (model.isWhisperBundled
                    ? "Bundled \u{00B7} Metal Ready (zero setup required)."
                    : "whisper-cli found; Apple silicon builds run on the GPU with Metal (warm loopback whisper-server used automatically).")
                : "whisper-cli not found: use a bundled Flash release or install whisper.cpp (brew install whisper-cpp)."
        ) {
            ForEach(WhisperModelSize.allCases, id: \.self) { size in
                let installed = model.installedModels.contains(size)
                let inUse = model.whisperModel == size
                let isDownloading = model.downloadingModels.contains(size)
                let progress = model.modelProgress[size]
                StitchSettingRow(size.title, subtitle: subtitle(for: size, progress: progress), compact: true) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        if size == .base {
                            statusPill("Recommended", color: FlashStyle.accentText)
                        }
                        if inUse {
                            statusPill("In Use", color: FlashStyle.accentText)
                        } else if installed {
                            statusPill("Installed", color: FlashStyle.statusSuccess)
                        }
                        if installed {
                            if !inUse {
                                StitchPillButton(title: "Use", isDark: isDark) { model.setWhisperModel(size) }
                            }
                            StitchPillButton(
                                title: "Delete", isDark: isDark, identifier: "flash.settings.dictation.delete.\(size)"
                            ) { model.deleteModel(size) }
                        } else if isDownloading {
                            StitchPillButton(
                                title: "Cancel", isDark: isDark,
                                identifier: "flash.settings.dictation.cancel.\(size)"
                            ) { model.cancelDownload(size) }
                        } else {
                            StitchPillButton(
                                title: "Download", isDark: isDark,
                                identifier: "flash.settings.dictation.download.\(size)"
                            ) { model.download(size) }
                        }
                    }
                }
            }
        }
    }

    private func subtitle(for size: WhisperModelSize, progress: Double?) -> String {
        if let progress {
            return "Downloading\u{2026} \(Int((progress * 100.0).rounded()))%"
        }
        let state = model.installedModels.contains(size) ? "Installed locally" : "Not downloaded"
        return model.whisperModel == size ? "\(state) \u{00B7} Active" : state
    }

    // MARK: Permissions

    private var permissionsCard: some View {
        StitchSectionCard(
            "Permissions",
            footer: "Flash requests permissions only when you start dictation and releases the microphone immediately."
        ) {
            StitchSettingRow(
                "Microphone",
                subtitle: model.microphoneAuthorized ? "Access granted" : "Required to capture your voice",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    statusPill(
                        model.microphoneAuthorized ? "Granted" : "Not Granted",
                        color: model.microphoneAuthorized ? FlashStyle.statusSuccess : FlashStyle.statusWarning)
                    if !model.microphoneAuthorized {
                        StitchPillButton(title: "Open Settings\u{2026}", isDark: isDark) {
                            model.openMicrophonePrivacySettings()
                        }
                    }
                }
            }
            StitchSettingRow(
                "Speech Recognition",
                subtitle: model.speechAuthorized
                    ? "Access granted for Apple Speech"
                    : "Required for Apple Speech (not needed for Local whisper.cpp)",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    statusPill(
                        model.speechAuthorized ? "Granted" : "Not Granted",
                        color: model.speechAuthorized ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
                    if !model.speechAuthorized {
                        StitchPillButton(title: "Open Settings\u{2026}", isDark: isDark) {
                            model.openSpeechPrivacySettings()
                        }
                    }
                }
            }
            StitchSettingRow(
                "Accessibility (Auto-Paste)",
                subtitle: model.accessibilityAuthorized
                    ? "Granted \u{2014} dictation types directly into the active input"
                    : "Required to auto-paste dictation into other apps (falls back to clipboard without it)",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    statusPill(
                        model.accessibilityAuthorized ? "Granted" : "Required",
                        color: model.accessibilityAuthorized ? FlashStyle.statusSuccess : FlashStyle.statusWarning)
                    if !model.accessibilityAuthorized {
                        StitchPillButton(
                            title: "Open Settings\u{2026}", isDark: isDark,
                            identifier: "flash.settings.dictation.openAccessibility"
                        ) {
                            model.openAccessibilityPrivacySettings()
                        }
                    }
                }
            }
        }
    }

    // MARK: Hotkey, Styles, Vocabulary, History

    private var behaviourCard: some View {
        StitchSectionCard("Typing, Hotkey & Sound") {
            StitchToggleRow(
                "Type live while speaking",
                subtitle:
                    "Words stream directly into the focused input without clicking done; turn off to review in the pill and paste when finished",
                isOn: Binding(get: { model.liveTyping }, set: { model.setLiveTyping($0) }),
                identifier: "flash.settings.dictation.liveTyping")
            if model.engine == .whisperLocal {
                Text(
                    "Local whisper.cpp transcribes after you stop speaking, so live typing applies to Apple Speech engines."
                )
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("flash.settings.dictation.liveTypingWhisperNote")
            }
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
                VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                    StitchSettingRow(
                        item.text, subtitle: "\(item.style.capitalized) \u{00B7} \(item.createdAt.formatted())",
                        compact: true
                    ) {
                        HStack(spacing: SettingsMetrics.rowSpacing) {
                            StitchPillButton(title: "Fix & Learn", isDark: isDark) {
                                model.beginFixAndLearn(item)
                            }
                            StitchPillButton(title: "Copy", isDark: isDark) { model.copy(item) }
                            StitchPillButton(title: "Paste", isDark: isDark) { model.paste(item) }
                            StitchPillButton(title: "Delete", isDark: isDark) { model.delete(item) }
                        }
                    }
                    if model.editingHistoryID == item.id {
                        HStack(spacing: SettingsMetrics.rowSpacing) {
                            TextField("Misheard word", text: $model.editingHistoryHeard)
                                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                            Text("\u{2192}")
                                .font(FlashTextStyle.settingsCaption)
                                .foregroundStyle(FlashStyle.textTertiary)
                            TextField("Correct term", text: $model.editingHistoryReplacement)
                                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                                .onSubmit { model.saveFixAndLearn() }
                            StitchPillButton(title: "Learn", isDark: isDark) {
                                model.saveFixAndLearn()
                            }
                            StitchPillButton(title: "Cancel", isDark: isDark) {
                                model.cancelFixAndLearn()
                            }
                        }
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

    private func statusPill(_ title: String, color: Color) -> some View {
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

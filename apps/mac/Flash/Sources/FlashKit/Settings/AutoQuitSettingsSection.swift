import SwiftUI

/// Advanced > Auto-Quit: quits apps left in the background, with a default timeout and apps that
/// are never quit.
struct AutoQuitSettingsSection: View {
    @Bindable var ergonomics: ErgonomicsSettingsModel
    let isDark: Bool

    var body: some View {
        StitchSettingsSection("Auto-Quit", isDark: isDark) {
            StitchSettingRow(
                "Quit Idle Apps", subtitle: "Ask background apps to quit after they sit unused", compact: true
            ) {
                StitchToggle(
                    isOn: Binding(get: { ergonomics.autoQuitEnabled }, set: { ergonomics.setAutoQuitEnabled($0) }),
                    isDark: isDark, identifier: "flash.settings.autoquit.enabled")
            }
            if ergonomics.autoQuitEnabled {
                StitchDivider(isDark: isDark)
                StitchMenuPicker(
                    "Idle Timeout", subtitle: "Unsaved documents still ask before closing",
                    options: timeoutOptions,
                    selection: Binding(get: { ergonomics.autoQuitMinutes }, set: { ergonomics.setAutoQuitMinutes($0) }),
                    identifier: "flash.settings.autoquit.minutes"
                )
                .stitchRowInset()
                StitchDivider(isDark: isDark)
                StitchSettingRow("Never Quit", subtitle: "Finder and the front app are always kept", compact: true) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        TextField("Bundle ID", text: $ergonomics.excludedInput)
                            .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                            .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                            .onSubmit { ergonomics.addExcludedApp() }
                            .accessibilityIdentifier("flash.settings.autoquit.excludeField")
                        StitchPillButton(title: "Add", isDark: isDark, identifier: "flash.settings.autoquit.excludeAdd")
                        {
                            ergonomics.addExcludedApp()
                        }
                    }
                }
                ForEach(ergonomics.excludedApps, id: \.self) { id in
                    StitchSettingRow(id, compact: true) {
                        StitchPillButton(
                            title: "Remove", isDark: isDark, identifier: "flash.settings.autoquit.remove.\(id)"
                        ) {
                            ergonomics.removeExcludedApp(id)
                        }
                    }
                }
            }
            StitchSettingsNote(error: ergonomics.errorText, warning: nil)
        }
    }

    /// The fixed choices, plus the current value when config.toml holds another number.
    private var timeoutOptions: [(value: Int, label: String)] {
        var minutes = ErgonomicsSettingsModel.idleChoices
        if !minutes.contains(ergonomics.autoQuitMinutes) {
            minutes.append(ergonomics.autoQuitMinutes)
            minutes.sort()
        }
        return minutes.map { (value: $0, label: "\($0) min") }
    }
}

/// Clipboard > Per-App Paste: apps that get other paste keys, or typed text, instead of ⌘V.
struct PerAppPasteSection: View {
    @Bindable var ergonomics: ErgonomicsSettingsModel
    let isDark: Bool

    var body: some View {
        StitchSettingsSection("Per-App Paste", isDark: isDark) {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text("Add App")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text("Bundle ID and how Flash pastes into it")
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("com.example.App", text: $ergonomics.pasteBundleInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .onSubmit { ergonomics.addPasteRule() }
                        .accessibilityIdentifier("flash.settings.paste.bundleField")
                    Menu {
                        ForEach(AppPasteMode.allCases, id: \.self) { mode in
                            Button(mode.title) { ergonomics.pasteModeInput = mode }
                        }
                    } label: {
                        StitchMenuPillLabel(title: ergonomics.pasteModeInput.title, isDark: isDark)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .accessibilityIdentifier("flash.settings.paste.mode")
                    StitchPillButton(title: "Add", isDark: isDark, identifier: "flash.settings.paste.add") {
                        ergonomics.addPasteRule()
                    }
                    .fixedSize()
                }
            }
            .padding(.horizontal, SettingsMetrics.cardPadH)
            .padding(.vertical, SettingsMetrics.cardCompactPadV)
            ForEach(ergonomics.pasteRules) { rule in
                StitchDivider(isDark: isDark)
                StitchSettingRow(rule.bundleID, subtitle: rule.mode.title, compact: true) {
                    StitchPillButton(
                        title: "Remove", isDark: isDark, identifier: "flash.settings.paste.remove.\(rule.bundleID)"
                    ) {
                        ergonomics.removePasteRule(rule.bundleID)
                    }
                }
            }
            StitchSettingsNote(error: ergonomics.errorText, warning: nil)
        }
    }
}

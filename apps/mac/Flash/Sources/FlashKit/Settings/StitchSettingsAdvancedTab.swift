import FlashCore
import SwiftUI

/// Advanced: behaviour, calculator, plugin development, generated passwords, network, the web
/// panel and Flash's own files, each as a titled glass card. Import & Export has its own page.
struct StitchAdvancedTab: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: SettingsMetrics.cardGap) {
                StitchSettingsSection("Behavior", isDark: isDark) {
                    StitchSettingRow(
                        "Learn from Usage", subtitle: "Boost frequently opened apps and commands", compact: true
                    ) {
                        StitchToggle(
                            isOn: Binding(get: { model.isLearning }, set: { model.setLearning($0) }),
                            isDark: isDark)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Navigation Keys", subtitle: "Arrow keys plus macOS (⌃N ⌃P) or Vim (⌃J ⌃K)", compact: true
                    ) {
                        StitchSegmentedControl(
                            options: [("standard", "macOS"), ("vim", "Vim")],
                            selection: Binding(get: { model.navigationKeys }, set: { model.setNavigationKeys($0) }),
                            isDark: isDark)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Developer Mode", subtitle: "Load local extensions and view extra logs", compact: true
                    ) {
                        StitchToggle(
                            isOn: Binding(get: { model.isDeveloperMode }, set: { model.setDeveloperMode($0) }),
                            isDark: isDark)
                    }
                    if model.isDeveloperMode {
                        StitchAdvancedDeveloperRows(model: model, isDark: isDark)
                    }
                    StitchSettingsNote(error: model.errors[.navigationKeys], warning: nil)
                }

                StitchAdvancedCalculatorSection(model: model, isDark: isDark)

                AutoQuitSettingsSection(ergonomics: model.ergonomics, isDark: isDark)

                PerAppPasteSection(ergonomics: model.ergonomics, isDark: isDark)

                StitchSettingsSection("Generated Passwords", isDark: isDark) {
                    StitchStepperRow(
                        "Length", subtitle: "Characters in each generated password",
                        valueLabel: "\(model.passwordLength)",
                        value: Binding(get: { model.passwordLength }, set: { model.setPasswordLength($0) }),
                        in: SettingsModel.minPasswordLength...SettingsModel.maxPasswordLength
                    )
                    .stitchRowInset()
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Include Symbols", subtitle: "!#$%&*+-=?@^_", compact: true) {
                        StitchToggle(
                            isOn: Binding(get: { model.passwordSymbols }, set: { model.setPasswordSymbols($0) }),
                            isDark: isDark)
                    }
                }

                StitchAdvancedNetworkSection(model: model, isDark: isDark)
                StitchAdvancedWebPanelSection(model: model, isDark: isDark)

                StitchSettingsSection("Files", isDark: isDark) {
                    StitchSettingRow(
                        "Settings File", subtitle: "Edit Flash's settings file in a text editor", compact: true
                    ) {
                        StitchPillButton(title: "Open File", isDark: isDark, identifier: "flash.settings.open-config") {
                            model.onOpenConfig?()
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Logs", subtitle: "Diagnostics to attach to a bug report", compact: true) {
                        StitchPillButton(title: "Open Folder", isDark: isDark, identifier: "flash.settings.open-logs") {
                            model.onOpenLogFolder?()
                        }
                    }
                }

                StitchSettingsSection("Open Source", isDark: isDark) {
                    StitchSettingRow(
                        "Star Flash on GitHub", subtitle: "Flash is open source; a star helps others find it",
                        compact: true
                    ) {
                        GitHubStarButton(isDark: isDark, title: "Star", identifier: "flash.settings.github-star")
                    }
                }

                HStack {
                    Spacer(minLength: 0)
                    Button("Clear Learned History\u{2026}") { model.isAskingToClear = true }
                        .buttonStyle(StitchPlainButtonStyle())
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.statusDanger)
                        .accessibilityIdentifier("flash.settings.clear-history")
                }
                .padding(.horizontal, SettingsMetrics.cardPadH)
                StitchSettingsNote(error: model.errors[.history], warning: nil)
            }
            .frame(maxWidth: SettingsMetrics.advancedMaxWidth)
            .frame(maxWidth: .infinity)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
        .accessibilityIdentifier("flash.settings.page.advanced")
        .onAppear {
            model.refreshSystemProxySummary()
            model.rates.refreshStatus()
            model.web.reload()
        }
        .confirmationDialog(
            "Clear learned history?",
            isPresented: $model.isAskingToClear,
            titleVisibility: .visible
        ) {
            Button("Clear", role: .destructive) { model.clearHistory() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Flash forgets what you opened, how often, and your recent searches. Pins, aliases and hotkeys stay.")
        }
        .confirmationDialog(
            SettingsModel.clearCalcHistoryQuestion,
            isPresented: $model.isAskingToClearCalcHistory,
            titleVisibility: .visible
        ) {
            Button("Delete All", role: .destructive) { model.confirmClearCalcHistory() }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            WebSettingsModel.clearHistoryQuestion,
            isPresented: Binding(
                get: { model.web.isAskingToClearHistory },
                set: { model.web.isAskingToClearHistory = $0 }),
            titleVisibility: .visible
        ) {
            Button("Clear Web History", role: .destructive) { model.web.confirmClearHistory() }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            WebSettingsModel.clearWebsiteDataQuestion,
            isPresented: Binding(
                get: { model.web.isAskingToClearWebsiteData },
                set: { model.web.isAskingToClearWebsiteData = $0 }),
            titleVisibility: .visible
        ) {
            Button("Clear Website Data", role: .destructive) { model.web.confirmClearWebsiteData() }
            Button("Cancel", role: .cancel) {}
        }
    }
}

/// A section label above one glass card of rows, the grouping every Settings page uses.
struct StitchSettingsSection<Content: View>: View {
    let title: String
    let isDark: Bool
    let content: Content

    init(_ title: String, isDark: Bool, @ViewBuilder content: () -> Content) {
        self.title = title
        self.isDark = isDark
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            Text(title)
                .font(FlashTextStyle.settingsSection)
                .foregroundStyle(FlashStyle.textPrimary)
                .padding(.horizontal, SettingsMetrics.cardPadH)
            StitchGlassCard(isDark: isDark) {
                content
            }
        }
    }
}

/// A control's error or warning, inset to line up with the card's rows.
struct StitchSettingsNote: View {
    let error: String?
    let warning: String?

    var body: some View {
        if error != nil || warning != nil {
            ControlNote(error: error, warning: warning)
                .padding(.horizontal, SettingsMetrics.cardPadH)
                .padding(.vertical, SettingsMetrics.cardCompactPadV)
        }
    }
}

extension View {
    /// The padding a `StitchSettingRow` gives itself, for rows built from other kit pieces.
    func stitchRowInset() -> some View {
        padding(.horizontal, SettingsMetrics.cardPadH)
            .padding(.vertical, SettingsMetrics.cardCompactPadV)
    }
}

import SwiftUI

/// Settings > Integrations: Editor Projects, Obsidian, Browsers, Shell, Terminals, Homebrew, 1Password, and Bitwarden.
struct IntegrationsPage: View {
    @Bindable var model: SettingsModel

    var body: some View {
        SettingsPageLayout(title: SettingsPage.integrations.rawValue) {
            StitchSectionCard("Apple apps") {
                Toggle("Contacts", isOn: contactsBinding)
                    .accessibilityIdentifier("flash.settings.integrations.contacts")
                Text("Search email addresses and phone numbers in Contacts.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: model.integrations.contactsError, warning: nil)

                Toggle("Reminders", isOn: remindersBinding)
                    .accessibilityIdentifier("flash.settings.integrations.reminders")
                Text("Search Reminders from Flash. macOS asks for access the first time.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: model.integrations.remindersError, warning: nil)

                Toggle("Apple Notes", isOn: appNotesBinding)
                    .accessibilityIdentifier("flash.settings.integrations.app_notes")
                Text("Search Apple Notes from Flash. macOS asks for access the first time.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: model.integrations.appNotesError, warning: nil)
            }

            StitchSectionCard("Editor Projects") {
                Toggle("Editor projects", isOn: projectsBinding)
                    .accessibilityIdentifier("flash.settings.integrations.projects")
                Text("VS Code, Cursor, Windsurf (Devin), Zed, JetBrains IDEs, Xcode")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            StitchSectionCard("Obsidian") {
                Toggle("Obsidian", isOn: obsidianBinding)
                    .accessibilityIdentifier("flash.settings.integrations.obsidian")
                Text("Daily notes need Obsidian's Daily notes plugin")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                if !model.files.isAccessGranted {
                    VStack(alignment: .leading, spacing: SettingsMetrics.notesLineSpacing) {
                        Text("Vaults in Documents, Desktop, Downloads and iCloud Drive need Full Disk Access")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                        Button("Open Files Settings") {
                            model.page = .files
                        }
                        .accessibilityIdentifier("flash.settings.integrations.filesAccess")
                    }
                }
            }

            StitchSectionCard("Browsers") {
                Toggle("Browsers", isOn: browsersBinding)
                    .accessibilityIdentifier("flash.settings.integrations.browsers")
                Text("Chrome, Chromium, Edge, Brave, Vivaldi, Arc, Firefox, Zen, and Safari (Full Disk Access)")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            StitchSectionCard("Shell") {
                Toggle("Remember shell history", isOn: shellHistoryBinding)
                    .accessibilityIdentifier("flash.settings.integrations.shell_history")
                HStack {
                    Button("Clear History") {
                        model.integrations.clearShellHistory()
                    }
                    .accessibilityIdentifier("flash.settings.integrations.clear_shell_history")
                    Spacer()
                }
                if let note = model.integrations.historyClearedNote {
                    Text(note)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                Text(
                    "Commands run through > are stored on this Mac. Secrets typed on the command line would be saved unless history is off."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            }

            StitchSectionCard("Terminals") {
                StitchMenuPicker(
                    "Preferred terminal",
                    options: TerminalChoice.macChoices.map { ($0.value, $0.label) },
                    selection: preferredTerminalBinding,
                    identifier: "flash.settings.integrations.preferred_terminal"
                )
                Text(
                    "The terminal Flash opens for Run in Terminal and Open in Terminal. When Warp is selected, Run in Terminal falls back to Terminal; Warp launch configurations are read from ~/.warp/launch_configurations/."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            }

            StitchSectionCard("Homebrew") {
                Toggle("Homebrew", isOn: homebrewEnabledBinding)
                    .accessibilityIdentifier("flash.settings.integrations.homebrew_enabled")
                Text(
                    "Search, install, and upgrade Homebrew formulae and casks from Flash. Runs brew locally on this Mac."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: model.integrations.error, warning: nil)
            }

            StitchSectionCard("1Password") {
                Toggle("1Password", isOn: onePasswordEnabledBinding)
                    .accessibilityIdentifier("flash.settings.integrations.onepassword.enabled")

                StitchMenuPicker(
                    "Clear copied secret after",
                    options: IntegrationsSettingsModel.clearAfterOptions(
                        current: model.integrations.onePasswordClearAfterSeconds
                    ).map { ($0.seconds, $0.label) },
                    selection: onePasswordClearBinding,
                    identifier: "flash.settings.integrations.onepassword.clear"
                )

                Text(
                    "Uses the 1Password CLI (`op`). Passwords and one-time codes are never stored in Flash, clipboard history, or logs."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)

                ControlNote(error: model.integrations.onePasswordError, warning: nil)
            }

            StitchSectionCard("Bitwarden") {
                Toggle("Bitwarden", isOn: bitwardenEnabledBinding)
                    .accessibilityIdentifier("flash.settings.integrations.bitwarden.enabled")

                StitchMenuPicker(
                    "Clear copied secret after",
                    options: IntegrationsSettingsModel.clearAfterOptions(
                        current: model.integrations.bitwardenClearAfterSeconds
                    ).map { ($0.seconds, $0.label) },
                    selection: bitwardenClearBinding,
                    identifier: "flash.settings.integrations.bitwarden.clear"
                )

                StitchStepperRow(
                    "Lock vault after",
                    valueLabel: "\(model.integrations.bitwardenLockAfterMinutes)m",
                    value: bitwardenLockBinding,
                    in: IntegrationsSettingsModel.lockAfterRange,
                    identifier: "flash.settings.integrations.bitwarden.lock"
                )

                Text(
                    "Uses the Bitwarden CLI (`bw`). The session stays in memory only and locks on idle, sleep, or quit."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)

                ControlNote(error: model.integrations.bitwardenError, warning: nil)
            }
        }
    }

    private var contactsBinding: Binding<Bool> {
        Binding(
            get: { model.integrations.contactsEnabled },
            set: { model.integrations.setContactsEnabled($0) }
        )
    }

    private var remindersBinding: Binding<Bool> {
        Binding(
            get: { model.integrations.remindersEnabled },
            set: { model.integrations.setRemindersEnabled($0) }
        )
    }

    private var appNotesBinding: Binding<Bool> {
        Binding(
            get: { model.integrations.appNotesEnabled },
            set: { model.integrations.setAppNotesEnabled($0) }
        )
    }

    private var projectsBinding: Binding<Bool> {
        Binding(
            get: { model.projectsEnabled },
            set: { model.setProjectsEnabled($0) }
        )
    }

    private var obsidianBinding: Binding<Bool> {
        Binding(
            get: { model.obsidianEnabled },
            set: { model.setObsidianEnabled($0) }
        )
    }

    private var browsersBinding: Binding<Bool> {
        Binding(
            get: { model.browsersEnabled },
            set: { model.setBrowsersEnabled($0) }
        )
    }

    private var shellHistoryBinding: Binding<Bool> {
        Binding(get: { model.integrations.shellHistory }, set: { model.integrations.setShellHistory($0) })
    }

    private var preferredTerminalBinding: Binding<String> {
        Binding(get: { model.integrations.preferredTerminal }, set: { model.integrations.setPreferredTerminal($0) })
    }

    private var homebrewEnabledBinding: Binding<Bool> {
        Binding(get: { model.integrations.homebrewEnabled }, set: { model.integrations.setHomebrewEnabled($0) })
    }

    private var onePasswordEnabledBinding: Binding<Bool> {
        Binding(
            get: { model.integrations.onePasswordEnabled },
            set: { model.integrations.setOnePasswordEnabled($0) }
        )
    }

    private var onePasswordClearBinding: Binding<Int> {
        Binding(
            get: { model.integrations.onePasswordClearAfterSeconds },
            set: { model.integrations.setOnePasswordClearAfterSeconds($0) }
        )
    }

    private var bitwardenEnabledBinding: Binding<Bool> {
        Binding(
            get: { model.integrations.bitwardenEnabled },
            set: { model.integrations.setBitwardenEnabled($0) }
        )
    }

    private var bitwardenClearBinding: Binding<Int> {
        Binding(
            get: { model.integrations.bitwardenClearAfterSeconds },
            set: { model.integrations.setBitwardenClearAfterSeconds($0) }
        )
    }

    private var bitwardenLockBinding: Binding<Int> {
        Binding(
            get: { model.integrations.bitwardenLockAfterMinutes },
            set: { model.integrations.setBitwardenLockAfterMinutes($0) }
        )
    }
}

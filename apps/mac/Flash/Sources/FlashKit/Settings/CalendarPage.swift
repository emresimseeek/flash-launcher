import FlashCore
import SwiftUI

/// Settings > Calendar page: master switch, connected accounts, calendar visibility, and Up Next timing.
struct CalendarPage: View {
    @Bindable var model: CalendarSettingsModel

    var body: some View {
        SettingsPageLayout(title: "Calendar") {
            StitchSectionCard(
                "Calendar",
                footer:
                    "Flash syncs calendars only when you open the launcher, My Schedule, or the Calendar window, never in the background."
            ) {
                Toggle(
                    "Enable Calendar in Flash",
                    isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) })
                )
                .accessibilityIdentifier("flash.settings.calendar.enabled")

                StitchMenuPicker(
                    "Show in Up Next",
                    options: CalendarSettingsModel.upcomingMinuteChoices.map { mins in
                        (mins, mins == 0 ? "Off" : "\(mins) minutes before")
                    },
                    selection: Binding(get: { model.upcomingMinutes }, set: { model.setUpcomingMinutes($0) }),
                    identifier: "flash.settings.calendar.upcoming-minutes"
                )

                if !model.writableCalendars.isEmpty {
                    StitchMenuPicker(
                        "New events go to",
                        options: model.writableCalendars.map { ($0.calendarID, $0.name) },
                        selection: Binding(
                            get: { model.defaultCalendarID },
                            set: { model.setDefaultCalendar(calendarID: $0) }
                        ),
                        identifier: "flash.settings.calendar.default-calendar"
                    )
                }

                HStack(spacing: SettingsMetrics.rowSpacing) {
                    Button("Open Calendar Window") {
                        model.openCalendarWindow()
                    }
                    .disabled(!model.isEnabled)
                    .accessibilityIdentifier("flash.settings.calendar.open-window")

                    Button("Refresh Now") {
                        model.refreshNow()
                    }
                    .disabled(!model.isEnabled || model.accounts.isEmpty)
                    .accessibilityIdentifier("flash.settings.calendar.refresh")
                }

                if let error = model.errorMessage {
                    Text(error)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.statusDanger)
                }
            }

            StitchSectionCard("Accounts") {
                if model.accounts.isEmpty {
                    Text("Connect Google Calendar, Outlook, or iCloud to see your schedule and join meetings.")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                } else {
                    ForEach(model.accounts) { account in
                        accountRow(account)
                    }
                }

                VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                    if !model.appleCalendarConnected {
                        HStack(spacing: SettingsMetrics.rowSpacing) {
                            Button(model.appleCalendarBusy ? "Connecting\u{2026}" : "Connect Apple Calendar") {
                                model.connectAppleCalendar()
                            }
                            .buttonStyle(StitchPrimaryButtonStyle())
                            .disabled(!model.isEnabled || model.appleCalendarBusy)
                            .accessibilityIdentifier("flash.settings.calendar.add-apple")

                            Text("Reads Google, iCloud & Exchange calendars on this Mac.")
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                    }

                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        Button("Add Google Calendar") {
                            model.addOAuthAccount(provider: .google)
                        }
                        .disabled(!model.isEnabled)
                        .accessibilityIdentifier("flash.settings.calendar.add-google")

                        Button("Add Outlook") {
                            model.addOAuthAccount(provider: .microsoft)
                        }
                        .disabled(!model.isEnabled)
                        .accessibilityIdentifier("flash.settings.calendar.add-microsoft")

                        Button("Add iCloud…") {
                            model.openIcloudSheet()
                        }
                        .disabled(!model.isEnabled)
                        .accessibilityIdentifier("flash.settings.calendar.add-icloud")
                    }
                }
            }

            ForEach(model.accounts) { account in
                let items = model.calendars(for: account.accountID)
                if !items.isEmpty {
                    StitchSectionCard(account.address.isEmpty ? account.provider.displayName : account.address) {
                        ForEach(items) { cal in
                            Toggle(
                                isOn: Binding(
                                    get: { cal.isShown },
                                    set: { model.setCalendarShown(cal, shown: $0) }
                                )
                            ) {
                                HStack(spacing: SettingsMetrics.rowSpacing) {
                                    Circle()
                                        .fill(FlashStyle.swatch(hex: cal.colorHex))
                                        .frame(width: CalendarMetrics.dotSize, height: CalendarMetrics.dotSize)
                                    Text(cal.name)
                                }
                            }
                        }
                    }
                }
            }
        }
        .sheet(
            isPresented: $model.showingIcloudSheet,
            onDismiss: { model.cancelIcloudSheet() }
        ) {
            iCloudConnectSheet
        }
        .onAppear {
            model.reload()
            model.refreshNow()
        }
    }

    private func accountRow(_ account: CalendarAccountRecord) -> some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            VStack(alignment: .leading, spacing: CalendarMetrics.spaceExtraSmall) {
                Text(account.address.isEmpty ? account.provider.displayName : account.address)
                    .font(FlashTextStyle.body)
                Text(statusDescription(for: account))
                    .font(FlashTextStyle.note)
                    .foregroundStyle(
                        account.statusLine.isEmpty ? FlashStyle.textSecondary : FlashStyle.statusDanger
                    )
            }
            Spacer(minLength: 0)
            if account.state == .needsSignIn {
                Button("Sign In") {
                    model.addOAuthAccount(provider: account.provider)
                }
            } else if account.state == .needsPassword {
                Button("Update Password") {
                    model.openIcloudSheet(prefillEmail: account.address)
                }
            }
            Button("Remove", role: .destructive) {
                model.removeAccount(account.accountID)
            }
        }
    }

    private func statusDescription(for account: CalendarAccountRecord) -> String {
        if account.accountID == AppleCalendarStore.syntheticAccountID {
            return "macOS Calendar · Connected (Google, iCloud & Exchange on this Mac)"
        }
        if !account.statusLine.isEmpty {
            return account.statusLine
        }
        switch account.state {
        case .connected: return "\(account.provider.displayName) · Connected"
        case .authorizing: return "\(account.provider.displayName) · Finish sign-in in your browser…"
        case .checking: return "\(account.provider.displayName) · Verifying credentials…"
        case .needsSignIn: return "\(account.provider.displayName) · Sign in again"
        case .needsPassword: return "\(account.provider.displayName) · App-specific password needed"
        }
    }

    private var iCloudConnectSheet: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Connect iCloud Calendar")
                .font(FlashTextStyle.sheetTitle)
            Text("Create an app-specific password at account.apple.com. Flash stores it only in your macOS Keychain.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)

            TextField("Apple Account email", text: $model.icloudEmail)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("flash.settings.calendar.icloud-email")

            SecureField("App-specific password", text: $model.icloudPassword)
                .textFieldStyle(.roundedBorder)
                .accessibilityIdentifier("flash.settings.calendar.icloud-password")

            if let err = model.icloudSheetError {
                Text(err)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
            }

            HStack {
                Spacer(minLength: 0)
                Button("Cancel") {
                    model.cancelIcloudSheet()
                }
                .keyboardShortcut(.cancelAction)
                Button("Connect") {
                    model.submitIcloudSheet()
                }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(StitchPrimaryButtonStyle())
                .accessibilityIdentifier("flash.settings.calendar.icloud-submit")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: SettingsMetrics.sheetWidth)
    }
}

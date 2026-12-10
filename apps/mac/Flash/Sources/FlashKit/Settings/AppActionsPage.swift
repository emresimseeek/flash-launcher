import SwiftUI

/// Settings > App Actions: shows Accessibility and per-app Automation consent states.
struct AppActionsPage: View {
    @Bindable var model: AppActionsSettingsModel

    var body: some View {
        SettingsPageLayout(title: SettingsPage.appActions.rawValue) {
            if model.showsAccessibilityRow {
                StitchSectionCard("Accessibility") {
                    accessibilityRow
                }
            }
            StitchSectionCard("Automation") {
                ForEach(model.rows) { row in
                    automationRow(row)
                }
                Button("Open Automation Settings…") {
                    model.openAutomationSettings()
                }
                .accessibilityIdentifier("flash.appactions.open-pane")
            }
            if !model.personalRows.isEmpty {
                StitchSectionCard("Personal Data") {
                    ForEach(model.personalRows) { row in
                        personalRow(row)
                    }
                    if model.personalRows.contains(where: { $0.id == "contacts" }) {
                        Button("Open Contacts Settings…") {
                            model.openContactsSettings()
                        }
                        .accessibilityIdentifier("flash.appactions.open-contacts-pane")
                    }
                    if model.personalRows.contains(where: { $0.id == "reminders" }) {
                        Button("Open Reminders Settings…") {
                            model.openRemindersSettings()
                        }
                        .accessibilityIdentifier("flash.appactions.open-reminders-pane")
                    }
                }
            }
            StitchSectionCard {
                Text(model.footerText)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .onAppear { model.onAppear() }
        .onDisappear { model.onDisappear() }
    }

    private var accessibilityRow: some View {
        HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                Text("Typing, pasting and windows")
                    .font(FlashTextStyle.body)
                Text("Used for snippets, paste, window management and menu search.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer()
            if model.isAccessibilityGranted {
                Text("Allowed")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.appactions.accessibility.state")
            } else {
                Button("Allow…") {
                    model.allowAccessibility()
                }
                .accessibilityIdentifier("flash.appactions.accessibility.allow")
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.appactions.accessibility")
    }

    private func automationRow(_ row: AppActionsRow) -> some View {
        HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                Text(row.target.shownName)
                    .font(FlashTextStyle.body)
                Text(row.featuresText)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                if let note = row.noteText(panes: model.panes) {
                    Text(note)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer()
            HStack(spacing: SettingsMetrics.rowSpacing) {
                if !row.stateText.isEmpty {
                    Text(row.stateText)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .accessibilityIdentifier("flash.appactions.row.\(row.id).state")
                }
                if row.showsAllowButton {
                    Button("Allow…") {
                        model.allow(targetID: row.id)
                    }
                    .accessibilityIdentifier("flash.appactions.row.\(row.id).allow")
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.appactions.row.\(row.id)")
    }

    private func personalRow(_ row: PersonalAccessRow) -> some View {
        HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                Text(row.title)
                    .font(FlashTextStyle.body)
                Text(row.featuresText)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                if let note = row.noteText(panes: model.panes) {
                    Text(note)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer()
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Text(row.stateText)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.appactions.row.\(row.id).state")
                if row.showsAllowButton {
                    Button("Allow…") {
                        model.allowPersonal(id: row.id)
                    }
                    .accessibilityIdentifier("flash.appactions.row.\(row.id).allow")
                }
                if row.showsOpenPaneButton {
                    Button("Open Settings…") {
                        model.openPersonalSettings(id: row.id)
                    }
                    .accessibilityIdentifier("flash.appactions.row.\(row.id).open-pane")
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.appactions.row.\(row.id)")
    }
}

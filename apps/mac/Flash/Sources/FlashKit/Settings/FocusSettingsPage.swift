import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Settings > Focus: the running session, the defaults, auto-pairing, and the categories.
struct FocusSettingsPage: View {
    @Bindable var model: FocusSettingsModel

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.focus.rawValue) {
            sessionCard
            defaultsCard
            pairingCard
            categoriesCard
            if let editing = model.editing {
                FocusCategoryEditor(model: model, draft: editing, isDark: isDark)
            }
            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityIdentifier("flash.settings.focus")
    }

    // MARK: Session

    private var sessionCard: some View {
        StitchSectionCard("Session") {
            if model.session.status.isRunning {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                        Text(model.session.statusTitle.isEmpty ? "Focus" : model.session.statusTitle)
                            .font(FlashTextStyle.settingsSection)
                            .foregroundStyle(FlashStyle.textPrimary)
                        Text(model.session.statusSubtitle)
                            .font(FlashTextStyle.settingsCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                    Text(model.session.countdownText)
                        .font(FlashTextStyle.keycapLarge)
                        .foregroundStyle(FlashStyle.accentText)
                        .accessibilityIdentifier("flash.settings.focus.countdown")
                }
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: model.session.status == .active ? "Pause" : "Resume", isDark: isDark,
                        identifier: "flash.settings.focus.pause"
                    ) { model.pauseOrResume() }
                    if model.session.status == .active {
                        ForEach(model.session.snoozePolicy.offeredMinutes, id: \.self) { minutes in
                            StitchPillButton(
                                title: "Snooze \(minutes)m", isDark: isDark,
                                identifier: "flash.settings.focus.snooze.\(minutes)"
                            ) { model.snooze(minutes: minutes) }
                        }
                    }
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Complete", isDark: isDark, identifier: "flash.settings.focus.complete") {
                        model.complete()
                    }
                }
            } else {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    Menu {
                        ForEach(model.categories) { category in
                            Button(category.name) { model.selectedCategoryID = category.id }
                        }
                    } label: {
                        StitchMenuPillLabel(title: selectedName, isDark: isDark)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .accessibilityIdentifier("flash.settings.focus.category")
                    Text("\(model.defaultDuration) min")
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Start Focus", isDark: isDark, identifier: "flash.settings.focus.start") {
                        model.startSession()
                    }
                }
            }
        }
    }

    private var selectedName: String {
        model.categories.first { $0.id == model.selectedCategoryID }?.name ?? "Choose Category"
    }

    // MARK: Defaults

    private var defaultsCard: some View {
        StitchSectionCard("Defaults") {
            StitchMenuPicker(
                "Session Length", options: FocusSettingsModel.durationChoices.map { (value: $0, label: "\($0) min") },
                selection: Binding(get: { model.defaultDuration }, set: { model.setDefaultDuration($0) }),
                identifier: "flash.settings.focus.duration")
            StitchMenuPicker(
                "Mode", subtitle: "Block listed apps, or allow only listed apps",
                options: FocusBlockMode.allCases.map { (value: $0, label: $0.title) },
                selection: Binding(get: { model.defaultMode }, set: { model.setDefaultMode($0) }),
                identifier: "flash.settings.focus.mode")
            StitchMenuPicker(
                "Snooze", subtitle: "Longest break a session allows",
                options: FocusSnoozePolicy.allCases.map { (value: $0, label: $0.title) },
                selection: Binding(get: { model.snoozePolicy }, set: { model.setSnoozePolicy($0) }),
                identifier: "flash.settings.focus.snoozePolicy")
            StitchToggleRow(
                "Reopen Closed Apps", subtitle: "Apps Focus quit come back when the session ends",
                isOn: Binding(get: { model.restoreApps }, set: { model.setRestoreApps($0) }),
                identifier: "flash.settings.focus.restore")
            StitchToggleRow(
                "Menu Bar Countdown", subtitle: "Show the time left next to the clock",
                isOn: Binding(get: { model.showCountdown }, set: { model.setShowCountdown($0) }),
                identifier: "flash.settings.focus.countdownToggle")
        }
    }

    private var pairingCard: some View {
        StitchSectionCard("Start Together", footer: "Only tools Focus turned on are turned off when it ends.") {
            StitchToggleRow(
                "Focus Dimmer", isOn: Binding(get: { model.pairDimmer }, set: { model.setPairDimmer($0) }),
                identifier: "flash.settings.focus.pairDimmer")
            StitchToggleRow(
                "Ambient Noise", isOn: Binding(get: { model.pairAmbient }, set: { model.setPairAmbient($0) }),
                identifier: "flash.settings.focus.pairAmbient")
            StitchToggleRow(
                "Pomodoro Countdown", isOn: Binding(get: { model.pairPomodoro }, set: { model.setPairPomodoro($0) }),
                identifier: "flash.settings.focus.pairPomodoro")
        }
    }

    // MARK: Categories

    private var categoriesCard: some View {
        StitchSectionCard("Categories") {
            ForEach(model.categories) { category in
                StitchSettingRow(
                    category.name, subtitle: "\(category.mode.title) \u{00B7} \(category.apps.count) apps",
                    compact: true
                ) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        StitchPillButton(
                            title: "Edit", isDark: isDark, identifier: "flash.settings.focus.edit.\(category.id)"
                        ) { model.edit(category) }
                        StitchPillButton(
                            title: "Delete", isDark: isDark, identifier: "flash.settings.focus.delete.\(category.id)"
                        ) { model.delete(category) }
                    }
                }
            }
            HStack(spacing: SettingsMetrics.rowSpacing) {
                StitchPillButton(title: "New Category", isDark: isDark, identifier: "flash.settings.focus.new") {
                    model.newCategory()
                }
                Spacer(minLength: 0)
                StitchPillButton(title: "Import\u{2026}", isDark: isDark, identifier: "flash.settings.focus.import") {
                    importCategories()
                }
                StitchPillButton(title: "Export\u{2026}", isDark: isDark, identifier: "flash.settings.focus.export") {
                    exportCategories()
                }
            }
        }
    }

    private func exportCategories() {
        guard let json = model.exportJSON() else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "flash-focus-categories.json"
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            try Data(json.utf8).write(to: url, options: .atomic)
            model.noticeText = "Exported \(model.categories.count) categories"
        } catch {
            model.errorText = "The categories could not be saved"
        }
    }

    private func importCategories() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url,
            let json = try? String(contentsOf: url, encoding: .utf8)
        else { return }
        model.importJSON(json)
    }
}

/// The open category: name, mode, apps (typed or picked from /Applications) and URLs.
struct FocusCategoryEditor: View {
    @Bindable var model: FocusSettingsModel
    let draft: FocusCategory
    let isDark: Bool

    var body: some View {
        StitchSectionCard(draft.id.isEmpty ? "New Category" : "Edit \(draft.name)") {
            StitchSettingRow("Name", compact: true) {
                TextField(
                    "Deep Work",
                    text: Binding(get: { model.editing?.name ?? "" }, set: { model.editing?.name = $0 })
                )
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                .accessibilityIdentifier("flash.settings.focus.editor.name")
            }
            StitchSegmentedControl(
                options: FocusBlockMode.allCases.map { ($0, $0.title) },
                selection: Binding(get: { model.editing?.mode ?? .block }, set: { model.editing?.mode = $0 }),
                isDark: isDark)
            StitchSettingRow("Apps", subtitle: "Bundle IDs, or pick an app", compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("com.example.App", text: $model.appInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                        .onSubmit { model.addApp() }
                        .accessibilityIdentifier("flash.settings.focus.editor.appField")
                    StitchPillButton(title: "Add", isDark: isDark) { model.addApp() }
                    StitchPillButton(title: "Choose\u{2026}", isDark: isDark) { pickApp() }
                }
            }
            ForEach(model.editing?.apps ?? [], id: \.self) { app in
                StitchSettingRow(app, compact: true) {
                    StitchPillButton(title: "Remove", isDark: isDark) { model.removeApp(app) }
                }
            }
            StitchSettingRow("Websites", subtitle: "Domains such as example.com", compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("example.com", text: $model.urlInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                        .onSubmit { model.addURL() }
                    StitchPillButton(title: "Add", isDark: isDark) { model.addURL() }
                }
            }
            ForEach(model.editing?.urls ?? [], id: \.self) { url in
                StitchSettingRow(url, compact: true) {
                    StitchPillButton(title: "Remove", isDark: isDark) { model.removeURL(url) }
                }
            }
            StitchToggleRow(
                "Focus Dimmer",
                isOn: Binding(get: { model.editing?.pairDimmer ?? false }, set: { model.editing?.pairDimmer = $0 }))
            StitchToggleRow(
                "Ambient Noise",
                isOn: Binding(get: { model.editing?.pairAmbient ?? false }, set: { model.editing?.pairAmbient = $0 }))
            StitchToggleRow(
                "Pomodoro Countdown",
                isOn: Binding(get: { model.editing?.pairPomodoro ?? false }, set: { model.editing?.pairPomodoro = $0 }))
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Spacer(minLength: 0)
                StitchPillButton(title: "Cancel", isDark: isDark) { model.cancelEditing() }
                StitchPillButton(title: "Save", isDark: isDark, identifier: "flash.settings.focus.editor.save") {
                    model.saveEditing()
                }
            }
        }
    }

    private func pickApp() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.application]
        panel.directoryURL = URL(fileURLWithPath: "/Applications")
        panel.allowsMultipleSelection = true
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            if let id = Bundle(url: url)?.bundleIdentifier { model.addApp(id) }
        }
    }
}

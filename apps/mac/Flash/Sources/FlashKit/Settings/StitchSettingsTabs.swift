import AppKit
import FlashCore
import SwiftUI

/// General: grouped glass cards, with Appearance (the theme picker) between the window and search groups.
struct StitchGeneralTab: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(spacing: SettingsMetrics.cardGap) {
                if model.isCoreUnavailable {
                    StitchSettingsSection("Recovery Mode", isDark: isDark) {
                        StitchSettingRow(
                            "Database Recovery",
                            subtitle: model.coreStartError ?? "Flash core could not start."
                        ) {
                            HStack(spacing: SettingsMetrics.rowSpacing) {
                                if model.isDatabaseTooNew && !model.installedReleaseChannel.isNightly {
                                    StitchInvertedButton(
                                        title: "Switch to Nightly",
                                        keycap: nil,
                                        prominent: true,
                                        identifier: "flash.settings.recovery-switch-nightly"
                                    ) {
                                        model.switchToNightlyToRecover()
                                    }
                                }
                                StitchPillButton(
                                    title: "Reveal Logs",
                                    isDark: isDark,
                                    identifier: "flash.settings.recovery-reveal-logs"
                                ) {
                                    model.onOpenLogFolder?()
                                }
                            }
                        }
                    }
                }
                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow("Flash Hotkey", subtitle: "Keyboard shortcut to open Flash anywhere") {
                        StitchRecorderPill(
                            model: model, control: .launcherShortcut, combo: model.launcherCombo,
                            identifier: "flash.settings.launcher-shortcut", isDark: isDark)
                    }
                    if loginItemSwitchShown {
                        StitchDivider(isDark: isDark)
                        StitchSettingRow("Launch at Login", subtitle: "Open Flash automatically when you log in") {
                            StitchToggle(
                                isOn: Binding(get: { model.loginState != .off }, set: { model.setLoginItem($0) }),
                                isDark: isDark,
                                identifier: "flash.settings.login-item")
                        }
                        if model.loginState == .needsApproval {
                            StitchDivider(isDark: isDark)
                            StitchSettingRow(
                                "Approval Needed",
                                subtitle: "Approve Flash in System Settings > General > Login Items",
                                compact: true
                            ) {
                                StitchPillButton(title: "Open Login Items", isDark: isDark) {
                                    model.openLoginItemSettings()
                                }
                            }
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Show On", subtitle: "Which screen Flash opens on") {
                        Menu {
                            Button("Screen with mouse") { model.setShowOn("mouse") }
                            Button("Screen with active window") { model.setShowOn("active_window") }
                            Button("Primary screen") { model.setShowOn("primary") }
                        } label: {
                            StitchMenuPillLabel(title: showOnTitle, isDark: isDark)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Keyboard Layout", subtitle: "Switch input source when Flash opens") {
                        Menu {
                            Button("Don't Change") { model.setInputSourceMacOS("") }
                            ForEach(model.availableInputSources) { source in
                                Button(source.localizedName) { model.setInputSourceMacOS(source.id) }
                            }
                        } label: {
                            StitchMenuPillLabel(title: inputSourceTitle, isDark: isDark)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .accessibilityIdentifier("flash.settings.input-source")
                    }
                    StitchDivider(isDark: isDark)
                    StitchMenuPicker(
                        "Escape Key", subtitle: "What Esc does inside a command or list",
                        options: [
                            (value: false, label: "Navigate back or close"), (value: true, label: "Close window"),
                        ],
                        selection: Binding(
                            get: { model.ergonomics.escapeCloses }, set: { model.ergonomics.setEscapeCloses($0) }),
                        identifier: "flash.settings.escape-behavior"
                    )
                    .stitchRowInset()
                }

                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow("Window Mode", subtitle: "Start with a compact search bar or the full list") {
                        StitchSegmentedControl(
                            options: [("expanded", "Default"), ("compact", "Compact")],
                            selection: Binding(get: { model.windowMode }, set: { model.setWindowMode($0) }),
                            isDark: isDark,
                            identifier: "flash.settings.window-mode")
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Window Size", subtitle: "Panel width and visible rows") {
                        Menu {
                            ForEach(FlashLauncherSize.allCases, id: \.rawValue) { size in
                                Button(size.displayName) { model.setWindowSize(size.rawValue) }
                            }
                        } label: {
                            StitchMenuPillLabel(
                                title: FlashLauncherSize.resolve(model.windowSize).displayName, isDark: isDark)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .accessibilityIdentifier("flash.settings.window-size")
                    }
                }

                Text("Appearance")
                    .font(FlashTextStyle.settingsSection)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, SettingsMetrics.cardPadH)
                    .padding(.top, SettingsMetrics.cardPadV)

                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow("Theme", subtitle: "Colours of the launcher and every Flash window") {
                        ThemePickerButton(model: model, isDark: isDark)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Accent Color", subtitle: "Switches, selection marks and links") {
                        AccentSwatchRow(model: model)
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Emoji Skin Tone", subtitle: "Default tone in the emoji picker") {
                        Menu {
                            ForEach(SkinToneOption.all) { option in
                                Button("\(option.sampleGlyph)  \(option.title)") {
                                    model.setEmojiSkinTone(option.value)
                                }
                            }
                        } label: {
                            StitchMenuPillLabel(title: skinToneTitle, isDark: isDark)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .accessibilityIdentifier("flash.settings.emoji-skin-tone")
                    }
                }

                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow("Show Suggestions", subtitle: "Recent & frequent items in the empty window") {
                        StitchToggle(
                            isOn: Binding(get: { model.showsSuggestions }, set: { model.setSuggestions($0) }),
                            isDark: isDark)
                    }
                    if model.showsSuggestions {
                        StitchDivider(isDark: isDark)
                        StitchStepperRow(
                            "Number of Suggestions", subtitle: "Rows shown before you type",
                            valueLabel: "\(model.suggestionCount)",
                            value: Binding(get: { model.suggestionCount }, set: { model.setSuggestionCount($0) }),
                            in: 1...SettingsModel.maxSuggestionCount,
                            identifier: "flash.settings.suggestion-count"
                        )
                        .stitchRowInset()
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Hidden Suggestions", subtitle: "Bring back items you removed from the empty window",
                        compact: true
                    ) {
                        StitchPillButton(
                            title: "Reset", isDark: isDark, isDisabled: !model.hasHidden,
                            identifier: "flash.settings.reset-hidden"
                        ) {
                            model.resetHidden()
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Keep Search Open", subtitle: "Remember query briefly after hiding") {
                        Menu {
                            Button("Immediately") { model.setPopToRootSeconds(0) }
                            ForEach(SettingsModel.popToRootChoices.filter { $0 > 0 }, id: \.self) { sec in
                                Button("\(sec) seconds") { model.setPopToRootSeconds(sec) }
                            }
                        } label: {
                            StitchMenuPillLabel(title: popToRootTitle, isDark: isDark)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                    }
                }

                if !model.pins.isEmpty {
                    StitchSettingsSection("Pinned", isDark: isDark) {
                        ForEach(Array(model.pins.enumerated()), id: \.element.key) { index, pin in
                            if index > 0 { StitchDivider(isDark: isDark) }
                            StitchPinnedRow(
                                pin: pin, isDark: isDark,
                                onMoveUp: { model.movePin(pin.key, up: true) },
                                onMoveDown: { model.movePin(pin.key, up: false) },
                                onRemove: { model.removePin(pin.key) })
                        }
                    }
                }

                StitchSettingsSection("Updates", isDark: isDark) {
                    StitchSettingRow(versionTitle, subtitle: updateStatusSubtitle) {
                        if case .ready(let update) = model.updateState {
                            StitchInvertedButton(
                                title: update.installButtonTitle,
                                keycap: nil,
                                prominent: true,
                                identifier: "flash.settings.update-install"
                            ) {
                                model.installReadyUpdate()
                            }
                        } else {
                            StitchPillButton(
                                title: isUpdateCheckBusy ? "Checking\u{2026}" : "Check for Updates",
                                isDark: isDark,
                                isDisabled: isUpdateCheckBusy,
                                identifier: "flash.settings.check-updates"
                            ) {
                                model.checkForUpdates()
                            }
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Update track",
                        subtitle:
                            "Choose Stable releases or Nightly pre-releases. Switching downloads and restarts Flash while keeping all permissions and settings."
                    ) {
                        StitchSegmentedControl(
                            options: [(AppReleaseChannel.stable, "Stable"), (AppReleaseChannel.nightly, "Nightly")],
                            selection: Binding(get: { model.updateTrack }, set: { model.setUpdateTrack($0) }),
                            isDark: isDark,
                            identifier: "flash.settings.update-track")
                    }
                }

                if let note = firstGeneralNote {
                    ControlNote(error: note, warning: nil)
                }
            }
            .frame(maxWidth: SettingsMetrics.generalMaxWidth)
            .frame(maxWidth: .infinity)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
        .onAppear { model.ensureInputSources() }
        .accessibilityIdentifier("flash.settings.page.general")
    }

    private var showOnTitle: String {
        switch model.showOn {
        case "active_window": "Active Window"
        case "primary": "Primary Screen"
        default: "Mouse Screen"
        }
    }

    private var skinToneTitle: String {
        let option = SkinToneOption.all.first { $0.value == model.emojiSkinTone } ?? SkinToneOption.all[0]
        return "\(option.sampleGlyph)  \(option.title)"
    }

    private var inputSourceTitle: String {
        if model.inputSourceMacOS.isEmpty { return "Don't Change" }
        return model.availableInputSources.first { $0.id == model.inputSourceMacOS }?.localizedName
            ?? "\(model.inputSourceMacOS) (not enabled)"
    }

    private var popToRootTitle: String {
        model.popToRootSeconds == 0 ? "Immediately" : "\(model.popToRootSeconds)s"
    }

    private var versionTitle: String {
        let base =
            model.installedReleaseChannel.isNightly
            ? "Flash Nightly \(model.installedVersion)"
            : "Flash \(model.installedVersion)"
        if model.installedReleaseChannel.isNightly, let commit = model.installedBuildCommit {
            return "\(base) (\(commit))"
        }
        return base
    }

    private var isUpdateCheckBusy: Bool {
        switch model.updateState {
        case .checking, .downloading, .installing: true
        case .idle, .ready, .upToDate, .failed: false
        }
    }

    private var updateStatusSubtitle: String {
        switch model.updateState {
        case .idle:
            model.updateTrack.isNightly ? "Follows Nightly pre-releases" : "Follows Stable releases"
        case .checking:
            "Checking for updates\u{2026}"
        case .downloading(let version):
            "Downloading \(version)\u{2026}"
        case .ready(let update):
            update.summaryTitle
        case .installing:
            "Installing update\u{2026}"
        case .upToDate:
            "Flash is up to date"
        case .failed(let message):
            message
        }
    }

    /// The General controls whose errors show under the cards, first one wins.
    private static let generalNoteControls: [SettingsControl] = [
        .launcherShortcut, .loginItem, .appearance, .theme, .accent, .emojiSkinTone, .windowMode, .windowSize, .showOn,
        .inputSourceMacOS, .suggestions, .hidden, .popToRoot, .pins,
    ]

    private var firstGeneralNote: String? {
        Self.generalNoteControls.lazy.compactMap { model.errors[$0] }.first
    }
}

/// A pinned suggestion with quiet reorder and remove buttons; a missing or disabled pin is dimmed.
private struct StitchPinnedRow: View {
    let pin: PinnedEntry
    let isDark: Bool
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onRemove: () -> Void

    var body: some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            Text(label)
                .font(FlashTextStyle.settingsRow)
                .foregroundStyle(pin.isMissing || pin.isDisabled ? FlashStyle.textSecondary : FlashStyle.textPrimary)
                .lineLimit(1)
            Spacer(minLength: 0)
            glyphButton("chevron.up", label: "Move Up", action: onMoveUp)
            glyphButton("chevron.down", label: "Move Down", action: onMoveDown)
            glyphButton("minus.circle", label: "Remove", action: onRemove)
        }
        .stitchRowInset()
    }

    private var label: String {
        if pin.isMissing { return "\(pin.title) (\(pin.key))" }
        if pin.isDisabled { return "\(pin.title) (disabled)" }
        return pin.title
    }

    private func glyphButton(_ symbol: String, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(width: SettingsSidebarMetrics.pinButtonSize, height: SettingsSidebarMetrics.pinButtonSize)
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityLabel(label)
    }
}

/// An extension's page in the detail pane: its header card, hotkey and alias, then its settings.
/// The extensions themselves are listed in the window's one sidebar (`SettingsSidebar`).
struct StitchExtensionsTab: View {
    @Bindable var model: SettingsModel
    let isDark: Bool
    @State private var editingModuleAliases: CommandsRow?

    private static let builtInOrder: [SettingsPage] = [
        .search, .clipboard, .snippets, .quicklinks, .files, .windowManagement,
        .timers, .calendar, .widgets, .dictation, .ai, .mcpHub, .themeStudio, .fallbacks,
        .integrations, .appActions,
    ]

    private var activeModule: SettingsPage {
        if Self.builtInOrder.contains(model.page) || model.page == .plugins {
            return model.page
        }
        return model.visiblePages.contains(.clipboard) ? .clipboard : .plugins
    }

    var body: some View {
        VStack(spacing: SettingsMetrics.cardGap) {
            if activeModule != .plugins {
                StitchGlassCard(isDark: isDark) {
                    HStack(spacing: SettingsMetrics.cardPadV) {
                        if let icon = FlashCommandIcon.forSettingsPage(activeModule) {
                            FlashCommandIconView(icon: icon, size: SettingsMetrics.moduleIconBox)
                        } else {
                            FlashSquircleIcon(
                                systemName: activeModule.symbol,
                                tone: .forSettingsPage(activeModule),
                                size: SettingsMetrics.moduleIconBox,
                                cornerRadius: SettingsMetrics.moduleIconRadius
                            )
                        }

                        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                            HStack(spacing: SettingsMetrics.rowSpacing) {
                                Text(activeModule.rawValue)
                                    .font(FlashTextStyle.onboardingCardTitle)
                                    .foregroundStyle(FlashStyle.textPrimary)
                                Text("Built-in")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                    .padding(.horizontal, SettingsMetrics.rowSpacing)
                                    .padding(.vertical, OnboardingMetrics.capsuleKeycapPadV)
                                    .background(
                                        Capsule()
                                            .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                                            .overlay(
                                                Capsule().strokeBorder(
                                                    FlashStyle.onboardingDivider(dark: isDark),
                                                    lineWidth: PageMetrics.dividerWidth)
                                            )
                                    )
                            }
                            Text(moduleDescription(for: activeModule))
                                .font(FlashTextStyle.onboardingCaption)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .lineLimit(1)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, SettingsMetrics.cardPadH)
                    .padding(.vertical, SettingsMetrics.cardPadV)
                }
            }

            if let row = primaryCommandRow(for: activeModule) {
                StitchGlassCard(isDark: isDark) {
                    HStack(spacing: 0) {
                        HStack(spacing: SettingsMetrics.rowSpacing) {
                            Text("Hotkey")
                                .font(FlashTextStyle.onboardingCaption)
                                .foregroundStyle(FlashStyle.textSecondary)
                            Spacer(minLength: 0)
                            StitchRecorderPill(
                                model: model, control: .hotkey(row.key), combo: row.hotkey,
                                identifier: "flash.settings.ext.hotkey.\(activeModule.axName)", isDark: isDark)
                        }
                        .padding(.horizontal, SettingsMetrics.cardPadH)
                        .padding(.vertical, SettingsMetrics.sidebarRowPadH)
                        .frame(maxWidth: .infinity)

                        Rectangle()
                            .fill(FlashStyle.onboardingDivider(dark: isDark))
                            .frame(width: PageMetrics.dividerWidth)

                        HStack(spacing: SettingsMetrics.rowSpacing) {
                            Text("Alias")
                                .font(FlashTextStyle.onboardingCaption)
                                .foregroundStyle(FlashStyle.textSecondary)
                            Spacer(minLength: 0)
                            Button {
                                editingModuleAliases = row
                            } label: {
                                if let alias = row.aliases.first, !alias.isEmpty {
                                    StitchKeycapBadge(text: alias, isDark: isDark)
                                } else {
                                    Text("Add")
                                        .font(FlashTextStyle.onboardingBadge)
                                        .foregroundStyle(FlashStyle.textSecondary)
                                }
                            }
                            .buttonStyle(StitchPlainButtonStyle())
                        }
                        .padding(.horizontal, SettingsMetrics.cardPadH)
                        .padding(.vertical, SettingsMetrics.sidebarRowPadH)
                        .frame(maxWidth: .infinity)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
            }

            moduleDetailView(for: activeModule)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityIdentifier("flash.settings.page.\(activeModule.axName)")
        .padding(.bottom, SettingsMetrics.cardPadV)
        .sheet(item: $editingModuleAliases) { row in
            AliasEditorSheet(model: model, key: row.key, title: row.title, onDismiss: { editingModuleAliases = nil })
        }
    }

    private func primaryCommandRow(for page: SettingsPage) -> CommandsRow? {
        let prefix = "commands:\(page.axName)."
        return model.commandRows.first(where: { $0.key.hasPrefix(prefix) })
    }

    @ViewBuilder
    private func moduleDetailView(for page: SettingsPage) -> some View {
        switch page {
        case .search: SearchPage(model: model.search)
        case .clipboard: ClipboardPage(model: model.clipboard)
        case .snippets: SnippetsPage(model: model, editor: model.snippetEditor)
        case .quicklinks: QuicklinksPage(model: model)
        case .files: FilesPage(model: model.files)
        case .windowManagement: WindowManagementPage(model: model, windows: model.windows)
        case .timers: TimersPage(model: model.timers)
        case .calendar: CalendarPage(model: model.calendar)
        case .widgets: WidgetsSettingsPage(model: model.themeStudio)
        case .dictation: DictationSettingsPage(model: model.dictationSettings)
        case .ai: AiSettingsPage(model: model.aiSettings, settings: model)
        case .mcpHub: McpSettingsPage(model: model.mcpSettings)
        case .themeStudio: ThemeStudioPage(model: model.themeStudio)
        case .fallbacks: FallbacksPage(model: model)
        case .integrations: IntegrationsPage(model: model)
        case .plugins: PluginsPage(model: model, plugins: model.plugins)
        case .appActions:
            if let appActions = model.appActions {
                AppActionsPage(model: appActions)
            }
        default: ClipboardPage(model: model.clipboard)
        }
    }

    private func moduleDescription(for page: SettingsPage) -> String {
        switch page {
        case .search: "Search ranking, web shortcuts, and search preferences"
        case .clipboard: "Private history for copied text, links, and images"
        case .snippets: "Keyword text expansion and reusable templates"
        case .quicklinks: "Instant links and custom web searches"
        case .files: "Folders Flash searches and Full Disk Access"
        case .windowManagement: "Window snapping commands, gaps, and layouts"
        case .timers: "Countdown timers, Pomodoro focus, and keep-awake"
        case .calendar: "Calendar accounts and upcoming meeting reminders"
        case .widgets: "Opt-in Liquid Glass mini-cards above empty Root Search"
        case .dictation: "Offline dictation into any app, vocabulary, and history"
        case .ai: "Providers, model routing, presets, shortcuts, and personalization"
        case .mcpHub: "Local MCP gateway, client sync, access control, and Flash AI tools"
        case .themeStudio: "Custom .flashtheme editor and live WCAG 2.1 AA contrast"
        case .fallbacks: "Web searches when nothing on your Mac matches"
        case .integrations: "Editor projects, Obsidian vaults, and browsers"
        case .plugins: "Install, configure, and review community extensions"
        case .appActions: "Control permissions for other Mac apps"
        default: "Configure built-in preferences"
        }
    }
}

/// Tab 3, Shortcuts (`app-settings-shortcuts-dark.html`): filter toolbar + Command / Alias / Hotkey table.
struct StitchShortcutsTab: View {
    private enum ScopeFilter: String {
        case all = "All"
        case global = "Global"
        case aliases = "Aliases"
    }

    @Bindable var model: SettingsModel
    let isDark: Bool
    @State private var query = ""
    @State private var editingModuleAliases: CommandsRow?
    @State private var scope: ScopeFilter = .all
    @State private var editingAliases: CommandsRow?

    private var filteredRows: [CommandsRow] {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return model.commandRows.filter { row in
            switch scope {
            case .all: break
            case .global:
                guard let hk = row.hotkey, !hk.isEmpty else { return false }
            case .aliases:
                guard !row.aliases.isEmpty else { return false }
            }
            guard !trimmed.isEmpty else { return true }
            return row.title.lowercased().contains(trimmed)
                || row.aliases.contains(where: { $0.lowercased().contains(trimmed) })
                || (row.hotkey?.lowercased().contains(trimmed) == true)
        }
    }

    var body: some View {
        VStack(spacing: SettingsMetrics.cardGap) {
            HyperKeySettingsSection(ergonomics: model.ergonomics, isDark: isDark)
            HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                StitchSearchField(
                    placeholder: "Search commands, aliases, or hotkeys\u{2026}", text: $query, isDark: isDark)

                StitchSegmentedControl(
                    options: [
                        (ScopeFilter.all, "All"), (ScopeFilter.global, "Global"), (ScopeFilter.aliases, "Aliases"),
                    ],
                    selection: $scope,
                    isDark: isDark)
            }

            StitchGlassCard(isDark: isDark) {
                VStack(spacing: 0) {
                    // Column headers
                    HStack(spacing: SettingsMetrics.cardGap) {
                        Text("Command")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Text("Alias")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(width: SettingsMetrics.shortcutAliasCol, alignment: .center)
                        Text("Hotkey")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(width: SettingsMetrics.shortcutHotkeyCol, alignment: .trailing)
                    }
                    .padding(.horizontal, SettingsMetrics.cardPadH)
                    .padding(.vertical, SettingsMetrics.rowSpacing)
                    .background(FlashStyle.settingsSubtleHeaderFill(dark: isDark))

                    StitchDivider(isDark: isDark)

                    ScrollView(.vertical, showsIndicators: false) {
                        LazyVStack(spacing: 0) {
                            if query.isEmpty && scope != .aliases {
                                ShortcutTableRow(
                                    symbol: nil,
                                    brandIcon: AppBrandIcon.image(),
                                    title: "Open Flash",
                                    aliasText: nil,
                                    errorText: model.errors[.launcherShortcut],
                                    warningText: model.warnings[.launcherShortcut],
                                    isDark: isDark,
                                    onEditAlias: nil
                                ) {
                                    StitchRecorderPill(
                                        model: model, control: .launcherShortcut, combo: model.launcherCombo,
                                        identifier: "flash.settings.launcher-shortcut", isDark: isDark)
                                }
                                StitchDivider(isDark: isDark)
                            }

                            ForEach(Array(filteredRows.enumerated()), id: \.element.id) { idx, row in
                                let control: SettingsControl = .hotkey(row.key)
                                ShortcutTableRow(
                                    symbol: row.symbol ?? "command",
                                    brandIcon: nil,
                                    title: row.title,
                                    aliasText: row.aliases.first,
                                    errorText: model.errors[control] ?? row.problem,
                                    warningText: model.warnings[control],
                                    isDark: isDark,
                                    onEditAlias: { editingAliases = row }
                                ) {
                                    StitchRecorderPill(
                                        model: model, control: control, combo: row.hotkey,
                                        identifier: "flash.settings.hotkey", isDark: isDark)
                                }
                                if idx + 1 < filteredRows.count {
                                    StitchDivider(isDark: isDark)
                                }
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: .infinity)
        }
        .frame(maxWidth: SettingsMetrics.shortcutsMaxWidth)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.vertical, SettingsMetrics.cardPadV)
        .accessibilityIdentifier("flash.settings.page.commands")
        .sheet(item: $editingAliases) { row in
            AliasEditorSheet(model: model, key: row.key, title: row.title, onDismiss: { editingAliases = nil })
        }
    }
}

private struct ShortcutTableRow<Control: View>: View {
    let symbol: String?
    let brandIcon: NSImage?
    let title: String
    let aliasText: String?
    let errorText: String?
    let warningText: String?
    let isDark: Bool
    let onEditAlias: (() -> Void)?
    @ViewBuilder let hotkeyControl: Control

    var body: some View {
        HStack(spacing: SettingsMetrics.cardGap) {
            HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                if let brandIcon {
                    Image(nsImage: brandIcon)
                        .resizable()
                        .scaledToFit()
                        .frame(width: SettingsMetrics.rowIconBox, height: SettingsMetrics.rowIconBox)
                } else {
                    ZStack {
                        let box = RoundedRectangle(cornerRadius: SettingsMetrics.keycapRadius, style: .continuous)
                        box
                            .fill(FlashStyle.onboardingIconBoxFill(dark: isDark))
                            .overlay(
                                box.strokeBorder(
                                    FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                                    lineWidth: PageMetrics.dividerWidth)
                            )
                        Image(systemName: symbol ?? "command")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textPrimary)
                    }
                    .frame(width: SettingsMetrics.rowIconBox, height: SettingsMetrics.rowIconBox)
                }

                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text(title)
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    if let errorText, !errorText.isEmpty {
                        Text(errorText)
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.statusDanger)
                            .lineLimit(1)
                    } else if let warningText, !warningText.isEmpty {
                        Text(warningText)
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.accentText)
                            .lineLimit(1)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Group {
                if let onEditAlias {
                    Button(action: onEditAlias) {
                        if let aliasText, !aliasText.isEmpty {
                            StitchKeycapBadge(text: aliasText, isDark: isDark)
                        } else {
                            Text("-")
                                .font(FlashTextStyle.keycap)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                } else {
                    Text("-")
                        .font(FlashTextStyle.keycap)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            .frame(width: SettingsMetrics.shortcutAliasCol, alignment: .center)

            hotkeyControl
                .frame(width: SettingsMetrics.shortcutHotkeyCol, alignment: .trailing)
        }
        .padding(.horizontal, SettingsMetrics.cardPadH)
        .padding(.vertical, SettingsMetrics.cardCompactPadV)
    }
}

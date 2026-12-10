import AppKit
import FlashCore
import SwiftUI

/// Tab 1, General (`app-settings-dark.html`): centered glass cards with no sidebar.
struct StitchGeneralTab: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(spacing: SettingsMetrics.cardGap) {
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

                StitchGlassCard(isDark: isDark) {
                    StitchSettingRow("Show Suggestions", subtitle: "Recent & frequent items in the empty window") {
                        StitchToggle(
                            isOn: Binding(get: { model.showsSuggestions }, set: { model.setSuggestions($0) }),
                            isDark: isDark)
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

    private var popToRootTitle: String {
        model.popToRootSeconds == 0 ? "Immediately" : "\(model.popToRootSeconds)s"
    }

    private var firstGeneralNote: String? {
        model.errors[.launcherShortcut]
            ?? model.errors[.loginItem]
            ?? model.errors[.appearance]
            ?? model.errors[.theme]
            ?? model.errors[.windowMode]
            ?? model.errors[.windowSize]
    }
}

/// Tab 2, Extensions (`app-settings-extensions-dark.html`): 248 pt master sidebar + right module inspector.
struct StitchExtensionsTab: View {
    @Bindable var model: SettingsModel
    let isDark: Bool
    @State private var query = ""
    @State private var editingModuleAliases: CommandsRow?

    private static let builtInOrder: [SettingsPage] = [
        .search, .clipboard, .snippets, .quicklinks, .files, .windowManagement,
        .timers, .calendar, .fallbacks, .integrations, .appActions,
    ]

    private var builtInPages: [SettingsPage] {
        let available = Self.builtInOrder.filter { model.visiblePages.contains($0) }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !trimmed.isEmpty else { return available }
        return available.filter { $0.rawValue.lowercased().contains(trimmed) }
    }

    private var showsPluginsEntry: Bool {
        guard model.visiblePages.contains(.plugins) else { return false }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return trimmed.isEmpty || "plugins".contains(trimmed)
    }

    private var activeModule: SettingsPage {
        if Self.builtInOrder.contains(model.page) || model.page == .plugins {
            return model.page
        }
        return model.visiblePages.contains(.clipboard) ? .clipboard : .plugins
    }

    var body: some View {
        HStack(spacing: SettingsMetrics.splitGap) {
            // Left 248pt grouped extensions list
            StitchGlassCard(isDark: isDark) {
                VStack(spacing: 0) {
                    StitchSearchField(placeholder: "Filter extensions\u{2026}", text: $query, isDark: isDark)
                        .padding(SettingsMetrics.sidebarRowPadH)
                    StitchDivider(isDark: isDark)
                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: SettingsMetrics.sidebarRowGap) {
                            if !builtInPages.isEmpty {
                                Text("BUILT-IN")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                    .padding(.horizontal, SettingsMetrics.sidebarRowPadH)
                                    .padding(.top, SettingsMetrics.sidebarPadV)
                                    .padding(.bottom, OnboardingMetrics.tinyGap)

                                ForEach(builtInPages) { page in
                                    ExtensionSidebarRow(
                                        page: page,
                                        selected: activeModule == page,
                                        isDark: isDark
                                    ) {
                                        model.page = page
                                    }
                                }
                            }
                            if showsPluginsEntry {
                                Text("PLUGINS")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                    .padding(.horizontal, SettingsMetrics.sidebarRowPadH)
                                    .padding(.top, SettingsMetrics.cardPadV)
                                    .padding(.bottom, OnboardingMetrics.tinyGap)

                                ExtensionSidebarRow(
                                    page: .plugins,
                                    selected: activeModule == .plugins,
                                    isDark: isDark
                                ) {
                                    model.page = .plugins
                                }
                            }
                        }
                        .padding(.horizontal, SettingsMetrics.sidebarPadH)
                        .padding(.bottom, SettingsMetrics.sidebarPadH)
                    }
                }
            }
            .frame(width: SettingsMetrics.sidebarWidth)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("flash.settings.sidebar")

            // Right module inspector
            VStack(spacing: SettingsMetrics.cardGap) {
                if activeModule != .plugins {
                    StitchGlassCard(isDark: isDark) {
                        HStack(spacing: SettingsMetrics.cardPadV) {
                            ZStack {
                                let iconShape = RoundedRectangle(
                                    cornerRadius: OnboardingMetrics.permIconRadius, style: .continuous)
                                iconShape
                                    .fill(FlashStyle.onboardingIconBoxFill(dark: isDark))
                                    .overlay(
                                        iconShape.strokeBorder(
                                            FlashStyle.onboardingIconBoxBorder(dark: isDark),
                                            lineWidth: PageMetrics.dividerWidth)
                                    )
                                Image(systemName: activeModule.symbol)
                                    .font(FlashTextStyle.onboardingCardTitle)
                                    .foregroundStyle(FlashStyle.textPrimary)
                            }
                            .frame(width: SettingsMetrics.moduleIconBox, height: SettingsMetrics.moduleIconBox)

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
        }
        .padding(.vertical, SettingsMetrics.cardPadV)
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
        case .fallbacks: "Web searches when nothing on your Mac matches"
        case .integrations: "Editor projects, Obsidian vaults, and browsers"
        case .plugins: "Install, configure, and review community extensions"
        case .appActions: "Control permissions for other Mac apps"
        default: "Configure built-in preferences"
        }
    }
}

private struct ExtensionSidebarRow: View {
    let page: SettingsPage
    let selected: Bool
    let isDark: Bool
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.sidebarRowRadius, style: .continuous)
        Button(action: action) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Image(systemName: page.symbol)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(selected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                    .frame(width: SettingsMetrics.cardPadH)
                Text(page.rawValue)
                    .font(selected ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Spacer(minLength: 0)
                Circle()
                    .fill(FlashStyle.onboardingGrantedColor(dark: isDark))
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
            }
            .padding(.horizontal, SettingsMetrics.sidebarRowPadH)
            .padding(.vertical, SettingsMetrics.sidebarRowPadV)
            .background(
                shape
                    .fill(selected ? FlashStyle.onboardingCardFill(dark: isDark, selected: true) : FlashStyle.clear)
                    .overlay(
                        shape.strokeBorder(
                            selected ? FlashStyle.onboardingCapsuleBorder(dark: isDark) : FlashStyle.clear,
                            lineWidth: PageMetrics.dividerWidth)
                    )
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.settings.sidebar.\(page.axName)")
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
                        Text("COMMAND")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        Text("ALIAS")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(width: SettingsMetrics.shortcutAliasCol, alignment: .center)
                        Text("HOTKEY")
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
                                    HStack(spacing: OnboardingMetrics.tinyGap) {
                                        if let hk = row.hotkey, !hk.isEmpty, model.recordingTarget != control {
                                            Button {
                                                model.clearHotkey(for: row.key)
                                            } label: {
                                                Image(systemName: "xmark.circle.fill")
                                                    .font(FlashTextStyle.onboardingBadge)
                                                    .foregroundStyle(FlashStyle.textSecondary)
                                            }
                                            .buttonStyle(StitchPlainButtonStyle())
                                            .accessibilityLabel("Clear shortcut for \(row.title)")
                                        }
                                        StitchRecorderPill(
                                            model: model, control: control, combo: row.hotkey,
                                            identifier: "flash.settings.hotkey", isDark: isDark)
                                    }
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
                        .font(FlashTextStyle.onboardingCardTitle)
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

/// Tab 4, Account (`app-settings-account-dark.html`): Profile card + Cloud Sync & Devices 2-column grid.
struct StitchAccountTab: View {
    @Bindable var model: AccountModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(spacing: SettingsMetrics.cardGap) {
                StitchGlassCard(isDark: isDark) {
                    accountHeaderCard
                }

                HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
                    StitchGlassCard(isDark: isDark) {
                        cloudSyncCard
                    }
                    .frame(maxWidth: .infinity)

                    StitchGlassCard(isDark: isDark) {
                        devicesCard
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            .frame(maxWidth: SettingsMetrics.accountMaxWidth)
            .frame(maxWidth: .infinity)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
        .onAppear { model.onAppear() }
        .accessibilityIdentifier("flash.settings.page.account")
    }

    @ViewBuilder private var accountHeaderCard: some View {
        HStack(spacing: SettingsMetrics.cardPadV) {
            ZStack {
                Circle()
                    .fill(FlashStyle.onboardingIconBoxFill(dark: isDark))
                    .overlay(
                        Circle().strokeBorder(
                            FlashStyle.onboardingIconBoxBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
                Image(systemName: "person.fill")
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
            .frame(width: SettingsMetrics.avatarSize, height: SettingsMetrics.avatarSize)

            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                switch model.record.state {
                case .signedIn:
                    Text(model.record.email.isEmpty ? "Flash Account" : model.record.email)
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .accessibilityIdentifier("flash.account.email")
                    Text(model.twoFactorText)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                case .awaitingApproval:
                    Text("Approve in browser: \(model.record.userCode)")
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .accessibilityIdentifier("flash.account.userCode")
                    Text("Check \(model.displayVerificationHost) and confirm this code.")
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                case .starting:
                    Text("Getting sign-in code\u{2026}")
                        .font(FlashTextStyle.onboardingCardTitle)
                case .signingOut:
                    Text("Signing out\u{2026}")
                        .font(FlashTextStyle.onboardingCardTitle)
                case .signedOut:
                    Text("Flash Account")
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                    if model.isServerConfigured {
                        Text("Sign in to sync settings, snippets, and quicklinks. Flash works without one.")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                        if model.record.flags.contains(.developmentServer), !model.record.serverOrigin.isEmpty {
                            Text("Development server: \(model.record.serverOrigin)")
                                .font(FlashTextStyle.onboardingBadge)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .accessibilityIdentifier("flash.account.devServer")
                        }
                    } else {
                        Text("Everything stays on this Mac. Sign in only if you want to sync across devices.")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    if let message = model.actionError ?? model.reasonText, !message.isEmpty {
                        Text(message)
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.statusDanger)
                            .accessibilityIdentifier("flash.account.reason")
                    }
                }
            }

            Spacer(minLength: SettingsMetrics.rowSpacing)

            switch model.record.state {
            case .signedOut:
                if model.isServerConfigured {
                    StitchInvertedButton(title: "Sign In", keycap: nil, identifier: "flash.account.signIn") {
                        model.signIn()
                    }
                } else {
                    StitchKeycapBadge(text: "Local Only", isDark: isDark, muted: true)
                }
            case .signedIn:
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(title: "Manage\u{2026}", isDark: isDark, identifier: "flash.account.manage") {
                        model.openManageAccount()
                    }
                    StitchPillButton(title: "Sign Out", isDark: isDark, identifier: "flash.account.signOut") {
                        model.signOut()
                    }
                }
            case .awaitingApproval:
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(title: "Copy Code", isDark: isDark, identifier: "flash.account.copyCode") {
                        model.copyCode()
                    }
                    StitchPillButton(title: "Cancel", isDark: isDark, identifier: "flash.account.cancel") {
                        model.signOut()
                    }
                }
            case .starting, .signingOut:
                StitchPillButton(title: "Cancel", isDark: isDark, identifier: "flash.account.cancel") {
                    model.signOut()
                }
            }
        }
        .padding(SettingsMetrics.cardPadH)
    }

    private var cloudSyncCard: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.cardPadV) {
            HStack {
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text("Cloud Sync")
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text("End-to-end encrypted")
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                StitchToggle(
                    isOn: Binding(get: { model.isSyncEnabled }, set: { model.requestToggleSync($0) }),
                    isDark: isDark)
            }

            StitchDivider(isDark: isDark)

            VStack(spacing: SettingsMetrics.rowSpacing) {
                syncStatusRow("Settings & Hotkeys", active: model.isSyncEnabled && model.isSyncSettingsEnabled)
                syncStatusRow("Snippets & Quicklinks", active: model.isSyncEnabled && model.isSyncSnippetsEnabled)
                syncStatusRow("Extensions", active: model.isSyncEnabled && model.isSyncPluginsEnabled)
            }

            StitchDivider(isDark: isDark)

            HStack {
                Text(model.syncStatusText.isEmpty ? "Local only" : model.syncStatusText)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
                Spacer(minLength: 0)
                if model.record.state == .signedIn && model.isSyncEnabled {
                    Button("Sync Now") { model.syncNow() }
                        .buttonStyle(StitchPlainButtonStyle())
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                }
            }
        }
        .padding(SettingsMetrics.cardPadH)
    }

    private func syncStatusRow(_ title: String, active: Bool) -> some View {
        HStack {
            Text(title)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            Spacer(minLength: 0)
            HStack(spacing: OnboardingMetrics.smallGap) {
                Circle()
                    .fill(
                        active
                            ? FlashStyle.onboardingGrantedColor(dark: isDark)
                            : FlashStyle.onboardingInactiveDot(dark: isDark)
                    )
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
                Text(active ? "Synced" : "Off")
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
            }
        }
    }

    private var devicesCard: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.cardPadV) {
            HStack {
                Text("Connected Devices")
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: 0)
                Text("This Mac")
                    .font(FlashTextStyle.keycap)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                Image(systemName: "laptopcomputer")
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text(Host.current().localizedName ?? "Mac")
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text("This Mac \u{2022} Active now")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                Circle()
                    .fill(FlashStyle.onboardingGrantedColor(dark: isDark))
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
            }
            .padding(.horizontal, SettingsMetrics.cardPadV)
            .padding(.vertical, SettingsMetrics.sidebarRowPadH)
            .background(
                RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                    .overlay(
                        RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
                            .strokeBorder(
                                FlashStyle.onboardingDivider(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
            )

            Spacer(minLength: 0)

            StitchDivider(isDark: isDark)

            HStack {
                Text("End-to-end encrypted")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer(minLength: 0)
                Text("Verified")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.onboardingGrantedColor(dark: isDark))
            }
        }
        .padding(SettingsMetrics.cardPadH)
    }
}

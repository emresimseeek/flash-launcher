import FlashCore
import SwiftUI

/// Settings > Plugins: sleek two-column master-detail inside a single unified glass pair —
/// slim left plugin rail + spacious hairline-divided right inspector (no nested card-in-card clutter).
struct PluginsPage: View {
    @Bindable var model: SettingsModel
    @Bindable var plugins: PluginsSettingsModel
    @State private var editingAliases: AliasEditTarget?
    @State private var mediaMenuBarEnabled = NowPlayingPreferences.isMenuBarEnabled
    @State private var mediaShowLyrics = NowPlayingPreferences.showLyrics

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        HStack(alignment: .top, spacing: SettingsMetrics.cardGap) {
            masterRail
                .frame(width: SettingsMetrics.pluginsListWidth)
            inspectorPane
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .toggleStyle(StitchToggleStyle(isDark: isDark))
        .buttonStyle(StitchSecondaryButtonStyle(isDark: isDark))
        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
        .onAppear {
            plugins.ensureLoaded()
            mediaMenuBarEnabled = NowPlayingPreferences.isMenuBarEnabled
            mediaShowLyrics = NowPlayingPreferences.showLyrics
        }
        .sheet(item: $plugins.review) { presentation in
            PluginReviewSheet(
                presentation: presentation,
                onCancel: { plugins.cancelReview() },
                onConfirm: { plugins.confirmReview() }
            )
        }
        .sheet(isPresented: $plugins.isGitFetchOpen) {
            GitFetchSheet(plugins: plugins)
        }
        .sheet(item: $editingAliases) { target in
            AliasEditorSheet(
                model: model,
                key: target.key,
                title: target.title,
                onDismiss: { editingAliases = nil }
            )
        }
    }

    private var masterRail: some View {
        StitchGlassCard(isDark: isDark) {
            VStack(spacing: 0) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    Text("Installed")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer(minLength: 0)
                    if model.isDeveloperMode {
                        Button("Folder") { plugins.chooseFolderToReview() }
                            .accessibilityIdentifier("flash.plugins.installFolder")
                        Button("Git") { plugins.openGitFetchSheet() }
                            .accessibilityIdentifier("flash.plugins.installGit")
                    }
                }
                .padding(.horizontal, SettingsMetrics.cardPadV)
                .padding(.vertical, SettingsMetrics.cardCompactPadV)

                StitchDivider(isDark: isDark)

                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: SettingsMetrics.sidebarRowGap) {
                        if plugins.bannerError != nil || plugins.gitNote != nil {
                            ControlNote(error: plugins.bannerError, warning: plugins.gitNote)
                                .padding(.horizontal, SettingsMetrics.sidebarPadH)
                                .padding(.vertical, SettingsMetrics.sidebarPadV)
                        }

                        if plugins.installed.isEmpty {
                            Text(
                                model.isDeveloperMode
                                    ? "No plugins installed yet."
                                    : "No plugins installed yet. Browse the Flash Store or turn on Developer Mode in Advanced settings."
                            )
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .padding(SettingsMetrics.sidebarRowPadH)
                        } else {
                            ForEach(Array(plugins.installed.enumerated()), id: \.offset) { _, plugin in
                                InstalledPluginRow(
                                    plugin: plugin,
                                    isSelected: plugins.selectedId == plugin.id && !plugin.id.isEmpty,
                                    isDark: isDark,
                                    onSelect: { plugins.select(plugin.id) },
                                    onToggle: { plugins.setEnabled(plugin.id, $0) }
                                )
                            }
                        }
                    }
                    .padding(SettingsMetrics.sidebarPadH)
                }

                StitchDivider(isDark: isDark)

                VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                    Text("Media Controller")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)

                    Toggle(
                        "Menu Bar",
                        isOn: Binding(
                            get: { mediaMenuBarEnabled },
                            set: { next in
                                mediaMenuBarEnabled = next
                                NowPlayingPreferences.isMenuBarEnabled = next
                            }
                        )
                    )
                    .font(FlashTextStyle.onboardingCaption)
                    .accessibilityIdentifier("flash.plugins.mediaMenuBar")

                    Toggle(
                        "Synced Lyrics",
                        isOn: Binding(
                            get: { mediaShowLyrics },
                            set: { next in
                                mediaShowLyrics = next
                                NowPlayingPreferences.showLyrics = next
                            }
                        )
                    )
                    .font(FlashTextStyle.onboardingCaption)
                    .accessibilityIdentifier("flash.plugins.mediaLyrics")
                }
                .padding(.horizontal, SettingsMetrics.cardPadV)
                .padding(.vertical, SettingsMetrics.cardCompactPadV)
            }
        }
    }

    private var inspectorPane: some View {
        StitchGlassCard(isDark: isDark) {
            if let selected = plugins.selectedPlugin, !selected.id.isEmpty {
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 0) {
                        PluginHeaderSummary(
                            plugin: selected,
                            plugins: plugins,
                            isDeveloperMode: model.isDeveloperMode,
                            isDark: isDark
                        )
                        .padding(.horizontal, SettingsMetrics.cardPadH)
                        .padding(.vertical, SettingsMetrics.cardPadV)

                        if selected.hasSignIn {
                            StitchDivider(isDark: isDark)
                            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                                Text("Connection")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                PluginSignInPart(model: plugins.signIn)
                            }
                            .padding(.horizontal, SettingsMetrics.cardPadH)
                            .padding(.vertical, SettingsMetrics.cardPadV)
                        }

                        if !plugins.settings.isEmpty {
                            StitchDivider(isDark: isDark)
                            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                                Text("Settings")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                PluginSettingsForm(plugins: plugins, pluginId: selected.id)
                            }
                            .padding(.horizontal, SettingsMetrics.cardPadH)
                            .padding(.vertical, SettingsMetrics.cardPadV)
                        }

                        if !plugins.entries.isEmpty {
                            StitchDivider(isDark: isDark)
                            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                                Text("SHORTCUTS & ALIASES")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                ForEach(plugins.entries) { entry in
                                    PluginEntryShortcutRow(
                                        model: model,
                                        entry: entry,
                                        onEditAliases: {
                                            editingAliases = AliasEditTarget(key: entry.itemKey, title: entry.title)
                                        }
                                    )
                                }
                            }
                            .padding(.horizontal, SettingsMetrics.cardPadH)
                            .padding(.vertical, SettingsMetrics.cardPadV)
                        }

                        if !plugins.helpRuns.isEmpty {
                            StitchDivider(isDark: isDark)
                            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                                Text("HELP")
                                    .font(FlashTextStyle.onboardingBadge)
                                    .foregroundStyle(FlashStyle.textSecondary)
                                PluginHelpDocumentView(runs: plugins.helpRuns)
                                    .frame(minHeight: PageMetrics.formTextAreaHeight)
                            }
                            .padding(.horizontal, SettingsMetrics.cardPadH)
                            .padding(.vertical, SettingsMetrics.cardPadV)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            } else {
                VStack {
                    Spacer(minLength: 0)
                    Text("Select a plugin to configure it.")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer(minLength: 0)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }
}

private struct InstalledPluginRow: View {
    let plugin: InstalledPlugin
    let isSelected: Bool
    let isDark: Bool
    let onSelect: () -> Void
    let onToggle: (Bool) -> Void

    private var needsAttention: Bool {
        plugin.state == .needsSetup || plugin.state == .changed || plugin.state == .crashed
    }

    var body: some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            Button(action: onSelect) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    Circle()
                        .fill(statusDotColor)
                        .frame(width: SettingsMetrics.welcomeStatusDot, height: SettingsMetrics.welcomeStatusDot)

                    VStack(alignment: .leading, spacing: SettingsMetrics.notesBulletGap) {
                        Text(plugin.name.isEmpty ? (plugin.id.isEmpty ? plugin.folder : plugin.id) : plugin.name)
                            .font(
                                isSelected ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption
                            )
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(1)
                        if !plugin.detail.isEmpty {
                            Text(plugin.detail)
                                .font(FlashTextStyle.note)
                                .foregroundStyle(needsAttention ? FlashStyle.statusDanger : FlashStyle.textSecondary)
                                .lineLimit(1)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityIdentifier("flash.plugins.row.\(plugin.id)")

            if !plugin.id.isEmpty && plugin.state != .duplicate && plugin.state != .otherOS {
                Toggle(
                    "Enabled",
                    isOn: Binding(
                        get: { plugin.state != .off && plugin.state != .crashed },
                        set: { onToggle($0) }
                    )
                )
                .labelsHidden()
            }
        }
        .padding(.horizontal, SettingsMetrics.sidebarRowPadH)
        .padding(.vertical, SettingsMetrics.sidebarRowPadV)
        .background(
            RoundedRectangle(cornerRadius: SettingsMetrics.sidebarRowRadius, style: .continuous)
                .fill(isSelected ? FlashStyle.onboardingCardFill(dark: isDark, selected: true) : FlashStyle.clear)
                .overlay(
                    RoundedRectangle(cornerRadius: SettingsMetrics.sidebarRowRadius, style: .continuous)
                        .strokeBorder(selectedBorder, lineWidth: PageMetrics.dividerWidth)
                )
        )
        .contentShape(Rectangle())
    }

    private var statusDotColor: Color {
        if needsAttention { return FlashStyle.statusDanger }
        if plugin.state == .off { return FlashStyle.textSecondary }
        return FlashStyle.statusSuccess
    }

    private var selectedBorder: Color {
        isSelected ? FlashStyle.onboardingCapsuleBorder(dark: isDark) : FlashStyle.clear
    }
}

private struct PluginHeaderSummary: View {
    let plugin: InstalledPlugin
    let plugins: PluginsSettingsModel
    let isDeveloperMode: Bool
    let isDark: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            HStack(alignment: .center, spacing: SettingsMetrics.rowSpacing) {
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        Text(plugin.name.isEmpty ? plugin.id : plugin.name)
                            .font(FlashTextStyle.onboardingCardTitle)
                            .foregroundStyle(FlashStyle.textPrimary)
                        if !plugin.version.isEmpty {
                            Text("v\(plugin.version)")
                                .font(FlashTextStyle.onboardingBadge)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .padding(.horizontal, SettingsMetrics.sidebarPadH)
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
                        if !plugin.author.isEmpty {
                            Text("by \(plugin.author)")
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                    }

                    if !plugin.description.isEmpty {
                        Text(plugin.description)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }

                Spacer(minLength: 0)

                HStack(spacing: SettingsMetrics.rowSpacing) {
                    if plugin.state == .changed {
                        Button("Review…") { plugins.beginReview(folderPath: plugin.folder) }
                            .accessibilityIdentifier("flash.plugins.reviewChanges")
                    }
                    if plugin.isGit && !plugin.source.isEmpty {
                        Button("Update") { plugins.fetchGitRepository(url: plugin.source) }
                            .disabled(plugins.isGitFetching)
                            .accessibilityIdentifier("flash.plugins.checkUpdate")
                    }
                    Button("Remove", role: .destructive) { plugins.remove(plugin.id) }
                        .accessibilityIdentifier("flash.plugins.remove")
                }
            }

            if isDeveloperMode {
                Text(plugin.isGit && !plugin.source.isEmpty ? plugin.source : plugin.folder)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
            }

            if plugin.hasMenuBar {
                Toggle(
                    "Show in Menu Bar",
                    isOn: Binding(
                        get: { plugin.menuBarOn },
                        set: { plugins.setMenuBarEnabled(plugin.id, $0) }
                    )
                )
                .accessibilityIdentifier("flash.plugins.menuBar.\(plugin.id)")
            }

            if plugin.inputSelection || plugin.inputClipboard {
                Toggle(
                    "Selected text and clipboard",
                    isOn: Binding(
                        get: { plugin.inputAllowed },
                        set: { plugins.setInputAllowed(plugin.id, $0) }
                    )
                )
                .accessibilityIdentifier("flash.plugins.input.\(plugin.id)")
            }
        }
    }
}

private struct PluginEntryShortcutRow: View {
    @Bindable var model: SettingsModel
    let entry: PluginEntry
    let onEditAliases: () -> Void

    var body: some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            VStack(alignment: .leading, spacing: SettingsMetrics.notesBulletGap) {
                Text(entry.title).font(FlashTextStyle.onboardingCaption)
                let aliases = model.aliases(for: entry.itemKey)
                if !aliases.isEmpty {
                    Text(aliases.joined(separator: ", "))
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer()
            Button("Aliases…", action: onEditAliases)
            RecorderButton(
                model: model,
                control: .hotkey(entry.itemKey),
                combo: model.hotkey(for: entry.itemKey),
                identifier: "flash.plugins.hotkey.\(entry.itemKey)"
            )
        }
    }
}

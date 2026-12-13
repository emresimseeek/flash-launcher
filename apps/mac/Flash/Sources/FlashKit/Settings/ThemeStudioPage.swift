import SwiftUI

/// Settings > Theme Studio: create, edit, live-preview, validate (WCAG 2.1 AA), export/import
/// `.flashtheme` files, and configure opt-in Root Search Widgets.
struct ThemeStudioPage: View {
    @Bindable var model: ThemeStudioModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.themeStudio.rawValue) {
            themesLibraryCard
            editorCard
            contrastCard
            widgetsCard
            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.settings.themeStudio.notice")
            }
        }
        .accessibilityIdentifier("flash.settings.themeStudio")
        .onAppear { model.reload() }
        .onDisappear { model.endLivePreview() }
        .sheet(isPresented: $model.showingImportSheet) {
            ThemeImportSheet(model: model, isDark: isDark)
        }
    }

    // MARK: Saved Themes

    private var themesLibraryCard: some View {
        StitchSectionCard(
            "Custom Themes (.flashtheme)",
            footer:
                "Custom themes override all 31 semantic roles and glass parameters across every open Flash window immediately."
        ) {
            StitchSettingRow(
                "Theme Library",
                subtitle: model.activeThemeId.isEmpty
                    ? "Using built-in Flash theme"
                    : "Active custom theme: \(model.activeThemeId)",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: "New Theme", isDark: isDark, identifier: "flash.settings.themeStudio.new"
                    ) {
                        model.createNewTheme()
                    }
                    StitchPillButton(
                        title: "Import File\u{2026}", isDark: isDark,
                        identifier: "flash.settings.themeStudio.importFile"
                    ) {
                        model.pickImportFile()
                    }
                    StitchPillButton(
                        title: "Paste JSON", isDark: isDark, identifier: "flash.settings.themeStudio.importJson"
                    ) {
                        model.showingImportSheet = true
                    }
                }
            }

            if !model.activeThemeId.isEmpty {
                StitchSettingRow(
                    "Built-in Flash Theme",
                    subtitle: "Switch back to the curated theme selected in Settings > General",
                    compact: true
                ) {
                    StitchPillButton(
                        title: "Use Built-in", isDark: isDark, identifier: "flash.settings.themeStudio.useBuiltin"
                    ) {
                        model.deactivateCustomTheme()
                    }
                }
            }

            if model.themes.isEmpty {
                StitchSettingRow(
                    "No Custom Themes Yet",
                    subtitle: "Edit the palette below and click Save & Activate, or import a .flashtheme file.",
                    compact: true
                ) {
                    EmptyView()
                }
            } else {
                ForEach(model.themes) { summary in
                    themeSummaryRow(summary)
                }
            }
        }
    }

    private func themeSummaryRow(_ summary: ThemeSummaryDTO) -> some View {
        let isActive = summary.id == model.activeThemeId
        return StitchSettingRow(
            summary.name,
            subtitle: "\(summary.id) \u{00B7} \(summary.appearance.capitalized)"
                + (summary.author.isEmpty ? "" : " \u{00B7} \(summary.author)"),
            compact: true
        ) {
            HStack(spacing: StudioMetrics.compactGap) {
                themeSwatchChip(summary)
                contrastBadge(passesAA: summary.passesAA)
                if isActive {
                    statusPill("Active", color: FlashStyle.statusSuccess)
                } else {
                    StitchPillButton(
                        title: "Activate", isDark: isDark,
                        identifier: "flash.settings.themeStudio.activate.\(summary.id)"
                    ) {
                        model.activateTheme(id: summary.id)
                    }
                }
                StitchPillButton(
                    title: "Edit", isDark: isDark,
                    identifier: "flash.settings.themeStudio.edit.\(summary.id)"
                ) {
                    model.selectTheme(summary)
                }
                Menu {
                    Button("Duplicate") { model.duplicateTheme(summary) }
                    Button("Export .flashtheme File\u{2026}") { model.saveExportToFile(id: summary.id) }
                    Button("Copy .flashtheme JSON") { model.copyExportJSON(id: summary.id) }
                    Divider()
                    Button("Delete", role: .destructive) { model.deleteTheme(id: summary.id) }
                } label: {
                    StitchMenuPillLabel(title: "More", isDark: isDark)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
            }
        }
    }

    private func themeSwatchChip(_ summary: ThemeSummaryDTO) -> some View {
        let shape = RoundedRectangle(cornerRadius: StudioMetrics.swatchPreviewRadius, style: .continuous)
        return ZStack(alignment: .bottomLeading) {
            shape.fill(StudioColorCodec.swiftUIColor(hex: summary.document.palette.surface))
            HStack(spacing: OnboardingMetrics.tinyGap) {
                Circle()
                    .fill(StudioColorCodec.swiftUIColor(hex: summary.document.palette.accent))
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
                Circle()
                    .fill(StudioColorCodec.swiftUIColor(hex: summary.document.palette.textPrimary))
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
            }
            .padding(OnboardingMetrics.tinyGap)
        }
        .frame(width: StudioMetrics.swatchPreviewWidth, height: StudioMetrics.swatchPreviewHeight)
        .overlay(
            shape.strokeBorder(
                StudioColorCodec.swiftUIColor(hex: summary.document.palette.border),
                lineWidth: PageMetrics.dividerWidth))
    }

    // MARK: Visual Theme Editor

    private var editorCard: some View {
        StitchSectionCard(
            "Theme Editor",
            footer:
                "Edit core swatches and glass sliders. Rust derives all 31 semantic roles deterministically."
        ) {
            StitchSettingRow("Name", subtitle: "Display name shown in Theme Studio", compact: true) {
                TextField(
                    "My Custom Theme",
                    text: Binding(
                        get: { model.draft.name },
                        set: {
                            model.draft.name = $0
                            model.draftEdited()
                        })
                )
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                .accessibilityIdentifier("flash.settings.themeStudio.name")
            }

            StitchSettingRow("Slug ID", subtitle: "Lowercase filename id ([a-z0-9_-])", compact: true) {
                TextField(
                    "custom-studio",
                    text: Binding(
                        get: { model.draft.id },
                        set: {
                            model.draft.id = $0.lowercased()
                            model.draftEdited()
                        })
                )
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                .accessibilityIdentifier("flash.settings.themeStudio.id")
            }

            StitchSettingRow("Author", subtitle: "Optional creator credit embedded in .flashtheme", compact: true) {
                TextField(
                    "Optional",
                    text: Binding(
                        get: { model.draft.author },
                        set: {
                            model.draft.author = $0
                            model.draftEdited()
                        })
                )
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: SettingsSidebarMetrics.rowFieldWidth)
            }

            StitchSettingRow("Appearance", subtitle: "Base light or dark polarity for derived tones", compact: true) {
                StitchSegmentedControl(
                    options: [("dark", "Dark"), ("light", "Light")],
                    selection: Binding(
                        get: { model.draft.appearance },
                        set: {
                            model.draft.appearance = $0
                            model.draftEdited()
                        }),
                    isDark: isDark,
                    identifier: "flash.settings.themeStudio.appearance")
            }

            colorSwatchRow(
                "Surface", subtitle: "Primary launcher and window background",
                hex: Binding(
                    get: { model.draft.palette.surface },
                    set: {
                        model.draft.palette.surface = $0
                        model.draftEdited()
                    }))
            colorSwatchRow(
                "Elevated Surface", subtitle: "Popovers, cards, and elevated containers",
                hex: Binding(
                    get: { model.draft.palette.surfaceElevated },
                    set: {
                        model.draft.palette.surfaceElevated = $0
                        model.draftEdited()
                    }))
            colorSwatchRow(
                "Border", subtitle: "Control outlines and hairline dividers",
                hex: Binding(
                    get: { model.draft.palette.border },
                    set: {
                        model.draft.palette.border = $0
                        model.draftEdited()
                    }))
            colorSwatchRow(
                "Primary Text", subtitle: "Titles, inputs, and main foreground ink",
                hex: Binding(
                    get: { model.draft.palette.textPrimary },
                    set: {
                        model.draft.palette.textPrimary = $0
                        model.draftEdited()
                    }))
            colorSwatchRow(
                "Secondary Text", subtitle: "Subtitles, hints, and muted captions",
                hex: Binding(
                    get: { model.draft.palette.textSecondary },
                    set: {
                        model.draft.palette.textSecondary = $0
                        model.draftEdited()
                    }))
            colorSwatchRow(
                "Accent", subtitle: "Active toggles, selection tints, and primary links",
                hex: Binding(
                    get: { model.draft.palette.accent },
                    set: {
                        model.draft.palette.accent = $0
                        model.draftEdited()
                    }))

            StitchSettingRow(
                "Glass Opacity",
                subtitle: "\(Int((model.draft.glass.opacity * 100).rounded()))%",
                compact: true
            ) {
                Slider(
                    value: Binding(
                        get: { model.draft.glass.opacity },
                        set: {
                            model.draft.glass.opacity = $0
                            model.draftEdited()
                        }),
                    in: 0.20...0.95
                )
                .frame(width: StudioMetrics.sliderWidth)
                .accessibilityIdentifier("flash.settings.themeStudio.glassOpacity")
            }

            StitchSettingRow(
                "Glass Tint Alpha",
                subtitle: "\(Int((model.draft.glass.tintAlpha * 100).rounded()))%",
                compact: true
            ) {
                Slider(
                    value: Binding(
                        get: { model.draft.glass.tintAlpha },
                        set: {
                            model.draft.glass.tintAlpha = $0
                            model.draftEdited()
                        }),
                    in: 0.0...0.40
                )
                .frame(width: StudioMetrics.sliderWidth)
                .accessibilityIdentifier("flash.settings.themeStudio.glassTint")
            }

            StitchSettingRow("Glass Blur Style", subtitle: "Liquid Glass blur material", compact: true) {
                StitchSegmentedControl(
                    options: [("regular", "Regular"), ("clear", "Clear")],
                    selection: Binding(
                        get: { model.draft.glass.blurStyle },
                        set: {
                            model.draft.glass.blurStyle = $0
                            model.draftEdited()
                        }),
                    isDark: isDark,
                    identifier: "flash.settings.themeStudio.blurStyle")
            }

            StitchToggleRow(
                "Live Preview Across Windows",
                subtitle: "Apply draft edits live across open Flash windows while editing",
                isOn: Binding(
                    get: { model.livePreviewEnabled },
                    set: { model.setLivePreviewEnabled($0) }),
                identifier: "flash.settings.themeStudio.livePreview")

            StitchSettingRow(
                "Actions", subtitle: "Save to <data_dir>/themes/\(model.draft.id).flashtheme", compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    if model.isLivePreviewActive {
                        StitchPillButton(
                            title: "Reset Preview", isDark: isDark,
                            identifier: "flash.settings.themeStudio.resetPreview"
                        ) {
                            model.endLivePreview()
                        }
                    }
                    StitchPillButton(
                        title: "Save", isDark: isDark, identifier: "flash.settings.themeStudio.save"
                    ) {
                        _ = model.saveDraft(activate: false)
                    }
                    StitchInvertedButton(
                        title: "Save & Activate", keycap: nil,
                        identifier: "flash.settings.themeStudio.saveActivate"
                    ) {
                        _ = model.saveDraft(activate: true)
                    }
                }
            }
        }
    }

    private func colorSwatchRow(_ title: String, subtitle: String, hex: Binding<String>) -> some View {
        StitchSettingRow(title, subtitle: subtitle, compact: true) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                ColorPicker(
                    "",
                    selection: Binding(
                        get: { StudioColorCodec.swiftUIColor(hex: hex.wrappedValue) },
                        set: { hex.wrappedValue = StudioColorCodec.hexString(from: $0) }),
                    supportsOpacity: false
                )
                .labelsHidden()
                TextField("#RRGGBB", text: hex)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .font(FlashTextStyle.keyword)
                    .frame(width: StudioMetrics.hexFieldWidth)
            }
        }
    }

    // MARK: WCAG 2.1 AA Contrast Inspector

    private var contrastCard: some View {
        StitchSectionCard(
            "WCAG 2.1 AA Contrast",
            footer:
                "Evaluated live in Rust core. Creative low-contrast themes can still be saved, with clear AA warnings."
        ) {
            if let report = model.contrastReport {
                StitchSettingRow(
                    "Overall Accessibility",
                    subtitle: report.passesAA
                        ? "All mandatory foreground/background text pairs meet WCAG 2.1 AA (4.5:1)"
                        : "One or more text pairs are below WCAG 2.1 AA (4.5:1)",
                    compact: true
                ) {
                    contrastBadge(passesAA: report.passesAA)
                        .accessibilityIdentifier("flash.settings.themeStudio.contrastOverall")
                }

                ForEach(report.checks) { check in
                    StitchSettingRow(
                        check.pair,
                        subtitle: String(format: "Ratio %.2f:1 (min %.1f:1)", check.ratio, check.minRatio),
                        compact: true
                    ) {
                        if check.pass {
                            statusPill("Pass", color: FlashStyle.statusSuccess)
                        } else if check.advisory {
                            statusPill("Advisory", color: FlashStyle.statusWarning)
                        } else {
                            statusPill("Low Contrast", color: FlashStyle.statusDanger)
                        }
                    }
                }
            }
        }
    }

    // MARK: Root Search Widgets (Opt-In)

    private var widgetsCard: some View {
        StitchSectionCard(
            "Root Search Widgets",
            footer:
                "Strictly opt-in (off by default). When enabled, a compact widget strip appears above the empty Root Search list with \u{2325}\u{2318}1\u{2013}9 shortcuts."
        ) {
            StitchToggleRow(
                "Show Root Search Widgets",
                subtitle: "Keep empty Root Search minimalist when off (0 px overhead)",
                isOn: Binding(get: { model.widgetsEnabled }, set: { model.setWidgetsEnabled($0) }),
                identifier: "flash.settings.widgets.enabled")

            if model.widgetsEnabled {
                StitchToggleRow(
                    "Compact Single-Row Strip",
                    subtitle: "Keep cards compact so launcher rows remain immediately visible",
                    isOn: Binding(get: { model.widgetsCompact }, set: { model.setWidgetsCompact($0) }),
                    identifier: "flash.settings.widgets.compact")

                StitchToggleRow(
                    "Show Shortcut Badges (\u{2325}\u{2318}1\u{2013}9)",
                    subtitle: "Display slot shortcut labels on widget cards",
                    isOn: Binding(
                        get: { model.widgetsShowShortcuts },
                        set: { model.setWidgetsShowShortcuts($0) }),
                    identifier: "flash.settings.widgets.showShortcuts")

                ForEach(model.orderedWidgetDescriptors) { desc in
                    let enabled = model.isWidgetEnabled(desc.id)
                    let idx = model.widgetOrder.firstIndex(of: desc.id)
                    StitchSettingRow(desc.title, subtitle: desc.subtitle, compact: true) {
                        HStack(spacing: StudioMetrics.compactGap) {
                            if let idx {
                                reorderButton("chevron.up", label: "Move \(desc.title) Up", disabled: idx == 0) {
                                    model.moveWidget(desc.id, up: true)
                                }
                                reorderButton(
                                    "chevron.down", label: "Move \(desc.title) Down",
                                    disabled: idx + 1 >= model.widgetOrder.count
                                ) {
                                    model.moveWidget(desc.id, up: false)
                                }
                            }
                            StitchToggle(
                                isOn: Binding(
                                    get: { enabled },
                                    set: { model.toggleWidget(desc.id, enabled: $0) }),
                                isDark: isDark,
                                identifier: "flash.settings.widgets.toggle.\(desc.id)")
                        }
                    }
                }
            }
        }
    }

    private func reorderButton(_ symbol: String, label: String, disabled: Bool, action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(disabled ? FlashStyle.textTertiary : FlashStyle.textSecondary)
                .frame(width: StudioMetrics.reorderButtonSize, height: StudioMetrics.reorderButtonSize)
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(disabled)
        .accessibilityLabel(label)
    }

    private func contrastBadge(passesAA: Bool) -> some View {
        statusPill(
            passesAA ? "WCAG AA" : "Low AA",
            color: passesAA ? FlashStyle.statusSuccess : FlashStyle.statusWarning)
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

private struct ThemeImportSheet: View {
    @Bindable var model: ThemeStudioModel
    let isDark: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Import .flashtheme JSON")
                .font(FlashTextStyle.sheetTitle)
                .foregroundStyle(FlashStyle.textPrimary)
            Text("Paste a .flashtheme v1 JSON document. Rust validates every field and hex color before saving.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            TextEditor(text: $model.importJSONText)
                .font(FlashTextStyle.keyword)
                .frame(minHeight: StudioMetrics.jsonEditorMinHeight)
                .accessibilityIdentifier("flash.settings.themeStudio.importEditor")
            HStack {
                Spacer()
                Button("Cancel") {
                    model.showingImportSheet = false
                }
                .keyboardShortcut(.cancelAction)
                Button("Import") {
                    _ = model.importTheme(json: model.importJSONText)
                }
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier("flash.settings.themeStudio.importConfirm")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: StudioMetrics.sheetMinWidth)
    }
}

import FlashCore
import SwiftUI

/// Prominent "Migrate from Another Launcher (30-Second Switch)" section embedded at the top of
/// Settings > Import & Export, backed by `MigratorModel` and the dry-run `MigratorPreviewSheet`.
struct MigratorSectionView: View {
    @Bindable var model: MigratorModel
    let isDark: Bool

    private var conflictOptions: [(value: MigratorConflictPolicy, title: String)] {
        MigratorModel.conflictPolicies.map { ($0, $0.label) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.cardGap) {
            StitchSettingsSection("Migrate from Another Launcher (30-Second Switch)", isDark: isDark) {
                sourceFileRow
                StitchDivider(isDark: isDark)
                formatPickerRow
                StitchDivider(isDark: isDark)
                conflictPolicyRow
                StitchDivider(isDark: isDark)
                passphraseRow
                StitchDivider(isDark: isDark)
                categoryRow(
                    "Snippets",
                    subtitle: "Text expansions, keywords, and tags",
                    isOn: Binding(
                        get: { model.include.snippets },
                        set: { model.setInclude(snippets: $0) }),
                    identifier: "flash.settings.migrator.include.snippets")
                StitchDivider(isDark: isDark)
                categoryRow(
                    "Quicklinks",
                    subtitle: "Web search templates and folder links",
                    isOn: Binding(
                        get: { model.include.quicklinks },
                        set: { model.setInclude(quicklinks: $0) }),
                    identifier: "flash.settings.migrator.include.quicklinks")
                StitchDivider(isDark: isDark)
                categoryRow(
                    "Aliases",
                    subtitle: "Short command and app trigger aliases",
                    isOn: Binding(
                        get: { model.include.aliases },
                        set: { model.setInclude(aliases: $0) }),
                    identifier: "flash.settings.migrator.include.aliases")
                StitchDivider(isDark: isDark)
                categoryRow(
                    "Hotkeys",
                    subtitle: "Global keyboard shortcuts for commands and items",
                    isOn: Binding(
                        get: { model.include.hotkeys },
                        set: { model.setInclude(hotkeys: $0) }),
                    identifier: "flash.settings.migrator.include.hotkeys")
                StitchDivider(isDark: isDark)
                categoryRow(
                    "Window Layouts",
                    subtitle: "Saved multi-window arrangements and presets",
                    isOn: Binding(
                        get: { model.include.windowLayouts },
                        set: { model.setInclude(windowLayouts: $0) }),
                    identifier: "flash.settings.migrator.include.windowLayouts")

                if let preview = model.preview {
                    StitchDivider(isDark: isDark)
                    previewSummaryRow(preview)
                }
            }

            if let status = model.statusMessage {
                Text(status)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.statusSuccess)
                    .padding(.horizontal, SettingsMetrics.cardPadH)
                    .accessibilityIdentifier("flash.settings.migrator.status")
            }
            if let error = model.errorMessage {
                StitchSettingsNote(error: error, warning: nil)
                    .accessibilityIdentifier("flash.settings.migrator.error")
            }
        }
        .onAppear { model.loadFormatsIfNeeded() }
        .sheet(isPresented: $model.showingPreviewSheet) {
            MigratorPreviewSheet(model: model, isDark: isDark)
        }
    }

    // MARK: Section Rows

    private var sourceFileRow: some View {
        let subtitle =
            model.selectedFileName.map { "Selected: \($0)" }
            ?? "Import snippets, quicklinks, aliases, hotkeys, and window layouts from a JSON, ZIP, gzip, CSV, or .flashbackup file"
        return StitchSettingRow("Launcher Archive or Export", subtitle: subtitle, compact: true) {
            HStack(spacing: StudioMetrics.compactGap) {
                StitchInvertedButton(
                    title: "Choose File\u{2026}", keycap: nil,
                    identifier: "flash.settings.migrator.chooseFile"
                ) {
                    model.pickFile()
                }
                if model.hasInput {
                    StitchPillButton(
                        title: "Preview", isDark: isDark, isDisabled: model.isBusy,
                        identifier: "flash.settings.migrator.preview"
                    ) {
                        _ = model.runPreview(openSheet: true)
                    }
                }
            }
        }
    }

    private var formatPickerRow: some View {
        StitchMenuPicker(
            "Input Format",
            subtitle: "Auto-detect inspects magic bytes and schema structure locally",
            options: model.formatPickerOptions,
            selection: Binding(
                get: { model.selectedFormat },
                set: { model.setFormat($0) }),
            identifier: "flash.settings.migrator.format"
        )
        .stitchRowInset()
    }

    private var conflictPolicyRow: some View {
        StitchSettingRow(
            "When Items Already Exist",
            subtitle: "Choose how collisions with existing snippets, quicklinks, shortcuts, or layouts are handled",
            compact: true
        ) {
            StitchSegmentedControl(
                options: conflictOptions,
                selection: Binding(
                    get: { model.conflictPolicy },
                    set: { model.setConflictPolicy($0) }),
                isDark: isDark,
                identifier: "flash.settings.migrator.conflictPolicy")
        }
    }

    private var passphraseRow: some View {
        StitchSettingRow(
            "Archive Passphrase (Optional)",
            subtitle: "Only needed for encrypted exports; kept in memory only and never logged",
            compact: true
        ) {
            HStack(spacing: StudioMetrics.compactGap) {
                SecureField("Passphrase", text: $model.passphraseInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                    .accessibilityIdentifier("flash.settings.migrator.passphrase")
                if model.hasInput {
                    StitchPillButton(
                        title: "Unlock", isDark: isDark,
                        isDisabled: model.passphraseInput.isEmpty || model.isBusy,
                        identifier: "flash.settings.migrator.unlock"
                    ) {
                        _ = model.runPreview(openSheet: true)
                    }
                }
            }
        }
    }

    private func categoryRow(
        _ title: String, subtitle: String, isOn: Binding<Bool>, identifier: String
    ) -> some View {
        StitchSettingRow(title, subtitle: subtitle, compact: true) {
            StitchToggle(isOn: isOn, isDark: isDark, identifier: identifier)
        }
    }

    private func previewSummaryRow(_ preview: MigratorPreview) -> some View {
        let subtitle: String
        if preview.needsPassphrase {
            subtitle = "Encrypted archive detected (\(preview.detectedLabel)) — enter passphrase to preview items"
        } else {
            let parts = preview.counts.summaryParts
            let countText = parts.isEmpty ? "No matching items" : parts.joined(separator: " \u{00B7} ")
            let conflictText =
                preview.conflicts.isEmpty
                ? ""
                : " \u{00B7} \(preview.conflicts.count) conflict\(preview.conflicts.count == 1 ? "" : "s")"
            subtitle = "\(preview.detectedLabel) \u{00B7} \(countText)\(conflictText)"
        }
        return StitchSettingRow("Ready to Review", subtitle: subtitle, compact: true) {
            HStack(spacing: StudioMetrics.compactGap) {
                StitchPillButton(
                    title: "Review & Apply\u{2026}", isDark: isDark, isDisabled: model.isBusy,
                    identifier: "flash.settings.migrator.openSheet"
                ) {
                    model.showingPreviewSheet = true
                }
                StitchPillButton(
                    title: "Clear", isDark: isDark,
                    identifier: "flash.settings.migrator.clear"
                ) {
                    model.clearSelection()
                }
            }
        }
    }
}

/// Modal dry-run review sheet showing detected format, per-category counts, conflict details,
/// warnings, sample items, optional passphrase unlock, and final Apply Migration action.
struct MigratorPreviewSheet: View {
    @Bindable var model: MigratorModel
    let isDark: Bool

    private var conflictOptions: [(value: MigratorConflictPolicy, title: String)] {
        MigratorModel.conflictPolicies.map { ($0, $0.label) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            HStack(alignment: .center, spacing: StudioMetrics.compactGap) {
                Text("Migration Preview")
                    .font(FlashTextStyle.sheetTitle)
                Spacer(minLength: SettingsMetrics.rowSpacing)
                if let preview = model.preview {
                    statusBadge(preview.detectedLabel, color: FlashStyle.statusSuccess)
                        .accessibilityIdentifier("flash.settings.migrator.sheet.format")
                }
            }

            if let preview = model.preview {
                if preview.needsPassphrase {
                    passphraseRequiredBox
                } else {
                    countsSummary(preview)
                    policyRow
                    if !preview.warnings.isEmpty {
                        warningsBox(preview.warnings)
                    }
                    if !preview.conflicts.isEmpty {
                        conflictsSection(preview.conflicts)
                    }
                    sampleItemsSection(preview.sampleItems)
                }
            } else {
                Text("Select an export archive to inspect items before applying.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            if let error = model.errorMessage {
                Text(error)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .accessibilityIdentifier("flash.settings.migrator.sheet.error")
            }

            HStack {
                Spacer()
                Button("Cancel") {
                    model.cancelPreview()
                }
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("flash.settings.migrator.sheet.cancel")

                Button("Apply Migration") {
                    _ = model.applyMigration()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(!model.canApplyPreview)
                .accessibilityIdentifier("flash.settings.migrator.sheet.apply")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: SettingsMetrics.sheetWidth)
    }

    private var passphraseRequiredBox: some View {
        VStack(alignment: .leading, spacing: StudioMetrics.compactGap) {
            Text("This archive is encrypted. Enter its passphrase to decrypt and preview items locally.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.statusWarning)
            HStack(spacing: StudioMetrics.compactGap) {
                SecureField("Archive passphrase", text: $model.passphraseInput)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.migrator.sheet.passphrase")
                StitchPillButton(
                    title: "Unlock Preview", isDark: isDark,
                    isDisabled: model.passphraseInput.isEmpty || model.isBusy,
                    identifier: "flash.settings.migrator.sheet.unlock"
                ) {
                    _ = model.runPreview(openSheet: true)
                }
            }
        }
        .padding(StudioMetrics.recoveryBoxPad)
        .background(
            RoundedRectangle(cornerRadius: StudioMetrics.recoveryBoxRadius, style: .continuous)
                .fill(StudioColorCodec.recoveryBoxFill(dark: isDark))
        )
    }

    private func countsSummary(_ preview: MigratorPreview) -> some View {
        let counts = preview.counts
        let actions = preview.actionableCounts
        return VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
            Text(
                "Snippets: \(counts.snippets) \u{00B7} Quicklinks: \(counts.quicklinks) \u{00B7} Aliases: \(counts.aliases) \u{00B7} Hotkeys: \(counts.hotkeys) \u{00B7} Window Layouts: \(counts.windowLayouts)"
            )
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textPrimary)
            .accessibilityIdentifier("flash.settings.migrator.sheet.counts")

            Text(
                "New: \(actions.importNew) \u{00B7} Overwrite: \(actions.overwrite) \u{00B7} Keep Both: \(actions.keepBoth) \u{00B7} Skip: \(actions.skip) \u{00B7} Invalid: \(actions.invalid)"
            )
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
            .accessibilityIdentifier("flash.settings.migrator.sheet.actionable")
        }
    }

    private var policyRow: some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            Text("Conflict Policy")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            Spacer(minLength: SettingsMetrics.rowSpacing)
            StitchSegmentedControl(
                options: conflictOptions,
                selection: Binding(
                    get: { model.conflictPolicy },
                    set: { model.setConflictPolicy($0) }),
                isDark: isDark,
                identifier: "flash.settings.migrator.sheet.conflictPolicy")
        }
    }

    private func warningsBox(_ warnings: [String]) -> some View {
        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
            Text("Warnings (\(warnings.count))")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.statusWarning)
            ForEach(Array(warnings.prefix(5).enumerated()), id: \.offset) { _, warning in
                Text("\u{2022} \(warning)")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .padding(StudioMetrics.recoveryBoxPad)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: StudioMetrics.recoveryBoxRadius, style: .continuous)
                .fill(StudioColorCodec.recoveryBoxFill(dark: isDark))
        )
        .accessibilityIdentifier("flash.settings.migrator.sheet.warnings")
    }

    private func conflictsSection(_ conflicts: [MigratorConflict]) -> some View {
        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
            Text("Conflicts (\(conflicts.count))")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textSecondary)
            ForEach(Array(conflicts.prefix(6).enumerated()), id: \.offset) { _, conflict in
                HStack(spacing: StudioMetrics.compactGap) {
                    Text("\(Self.kindLabel(conflict.kind)): \(conflict.key)")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Spacer(minLength: StudioMetrics.compactGap)
                    Text("\(conflict.existing) \u{2192} \(conflict.incoming)")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                    statusBadge(Self.statusLabel(conflict.resolution), color: Self.statusColor(conflict.resolution))
                }
            }
        }
        .accessibilityIdentifier("flash.settings.migrator.sheet.conflicts")
    }

    private func sampleItemsSection(_ items: [MigratorSampleItem]) -> some View {
        List(Array(items.prefix(50).enumerated()), id: \.offset) { _, item in
            HStack(spacing: StudioMetrics.compactGap) {
                Text(Self.kindLabel(item.kind))
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textSecondary)
                Text(item.title)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Spacer(minLength: StudioMetrics.compactGap)
                if !item.detail.isEmpty {
                    Text(item.detail)
                        .font(FlashTextStyle.keyword)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
                statusBadge(Self.statusLabel(item.status), color: Self.statusColor(item.status))
            }
        }
        .frame(minHeight: SettingsMetrics.listMinHeight)
        .accessibilityIdentifier("flash.settings.migrator.sheet.samples")
    }

    private func statusBadge(_ text: String, color: Color) -> some View {
        let shape = RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
        return Text(text)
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

    private static func kindLabel(_ kind: String) -> String {
        switch kind {
        case "snippet": return "Snippet"
        case "quicklink": return "Quicklink"
        case "alias": return "Alias"
        case "hotkey": return "Hotkey"
        case "window_layout": return "Layout"
        default: return kind.capitalized
        }
    }

    private static func statusLabel(_ status: String) -> String {
        switch status {
        case "new": return "New"
        case "overwrite": return "Overwrite"
        case "skip": return "Skip"
        case "keep_both": return "Keep Both"
        default: return status.capitalized
        }
    }

    private static func statusColor(_ status: String) -> Color {
        switch status {
        case "new", "keep_both": return FlashStyle.statusSuccess
        case "overwrite": return FlashStyle.statusWarning
        default: return FlashStyle.textSecondary
        }
    }
}

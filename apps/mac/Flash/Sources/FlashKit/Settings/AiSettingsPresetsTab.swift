import SwiftUI

/// Tab 2 of Settings > AI: Searchable unified Built-in & Custom AI Presets with clickable
/// inspection/duplication, modal Preset Editor Sheet, global hotkeys, and JSON Import/Export.
struct AiSettingsPresetsTab: View {
    private enum PresetFilter: String, CaseIterable, Hashable {
        case all = "All"
        case custom = "Custom"
        case builtin = "Built-in"
    }

    @Bindable var model: AiSettingsModel
    var settings: SettingsModel?
    let isDark: Bool

    @State private var filter: PresetFilter = .all
    @State private var searchQuery = ""

    private var filterOptions: [(value: PresetFilter, title: String)] {
        PresetFilter.allCases.map { ($0, $0.rawValue) }
    }

    private var visibleCommands: [AiCommand] {
        let base: [AiCommand] =
            switch filter {
            case .all: model.customCommands + model.builtinCommands
            case .custom: model.customCommands
            case .builtin: model.builtinCommands
            }
        let needle = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return base }
        return base.filter {
            $0.title.lowercased().contains(needle)
                || $0.slug.lowercased().contains(needle)
                || $0.prompt.lowercased().contains(needle)
        }
    }

    var body: some View {
        toolbarCard
        presetsListCard
            .sheet(isPresented: $model.isPresetSheetPresented) {
                AiPresetEditorSheet(model: model, settings: settings, isDark: isDark)
            }
            .sheet(item: $model.inspectedBuiltin) { builtin in
                AiBuiltinInspectSheet(command: builtin, isDark: isDark) {
                    model.duplicateAsCustom(builtin)
                } onClose: {
                    model.inspectedBuiltin = nil
                }
            }
    }

    private var toolbarCard: some View {
        StitchGlassCard(isDark: isDark) {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("Search presets or /slug\u{2026}", text: $searchQuery)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .accessibilityIdentifier("flash.settings.ai.presetSearch")
                    StitchSegmentedControl(
                        options: filterOptions,
                        selection: $filter,
                        isDark: isDark,
                        identifier: "flash.settings.ai.presetFilter"
                    )
                }
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: "+ New Preset", isDark: isDark, identifier: "flash.settings.ai.newPreset"
                    ) { model.startNewPreset() }
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Import JSON", isDark: isDark, identifier: "flash.settings.ai.import") {
                        model.importCommands()
                    }
                    StitchPillButton(
                        title: "Export JSON", isDark: isDark, isDisabled: model.customCommands.isEmpty,
                        identifier: "flash.settings.ai.export"
                    ) { model.exportCommands() }
                }
            }
            .padding(.horizontal, SettingsMetrics.cardPadH)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
    }

    private var presetsListCard: some View {
        StitchSectionCard(
            "AI Presets & Commands",
            footer: "All built-in and custom presets are searchable in Root Search and bindable to global hotkeys."
        ) {
            if visibleCommands.isEmpty {
                Text("No presets match your filter.")
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
            } else {
                ForEach(visibleCommands) { command in
                    presetRow(command)
                }
            }
        }
    }

    private func presetRow(_ command: AiCommand) -> some View {
        let hotkeyKey = AiBuiltinCommand.hotkeyKey(forCommandID: command.id)
        let slugLabel = command.slug.isEmpty ? nil : "/\(command.slug)"
        let overrideLabel: String? =
            if !command.provider.isEmpty || !command.model.isEmpty {
                [
                    command.provider.isEmpty ? nil : model.displayName(for: command.provider),
                    command.model.isEmpty ? nil : command.model,
                ].compactMap { $0 }.joined(separator: " \u{00B7} ")
            } else {
                nil
            }
        let subtitleParts = [
            command.isBuiltin ? "Built-in" : "Custom",
            slugLabel,
            command.resolvedOutputMode.displayName,
            overrideLabel,
        ].compactMap { $0 }

        return StitchSettingRow(
            command.title,
            subtitle: subtitleParts.joined(separator: " \u{00B7} "),
            compact: true
        ) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                if let settings {
                    StitchRecorderPill(
                        model: settings,
                        control: .hotkey(hotkeyKey),
                        combo: settings.hotkey(for: hotkeyKey),
                        identifier: "flash.settings.ai.presetHotkey.\(command.id)",
                        isDark: isDark
                    )
                }
                if command.isBuiltin {
                    StitchPillButton(
                        title: "Inspect", isDark: isDark,
                        identifier: "flash.settings.ai.inspect.\(command.id)"
                    ) { model.inspectedBuiltin = command }
                    StitchPillButton(
                        title: "Duplicate", isDark: isDark,
                        identifier: "flash.settings.ai.duplicate.\(command.id)"
                    ) { model.duplicateAsCustom(command) }
                } else {
                    StitchPillButton(
                        title: "Edit", isDark: isDark,
                        identifier: "flash.settings.ai.commandEdit.\(command.id)"
                    ) { model.edit(command) }
                    StitchPillButton(
                        title: "Delete", isDark: isDark,
                        identifier: "flash.settings.ai.commandDelete.\(command.id)"
                    ) { model.deleteCommand(command.id) }
                }
            }
        }
    }
}

/// Modal sheet for creating or editing a custom AI Preset with provider/model override,
/// `/slash` slug, output mode, placeholder variable chips, and global hotkey binding.
private struct AiPresetEditorSheet: View {
    @Bindable var model: AiSettingsModel
    var settings: SettingsModel?
    let isDark: Bool

    private let templateVars = ["{selection}", "{clipboard}", "{argument}", "{active_app}"]

    private var providerOptions: [(value: String, label: String)] {
        [("", "Default Provider")] + AiProviderID.all.map { ($0, model.displayName(for: $0)) }
    }

    private var outputModeOptions: [(value: AiCommandOutputMode, title: String)] {
        AiCommandOutputMode.allCases.map { ($0, $0.displayName) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text(model.draft.isEditing ? "Edit AI Preset" : "New AI Preset")
                .font(FlashTextStyle.sheetTitle)
                .foregroundStyle(FlashStyle.textPrimary)

            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Title", text: $model.draft.title)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.ai.draftTitle")
                TextField("/slug (optional)", text: $model.draft.slug)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .frame(width: AiMetrics.presetSlugWidth)
                    .accessibilityIdentifier("flash.settings.ai.draftSlug")
            }

            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                TextField("Prompt template", text: $model.draft.prompt, axis: .vertical)
                    .lineLimit(AiMetrics.presetPromptMinLines...AiMetrics.presetPromptMaxLines)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.ai.draftPrompt")
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    ForEach(templateVars, id: \.self) { token in
                        StitchPillButton(title: "+ \(token)", isDark: isDark) {
                            model.draft.prompt += model.draft.prompt.isEmpty ? token : " \(token)"
                        }
                    }
                }
            }

            StitchSettingRow("Output Mode", compact: true) {
                StitchSegmentedControl(
                    options: outputModeOptions,
                    selection: Binding(
                        get: { model.draft.resolvedOutputMode },
                        set: { model.draft.resolvedOutputMode = $0 }),
                    isDark: isDark,
                    identifier: "flash.settings.ai.draftOutputMode"
                )
            }

            StitchMenuPicker(
                "Provider Override",
                options: providerOptions,
                selection: $model.draft.provider,
                identifier: "flash.settings.ai.draftProvider"
            )

            HStack(spacing: SettingsMetrics.rowSpacing) {
                TextField("Model override (optional)", text: $model.draft.model)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .accessibilityIdentifier("flash.settings.ai.draftModel")
                TextField("Temp (0.0-2.0)", text: $model.draft.temperature)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .frame(width: AiMetrics.presetTempWidth)
                    .accessibilityIdentifier("flash.settings.ai.draftTemp")
            }

            if let settings, model.draft.isEditing {
                let key = AiBuiltinCommand.hotkeyKey(forCommandID: model.draft.id)
                StitchSettingRow("Global Hotkey", compact: true) {
                    StitchRecorderPill(
                        model: settings,
                        control: .hotkey(key),
                        combo: settings.hotkey(for: key),
                        identifier: "flash.settings.ai.draftHotkey",
                        isDark: isDark
                    )
                }
            }

            StitchSettingsNote(error: model.errorText, warning: nil)

            HStack(spacing: SettingsMetrics.rowSpacing) {
                Spacer(minLength: 0)
                StitchPillButton(title: "Cancel", isDark: isDark) { model.cancelDraft() }
                StitchPillButton(
                    title: model.draft.isEditing ? "Save Preset" : "Create Preset",
                    isDark: isDark,
                    identifier: "flash.settings.ai.draftSave"
                ) { model.saveDraft() }
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: AiMetrics.presetSheetWidth)
        .flashThemed()
    }
}

/// Read-only inspector for built-in AI commands with one-click Duplicate as Custom.
private struct AiBuiltinInspectSheet: View {
    let command: AiCommand
    let isDark: Bool
    let onDuplicate: () -> Void
    let onClose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text(command.title)
                .font(FlashTextStyle.sheetTitle)
                .foregroundStyle(FlashStyle.textPrimary)
            Text(
                "Built-in Preset \u{00B7} /\(command.slug) \u{00B7} \(command.resolvedOutputMode.displayName)"
            )
            .font(FlashTextStyle.settingsCaption)
            .foregroundStyle(FlashStyle.textSecondary)

            Text(command.prompt)
                .font(FlashTextStyle.code)
                .foregroundStyle(FlashStyle.textPrimary)
                .textSelection(.enabled)
                .padding(AiMetrics.spaceMedium)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: AiMetrics.codeCardRadius, style: .continuous)
                        .fill(AiMetrics.codeCardFill(dark: isDark))
                )

            HStack(spacing: SettingsMetrics.rowSpacing) {
                Spacer(minLength: 0)
                StitchPillButton(title: "Close", isDark: isDark) { onClose() }
                StitchPillButton(
                    title: "Duplicate as Custom", isDark: isDark,
                    identifier: "flash.settings.ai.inspectDuplicate"
                ) { onDuplicate() }
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: AiMetrics.presetSheetWidth)
        .flashThemed()
    }
}

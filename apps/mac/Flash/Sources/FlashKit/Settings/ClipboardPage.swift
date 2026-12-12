import FlashCore
import SwiftUI

/// The Clipboard page: whether history records, Clear, and the apps whose copies are never kept.
struct ClipboardPage: View {
    @Bindable var model: ClipboardSettingsModel

    var body: some View {
        SettingsPageLayout(title: "Clipboard") {
            StitchSectionCard("History") {
                HistoryStatusRow(model: model)
                HStack {
                    Text("Clear clipboard history")
                    Spacer()
                    Button("Clear…") { model.isAskingToClear = true }.accessibilityIdentifier("flash.clipboard.clear")
                }
                StitchMenuPicker(
                    "Keep history for", subtitle: "Older unpinned clips are deleted",
                    options: retentionOptions,
                    selection: Binding(get: { model.retentionDays }, set: { model.setRetentionDays($0) }),
                    identifier: "flash.clipboard.retention"
                )
                Text(ClipboardSettingsModel.clearPinnedNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                if let cleared = model.clearedText {
                    Text(cleared).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                ControlNote(error: note(for: .history), warning: nil)
            }
            StitchSectionCard("Never record copies from") {
                ForEach(model.ignored) { app in
                    IgnoredAppRow(app: app, onRemove: { model.remove(app.bundleID) })
                }
                Button("+") { model.addFromPicker() }.accessibilityIdentifier("flash.clipboard.ignored.add")
                ControlNote(error: note(for: .general), warning: nil)
                Text(ClipboardSettingsModel.markerNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .accessibilityIdentifier("flash.clipboard.ignored")
            StitchSectionCard("Privacy & Encryption") {
                StitchToggleRow(
                    "Encrypt clipboard history at rest",
                    isOn: Binding(get: { model.encryptAtRest }, set: { model.setEncryptAtRest($0) }),
                    identifier: "flash.clipboard.encryptAtRest"
                )
                Text(ClipboardSettingsModel.encryptNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: note(for: .encryption), warning: nil)
            }
            AppTagsCard(model: model, error: note(for: .appTags))
            StitchSectionCard("Selected Text") {
                Toggle(
                    "Copy the selection when an app does not share it",
                    isOn: Binding(
                        get: { model.copyFallback },
                        set: { model.setCopyFallback($0) }
                    )
                )
                .accessibilityIdentifier("flash.clipboard.copyFallback")
                Text(ClipboardSettingsModel.copyFallbackNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            StitchSectionCard("Text in Images") {
                Toggle(
                    "Read text in copied images and screenshots",
                    isOn: Binding(
                        get: { model.textInImages },
                        set: { model.setTextInImages($0) }
                    )
                )
                .accessibilityIdentifier("flash.clipboard.textInImages")
                Text(ClipboardSettingsModel.textInImagesNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .confirmationDialog(ClipboardSettingsModel.clearQuestion, isPresented: $model.isAskingToClear) {
            Button("Delete All", role: .destructive) { model.confirmClear() }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func note(for area: ClipboardSettingsArea) -> String? {
        model.errorArea == area ? model.error : nil
    }

    /// The fixed choices, plus the current value when config.toml holds another number.
    private var retentionOptions: [(value: Int, label: String)] {
        var options = ClipboardSettingsModel.retentionChoices.map { (value: $0.days, label: $0.label) }
        if !options.contains(where: { $0.value == model.retentionDays }) {
            options.append((value: model.retentionDays, label: "\(model.retentionDays) Days"))
        }
        return options
    }
}

private struct HistoryStatusRow: View {
    let model: ClipboardSettingsModel

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text("Clipboard history")
                Spacer()
                Text(model.statusText).foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.clipboard.status")
            }
            if model.offersPane {
                HStack {
                    Button("Open System Settings…") { model.onOpenPasteboardPane?() }
                    Text("then quit and reopen Flash").font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
        }
    }
}

private struct IgnoredAppRow: View {
    let app: IgnoredApp
    let onRemove: () -> Void

    var body: some View {
        HStack {
            Text(app.name ?? app.bundleID)
            if app.name != nil {
                Text(app.bundleID).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer()
            Button("−", action: onRemove)
        }
    }
}

/// Per-App Auto-Tags: copies from a listed app are tagged on capture, so the launcher's filter can
/// narrow history to them. Laid out like Per-App Paste: the add row spans the card width.
private struct AppTagsCard: View {
    @Bindable var model: ClipboardSettingsModel
    let error: String?

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        StitchSectionCard("Per-App Auto-Tags") {
            VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text("Add Rule")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text("Bundle ID and comma-separated tags; valid JSON is always tagged json")
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("com.example.App", text: $model.appTagBundleInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .onSubmit { model.addAppTagRule() }
                        .accessibilityIdentifier("flash.clipboard.appTags.bundleField")
                    StitchPillButton(title: "Choose…", isDark: isDark, identifier: "flash.clipboard.appTags.choose") {
                        model.pickAppForTags()
                    }
                    .fixedSize()
                }
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("code, dev", text: $model.appTagTagsInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .onSubmit { model.addAppTagRule() }
                        .accessibilityIdentifier("flash.clipboard.appTags.tagsField")
                    StitchPillButton(title: "Add", isDark: isDark, identifier: "flash.clipboard.appTags.add") {
                        model.addAppTagRule()
                    }
                    .fixedSize()
                }
            }
            ForEach(model.appTagRules) { rule in
                StitchDivider(isDark: isDark)
                HStack(alignment: .center, spacing: SettingsMetrics.sheetSpacing) {
                    VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                        Text(rule.bundleID)
                            .font(FlashTextStyle.settingsRow)
                            .foregroundStyle(FlashStyle.textPrimary)
                        Text(rule.tags)
                            .font(FlashTextStyle.settingsCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: SettingsMetrics.rowSpacing)
                    StitchPillButton(
                        title: "Remove", isDark: isDark, identifier: "flash.clipboard.appTags.remove.\(rule.bundleID)"
                    ) {
                        model.removeAppTagRule(rule.bundleID)
                    }
                    .fixedSize()
                }
            }
            ControlNote(error: error, warning: nil)
        }
        .accessibilityIdentifier("flash.clipboard.appTags")
    }
}

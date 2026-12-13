import FlashCore
import SwiftUI

/// Import & Export: bring snippets and quicklinks in from other tools, export them or a full
/// backup, and restore one. The import preview sheet and the restore confirmation hang off this page,
/// because the model only asks for them.
struct StitchImportExportTab: View {
    @Bindable var model: ImportExportModel
    @Bindable var migrator: MigratorModel
    @Bindable var backupSync: BackupSyncSettingsModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: SettingsMetrics.cardGap) {
                MigratorSectionView(model: migrator, isDark: isDark)

                StitchSettingsSection("Import", isDark: isDark) {
                    StitchSettingRow(
                        "Snippets & Quicklinks File",
                        subtitle: "A Flash backup, a snippet JSON export, or macOS Text Replacements (.plist)",
                        compact: true
                    ) {
                        StitchPillButton(
                            title: "Choose File\u{2026}", isDark: isDark, identifier: "flash.settings.import.file"
                        ) {
                            model.pickImportFile()
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Alfred", subtitle: "An exported Alfred snippets folder", compact: true) {
                        StitchPillButton(
                            title: "Choose Folder\u{2026}", isDark: isDark, identifier: "flash.settings.import.alfred"
                        ) {
                            model.importAlfredFolder()
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Espanso", subtitle: "Your Espanso match folder", compact: true) {
                        StitchPillButton(
                            title: "Choose Folder\u{2026}", isDark: isDark, identifier: "flash.settings.import.espanso"
                        ) {
                            model.importEspansoFolder()
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("TextExpander", subtitle: "A TextExpander CSV export", compact: true) {
                        StitchPillButton(
                            title: "Choose CSV\u{2026}", isDark: isDark, identifier: "flash.settings.import.csv"
                        ) {
                            model.pickTextExpanderCSV()
                        }
                    }
                }

                StitchSettingsSection("Export", isDark: isDark) {
                    StitchSettingRow("Snippets", subtitle: "Every snippet as JSON", compact: true) {
                        StitchPillButton(
                            title: "Export\u{2026}", isDark: isDark, identifier: "flash.settings.export.snippets"
                        ) {
                            model.saveExport(.snippetsJson)
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow("Quicklinks", subtitle: "Every quicklink as JSON", compact: true) {
                        StitchPillButton(
                            title: "Export\u{2026}", isDark: isDark, identifier: "flash.settings.export.quicklinks"
                        ) {
                            model.saveExport(.quicklinksJson)
                        }
                    }
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        "Full Backup", subtitle: "Settings, snippets and quicklinks in one file", compact: true
                    ) {
                        StitchPillButton(
                            title: "Export\u{2026}", isDark: isDark, identifier: "flash.settings.export.backup"
                        ) {
                            model.saveExport(.backup)
                        }
                    }
                }

                StitchSettingsSection("Restore", isDark: isDark) {
                    StitchSettingRow(
                        "Restore Backup",
                        subtitle: "Flash saves a safety copy of your current data before applying it",
                        compact: true
                    ) {
                        StitchPillButton(
                            title: "Restore\u{2026}", isDark: isDark, identifier: "flash.settings.restore.backup"
                        ) {
                            model.pickRestoreBackup()
                        }
                    }
                }

                BackupSyncSectionsView(model: backupSync, isDark: isDark)

                if let status = model.statusMessage {
                    Text(status)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .padding(.horizontal, SettingsMetrics.cardPadH)
                        .accessibilityIdentifier("flash.settings.importExport.status")
                }
                if let error = model.errorMessage {
                    StitchSettingsNote(error: error, warning: nil)
                        .accessibilityIdentifier("flash.settings.importExport.error")
                }
            }
            .frame(maxWidth: SettingsMetrics.advancedMaxWidth)
            .frame(maxWidth: .infinity)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
        .accessibilityIdentifier("flash.settings.page.import-export")
        .sheet(item: $model.pendingImport) { pending in
            ImportPreviewSheet(pending: pending) {
                model.applyPendingImport()
            } cancel: {
                model.cancelPendingImport()
            }
        }
        .confirmationDialog(
            "Restore backup \u{201C}\(model.pendingRestore?.fileName ?? "")\u{201D}?",
            isPresented: Binding(
                get: { model.pendingRestore != nil },
                set: { if !$0 { model.cancelRestore() } }),
            titleVisibility: .visible
        ) {
            Button("Restore", role: .destructive) { model.confirmRestore() }
            Button("Cancel", role: .cancel) { model.cancelRestore() }
        } message: {
            Text("Flash will save an automatic safety copy of your current data first.")
        }
    }
}

struct ImportPreviewSheet: View {
    let pending: ImportExportModel.PendingImport
    let apply: () -> Void
    let cancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Import Preview").font(FlashTextStyle.sheetTitle)
            let c = pending.preview.counts
            Text(
                "New: \(c.added) · Duplicates: \(c.duplicates) · Without keyword: \(c.withoutKeyword) · Invalid: \(c.invalid) · Over cap: \(c.overCap)"
            )
            .font(FlashTextStyle.note)
            if c.keptPlaceholders > 0 || c.optionsIgnored > 0 {
                Text("Kept placeholders: \(c.keptPlaceholders) · Options ignored: \(c.optionsIgnored)")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            if pending.isMacTextReplacements {
                Text("Note: macOS Text Replacements remain active in System Settings unless you remove them there.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            List(Array(pending.preview.items.prefix(50).enumerated()), id: \.offset) { _, item in
                HStack {
                    Text(item.name)
                    Spacer()
                    if !item.keyword.isEmpty {
                        Text(item.keyword).font(FlashTextStyle.keyword)
                    }
                    Text(statusLabel(item.status))
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            .frame(minHeight: SettingsMetrics.listMinHeight)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: cancel)
                Button("Import", action: apply)
                    .keyboardShortcut(.defaultAction)
                    .disabled(c.added == 0 && c.withoutKeyword == 0)
                    .accessibilityIdentifier("flash.settings.import.apply")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: SettingsMetrics.sheetWidth)
    }

    private func statusLabel(_ status: ImportStatus) -> String {
        switch status {
        case .new: return "New"
        case .duplicate: return "Duplicate"
        case .withoutKeyword: return "No keyword"
        case .invalid: return "Invalid"
        case .overCap: return "Over cap"
        }
    }
}

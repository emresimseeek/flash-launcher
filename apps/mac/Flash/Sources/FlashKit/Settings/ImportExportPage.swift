import FlashCore
import SwiftUI

struct ImportExportPage: View {
    @Bindable var model: ImportExportModel

    var body: some View {
        SettingsPageLayout(title: "Import & Export") {
            Section("Import") {
                HStack {
                    Button("Import File…") { model.pickImportFile() }
                        .accessibilityIdentifier("flash.settings.import.file")
                    Button("Import Alfred Folder…") { model.importAlfredFolder() }
                        .accessibilityIdentifier("flash.settings.import.alfred")
                    Button("Import Espanso Folder…") { model.importEspansoFolder() }
                        .accessibilityIdentifier("flash.settings.import.espanso")
                    Button("Import TextExpander CSV…") { model.pickTextExpanderCSV() }
                        .accessibilityIdentifier("flash.settings.import.csv")
                }
                Text(
                    "Supports Raycast JSON, Flash backups, macOS Text Replacements (.plist), Alfred, Espanso, and TextExpander CSV."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            }
            Section("Export") {
                HStack {
                    Button("Export Snippets…") { model.saveExport(.snippetsJson) }
                        .accessibilityIdentifier("flash.settings.export.snippets")
                    Button("Export Quicklinks…") { model.saveExport(.quicklinksJson) }
                        .accessibilityIdentifier("flash.settings.export.quicklinks")
                    Button("Export Backup…") { model.saveExport(.backup) }
                        .accessibilityIdentifier("flash.settings.export.backup")
                }
            }
            Section("Restore") {
                Button("Restore Backup…") { model.pickRestoreBackup() }
                    .accessibilityIdentifier("flash.settings.restore.backup")
                Text("Flash saves an automatic pre-restore safety copy before applying a backup.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            if let status = model.statusMessage {
                Section {
                    Text(status)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .accessibilityIdentifier("flash.settings.importExport.status")
                }
            }
            if let error = model.errorMessage {
                Section {
                    ControlNote(error: error, warning: nil)
                        .accessibilityIdentifier("flash.settings.importExport.error")
                }
            }
        }
        .sheet(item: $model.pendingImport) { pending in
            ImportPreviewSheet(pending: pending) {
                model.applyPendingImport()
            } cancel: {
                model.cancelPendingImport()
            }
        }
        .confirmationDialog(
            "Restore backup “\(model.pendingRestore?.fileName ?? "")”?",
            isPresented: Binding(
                get: { model.pendingRestore != nil },
                set: { if !$0 { model.cancelRestore() } })
        ) {
            Button("Restore", role: .destructive) { model.confirmRestore() }
            Button("Cancel", role: .cancel) { model.cancelRestore() }
        } message: {
            Text("Flash will save an automatic safety copy of your current data first.")
        }
    }
}

private struct ImportPreviewSheet: View {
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

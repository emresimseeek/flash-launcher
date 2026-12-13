import FlashCore
import SwiftUI

struct EnableSyncSheet: View {
    var isE2eeEnabled = false
    let onTurnOn: () -> Void
    let onCancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Turn on sync?")
                .font(FlashTextStyle.heading)
            Text(
                isE2eeEnabled
                    ? "Your settings, aliases, hotkeys, pins, snippets, quicklinks and installed plugins go to your Flash account, up to 10 MB, and come back on every Mac you sign in to. Clipboard history, the file index, what you search and passwords never leave this Mac. End-to-end encryption is active: payloads are encrypted on this Mac before upload."
                    : "Your settings, aliases, hotkeys, pins, snippets, quicklinks and the list of plugins you installed go to your Flash account, up to 10 MB, and come back on every Mac you sign in to. Clipboard history, the file index, what you search and passwords never leave this Mac. Synced data is encrypted on our servers, and you can turn on client-side end-to-end encryption at any time."
            )
            .font(FlashTextStyle.body)
            .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel", action: onCancel)
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("flash.sync.enableCancel")
                Button("Turn On", action: onTurnOn)
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("flash.sync.enableConfirm")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: SettingsMetrics.sheetWidth)
    }
}

struct EraseSyncSheet: View {
    let onErase: () -> Void
    let onCancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Delete synced data?")
                .font(FlashTextStyle.heading)
            Text(
                "Delete everything synced to your account? Your other devices stop syncing and keep their own copies. Nothing on this Mac is deleted."
            )
            .font(FlashTextStyle.body)
            .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel", action: onCancel)
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("flash.sync.eraseCancel")
                Button("Delete Synced Data", role: .destructive, action: onErase)
                    .accessibilityIdentifier("flash.sync.eraseConfirm")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: SettingsMetrics.sheetWidth)
    }
}

struct SyncConflictsSheet: View {
    @Bindable var model: AccountModel

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Conflicting Items")
                .font(FlashTextStyle.heading)
            if model.syncConflicts.isEmpty {
                Text("No conflicting items.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            } else {
                List(model.syncConflicts) { item in
                    VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                        Text(Self.headerLine(for: item))
                            .font(FlashTextStyle.body)
                        if !item.preview.isEmpty {
                            Text(item.preview)
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .lineLimit(1)
                        }
                        HStack(spacing: SettingsMetrics.rowSpacing) {
                            Button("Restore") {
                                model.resolveConflict(id: item.id, action: .restore)
                            }
                            .accessibilityIdentifier("flash.sync.conflict.restore.\(item.id)")
                            Button("Delete", role: .destructive) {
                                model.resolveConflict(id: item.id, action: .delete)
                            }
                            .accessibilityIdentifier("flash.sync.conflict.delete.\(item.id)")
                        }
                    }
                }
                .frame(minHeight: SettingsMetrics.listMinHeight)
            }
            HStack {
                Spacer()
                Button("Done") { model.showingConflictsSheet = false }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("flash.sync.conflictsDone")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: SettingsMetrics.sheetWidth)
    }

    private static func headerLine(for item: SyncConflictRecord) -> String {
        let kindLabel: String =
            switch item.kind {
            case .setting: "Setting"
            case .pluginSettings: "Plugin setting"
            case .snippet: "Snippet"
            case .quicklink: "Quicklink"
            case .plugin: "Plugin"
            case .note: "Note"
            case .task: "Task"
            case .unknown: "Item"
            }
        let changed = Date(timeIntervalSince1970: TimeInterval(item.changedAt))
            .formatted(Date.FormatStyle(date: .abbreviated, time: .shortened))
        let kept = Date(timeIntervalSince1970: TimeInterval(item.keptUntil))
            .formatted(Date.FormatStyle(date: .abbreviated, time: .omitted))
        return "\(item.title) · \(kindLabel) · changed \(changed) · kept until \(kept)"
    }
}

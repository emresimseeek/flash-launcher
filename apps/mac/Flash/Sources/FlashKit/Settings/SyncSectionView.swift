import FlashCore
import SwiftUI

struct SyncSectionView: View {
    @Bindable var model: AccountModel

    var body: some View {
        Section("Sync") {
            Toggle(
                "Sync this Mac",
                isOn: Binding(
                    get: { model.isSyncEnabled },
                    set: { model.requestToggleSync($0) }
                )
            )
            .accessibilityIdentifier("flash.account.syncToggle")

            if model.isSyncEnabled {
                categoryToggles
                statusRows
                actionRows
            } else if let reason = AccountModel.syncReasonText(
                for: model.syncRecord.reason,
                hostStatus: model.syncRecord.hostStatus
            ) {
                Text(reason)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.account.syncReason")
            }
        }
        .sheet(isPresented: $model.showingEnableSyncSheet) {
            EnableSyncSheet(
                onTurnOn: { model.confirmEnableSync() },
                onCancel: { model.showingEnableSyncSheet = false }
            )
        }
        .sheet(isPresented: $model.showingConflictsSheet) {
            SyncConflictsSheet(model: model)
        }
        .sheet(isPresented: $model.showingEraseSyncSheet) {
            EraseSyncSheet(
                onErase: { model.confirmEraseSync() },
                onCancel: { model.showingEraseSyncSheet = false }
            )
        }
    }

    @ViewBuilder
    private var categoryToggles: some View {
        Toggle(
            "Settings and shortcuts",
            isOn: Binding(
                get: { model.isSyncSettingsEnabled },
                set: { model.setSyncCategory("sync.settings", $0) }
            )
        )
        .accessibilityIdentifier("flash.account.syncSettings")
        Toggle(
            "Snippets",
            isOn: Binding(
                get: { model.isSyncSnippetsEnabled },
                set: { model.setSyncCategory("sync.snippets", $0) }
            )
        )
        .accessibilityIdentifier("flash.account.syncSnippets")
        Toggle(
            "Quicklinks",
            isOn: Binding(
                get: { model.isSyncQuicklinksEnabled },
                set: { model.setSyncCategory("sync.quicklinks", $0) }
            )
        )
        .accessibilityIdentifier("flash.account.syncQuicklinks")
        Toggle(
            "Plugins and features",
            isOn: Binding(
                get: { model.isSyncPluginsEnabled },
                set: { model.setSyncCategory("sync.plugins", $0) }
            )
        )
        .accessibilityIdentifier("flash.account.syncPlugins")
    }

    @ViewBuilder
    private var statusRows: some View {
        Text(model.syncStatusText)
            .font(FlashTextStyle.body)
            .foregroundStyle(
                model.syncRecord.reason == .none ? FlashStyle.textPrimary : FlashStyle.statusDanger
            )
            .accessibilityIdentifier("flash.account.syncStatus")

        Text(model.syncUsageText)
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
            .accessibilityIdentifier("flash.account.syncUsage")

        if let tooLarge = model.syncTooLargeText {
            Text(tooLarge)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.statusDanger)
                .accessibilityIdentifier("flash.account.syncTooLarge")
        }

        Text("Changes made directly to your settings file sync automatically once saved.")
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
    }

    @ViewBuilder
    private var actionRows: some View {
        HStack(spacing: SettingsMetrics.rowSpacing) {
            Button("Sync Now") { model.syncNow() }
                .disabled(model.syncRecord.state == .syncing)
                .accessibilityIdentifier("flash.account.syncNow")

            if model.syncRecord.conflictsCount > 0 {
                Button("Conflicting Items (\(model.syncRecord.conflictsCount))…") {
                    model.openConflictsSheet()
                }
                .accessibilityIdentifier("flash.account.syncConflicts")
            }

            Spacer()

            Button("Delete Synced Data…", role: .destructive) {
                model.showingEraseSyncSheet = true
            }
            .accessibilityIdentifier("flash.account.syncErase")
        }
    }
}

private struct EnableSyncSheet: View {
    let onTurnOn: () -> Void
    let onCancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Turn on sync?")
                .font(FlashTextStyle.heading)
            Text(
                "Your settings, aliases, hotkeys, pins, snippets, quicklinks and the list of plugins you installed go to your Flash account, up to 10 MB, and come back on every Mac you sign in to. Clipboard history, the file index, what you search and passwords never leave this Mac. Synced data is encrypted on our servers, but it is not end-to-end encrypted."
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

private struct EraseSyncSheet: View {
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

private struct SyncConflictsSheet: View {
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

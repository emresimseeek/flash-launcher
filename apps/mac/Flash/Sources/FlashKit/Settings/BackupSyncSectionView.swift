import Foundation
import SwiftUI

/// Scheduled Encrypted Local Backups (`.flashbackup`) + BYO-Folder Sync sections embedded inside
/// Settings > Import & Export.
struct BackupSyncSectionsView: View {
    @Bindable var model: BackupSyncSettingsModel
    let isDark: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.cardGap) {
            encryptedBackupsSection
            byoFolderSyncSection
            if let status = model.statusMessage {
                Text(status)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .padding(.horizontal, SettingsMetrics.cardPadH)
                    .accessibilityIdentifier("flash.settings.backupSync.status")
            }
            if let error = model.errorMessage {
                StitchSettingsNote(error: error, warning: nil)
                    .accessibilityIdentifier("flash.settings.backupSync.error")
            }
        }
        .onAppear { model.reload() }
        .sheet(isPresented: $model.showingRestoreSheet) {
            EncryptedBackupRestoreSheet(model: model, isDark: isDark)
        }
        .sheet(isPresented: $model.showingByoConflictsSheet) {
            ByoSyncConflictsSheet(model: model)
        }
    }

    // MARK: Scheduled Encrypted Backups

    private var encryptedBackupsSection: some View {
        let state = model.backup
        return StitchSettingsSection("Scheduled Encrypted Backups (.flashbackup)", isDark: isDark) {
            StitchSettingRow(
                "Automatic Encrypted Backups",
                subtitle: "PBKDF2-SHA256 + ChaCha20-Poly1305 archives stored locally with rotation",
                compact: true
            ) {
                StitchToggle(
                    isOn: Binding(
                        get: { state?.enabled ?? false },
                        set: { model.setBackupEnabled($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.backup.enabled")
            }
            StitchDivider(isDark: isDark)
            StitchMenuPicker(
                "Schedule",
                subtitle: "How often Flash creates an automatic encrypted snapshot",
                options: BackupSyncSettingsModel.backupSchedules,
                selection: Binding(
                    get: { state?.schedule ?? "weekly" },
                    set: { model.setBackupSchedule($0) }),
                identifier: "flash.settings.backup.schedule"
            )
            .stitchRowInset()
            StitchDivider(isDark: isDark)
            StitchStepperRow(
                "Keep Recent Backups",
                subtitle: "Older scheduled snapshots are pruned automatically",
                valueLabel: "\(state?.keepLastN ?? 7)",
                value: Binding(
                    get: { state?.keepLastN ?? 7 },
                    set: { model.setBackupKeepLastN($0) }),
                in: BackupSyncSettingsModel.minKeepLastN...BackupSyncSettingsModel.maxKeepLastN,
                identifier: "flash.settings.backup.keepLastN"
            )
            .stitchRowInset()
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Skip While on Battery",
                subtitle: "Defer automatic snapshots until connected to power",
                compact: true
            ) {
                StitchToggle(
                    isOn: Binding(
                        get: { state?.skipOnBattery ?? true },
                        set: { model.setBackupSkipOnBattery($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.backup.skipOnBattery")
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Backup Folder",
                subtitle: state?.resolvedDirectory.isEmpty == false
                    ? (state?.resolvedDirectory ?? "")
                    : "Default Flash backups folder",
                compact: true
            ) {
                StitchPillButton(
                    title: "Choose Folder\u{2026}", isDark: isDark,
                    identifier: "flash.settings.backup.chooseFolder"
                ) {
                    model.pickBackupDirectory()
                }
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Encryption Passphrase",
                subtitle: state?.hasSavedPassphrase == true
                    ? "Saved in macOS Keychain (required to decrypt backups)"
                    : "Stored only in macOS Keychain; never written to config.toml or logs",
                compact: true
            ) {
                HStack(spacing: StudioMetrics.compactGap) {
                    SecureField("Passphrase", text: $model.passphraseInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                        .accessibilityIdentifier("flash.settings.backup.passphrase")
                    StitchPillButton(
                        title: "Save", isDark: isDark,
                        isDisabled: model.passphraseInput.isEmpty,
                        identifier: "flash.settings.backup.savePassphrase"
                    ) {
                        model.saveBackupPassphrase()
                    }
                    if state?.hasSavedPassphrase == true {
                        StitchPillButton(
                            title: "Clear", isDark: isDark,
                            identifier: "flash.settings.backup.clearPassphrase"
                        ) {
                            model.clearBackupPassphrase()
                        }
                    }
                }
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Create or Restore Snapshot",
                subtitle: backupStatusSubtitle(state),
                compact: true
            ) {
                HStack(spacing: StudioMetrics.compactGap) {
                    StitchPillButton(
                        title: "Backup Now", isDark: isDark, isDisabled: model.isBusy,
                        identifier: "flash.settings.backup.now"
                    ) {
                        _ = model.backupNow()
                    }
                    StitchPillButton(
                        title: "Restore .flashbackup\u{2026}", isDark: isDark,
                        identifier: "flash.settings.backup.restoreFile"
                    ) {
                        model.pickRestoreArchive()
                    }
                }
            }

            if !model.backups.isEmpty {
                ForEach(model.backups.prefix(5)) { entry in
                    StitchDivider(isDark: isDark)
                    StitchSettingRow(
                        entry.fileName,
                        subtitle:
                            "\(Self.formatTimestamp(entry.createdMs)) \u{00B7} \(entry.counts.snippets) snippets \u{00B7} \(entry.counts.quicklinks) quicklinks \u{00B7} \(entry.counts.notes) notes",
                        compact: true
                    ) {
                        StitchPillButton(
                            title: "Preview & Restore", isDark: isDark,
                            identifier: "flash.settings.backup.preview.\(entry.fileName)"
                        ) {
                            model.beginRestore(path: entry.path)
                        }
                    }
                }
            }
        }
    }

    // MARK: BYO-Folder Sync

    private var byoFolderSyncSection: some View {
        let state = model.byoSync
        return StitchSettingsSection("BYO-Folder Sync (Zero Cloud)", isDark: isDark) {
            StitchSettingRow(
                "Enable Local Folder Sync",
                subtitle: "Sync through iCloud Drive, Dropbox, Syncthing, or a Git folder with no Flash account",
                compact: true
            ) {
                StitchToggle(
                    isOn: Binding(
                        get: { state?.enabled ?? false },
                        set: { model.setByoEnabled($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.byoSync.enabled")
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Sync Folder",
                subtitle: state?.folder.isEmpty == false ? (state?.folder ?? "") : "No folder selected",
                compact: true
            ) {
                HStack(spacing: StudioMetrics.compactGap) {
                    StitchPillButton(
                        title: "Choose Folder\u{2026}", isDark: isDark,
                        identifier: "flash.settings.byoSync.chooseFolder"
                    ) {
                        model.pickByoFolder()
                    }
                    StitchPillButton(
                        title: "Sync Now", isDark: isDark,
                        isDisabled: (state?.folder.isEmpty ?? true) || model.isBusy,
                        identifier: "flash.settings.byoSync.syncNow"
                    ) {
                        _ = model.syncByoNow()
                    }
                }
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Auto-Watch Remote Changes",
                subtitle: state?.watching == true
                    ? "Watching folder for changes from other devices"
                    : "Automatically detect remote edits in the sync folder",
                compact: true
            ) {
                StitchToggle(
                    isOn: Binding(
                        get: { state?.autoWatch ?? true },
                        set: { model.setByoAutoWatch($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.byoSync.autoWatch")
            }
            StitchDivider(isDark: isDark)
            byoScopeRow("Settings", key: "settings", value: state?.settings ?? true)
            StitchDivider(isDark: isDark)
            byoScopeRow("Snippets", key: "snippets", value: state?.snippets ?? true)
            StitchDivider(isDark: isDark)
            byoScopeRow("Quicklinks", key: "quicklinks", value: state?.quicklinks ?? true)
            StitchDivider(isDark: isDark)
            byoScopeRow("Notes & Tasks", key: "notes", value: state?.notes ?? true)
            StitchDivider(isDark: isDark)
            byoScopeRow("Custom Themes", key: "themes", value: state?.themes ?? true)
            StitchDivider(isDark: isDark)
            byoScopeRow("Custom AI Commands", key: "ai_commands", value: state?.aiCommands ?? true)

            if let conflicts = state?.conflictsCount, conflicts > 0 {
                StitchDivider(isDark: isDark)
                StitchSettingRow(
                    "Sync Conflicts",
                    subtitle: "\(conflicts) preserved losing copy(ies) available for lossless restore",
                    compact: true
                ) {
                    StitchPillButton(
                        title: "Review (\(conflicts))\u{2026}", isDark: isDark,
                        identifier: "flash.settings.byoSync.conflicts"
                    ) {
                        model.loadByoConflicts()
                        model.showingByoConflictsSheet = true
                    }
                }
            }
        }
    }

    private func byoScopeRow(_ title: String, key: String, value: Bool) -> some View {
        StitchSettingRow(title, compact: true) {
            StitchToggle(
                isOn: Binding(get: { value }, set: { model.setByoScope(key, $0) }),
                isDark: isDark,
                identifier: "flash.settings.byoSync.scope.\(key)")
        }
    }

    private func backupStatusSubtitle(_ state: BackupStateDTO?) -> String {
        guard let state else { return "No encrypted backups yet" }
        if let lastMs = state.lastBackupMs, let name = state.lastFileName {
            return "Last: \(name) (\(Self.formatTimestamp(lastMs))) \u{00B7} \(state.backupCount) stored"
        }
        return "\(state.backupCount) encrypted snapshot(s) in folder"
    }

    private static func formatTimestamp(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: TimeInterval(ms) / 1000.0)
            .formatted(Date.FormatStyle(date: .abbreviated, time: .shortened))
    }
}

/// Passphrase prompt + decrypted preview + confirmation sheet for `.flashbackup` restore.
private struct EncryptedBackupRestoreSheet: View {
    @Bindable var model: BackupSyncSettingsModel
    let isDark: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Preview & Restore Encrypted Backup")
                .font(FlashTextStyle.sheetTitle)
                .foregroundStyle(FlashStyle.textPrimary)
            if let path = model.pendingArchivePath {
                Text(URL(fileURLWithPath: path).lastPathComponent)
                    .font(FlashTextStyle.keyword)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            SecureField("Enter backup passphrase", text: $model.restorePassphraseInput)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.settings.backup.restorePassphrase")

            if let preview = model.pendingPreview {
                VStack(alignment: .leading, spacing: StudioMetrics.compactGap) {
                    Text(
                        "Verified archive \u{00B7} \(preview.os) \u{00B7} Flash \(preview.appVersion)"
                    )
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.statusSuccess)
                    Text(
                        "Snippets: \(preview.counts.snippets) \u{00B7} Quicklinks: \(preview.counts.quicklinks) \u{00B7} Notes: \(preview.counts.notes) \u{00B7} Tasks: \(preview.counts.tasks) \u{00B7} Themes: \(preview.counts.themes)"
                    )
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    Text("Flash automatically writes a pre-restore safety copy of your current data first.")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }

            if let error = model.errorMessage {
                Text(error)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
            }

            HStack {
                Spacer()
                Button("Cancel") { model.cancelRestore() }
                    .keyboardShortcut(.cancelAction)
                Button("Decrypt Preview") {
                    _ = model.previewPendingRestore()
                }
                .disabled(model.restorePassphraseInput.isEmpty)
                .accessibilityIdentifier("flash.settings.backup.decryptPreview")
                if model.pendingPreview != nil {
                    Button("Restore Backup", role: .destructive) {
                        _ = model.confirmRestore()
                    }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("flash.settings.backup.confirmRestore")
                }
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: StudioMetrics.sheetMinWidth)
    }
}

private struct ByoSyncConflictsSheet: View {
    @Bindable var model: BackupSyncSettingsModel

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("BYO-Folder Sync Conflicts")
                .font(FlashTextStyle.heading)
            if model.byoConflicts.isEmpty {
                Text("No remaining conflicts.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            } else {
                List(model.byoConflicts) { conflict in
                    HStack {
                        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                            Text("\(conflict.kind) \u{00B7} \(conflict.itemId)")
                                .font(FlashTextStyle.body)
                            Text("Losing device: \(conflict.losingDeviceId)")
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                        Spacer()
                        Button("Restore") {
                            model.resolveByoConflict(id: conflict.conflictId, action: "restore")
                        }
                        Button("Dismiss", role: .destructive) {
                            model.resolveByoConflict(id: conflict.conflictId, action: "dismiss")
                        }
                    }
                }
                .frame(minHeight: SettingsMetrics.listMinHeight)
            }
            HStack {
                Spacer()
                Button("Done") { model.showingByoConflictsSheet = false }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: StudioMetrics.sheetMinWidth)
    }
}

/// Cloud Sync Client-Side End-to-End Encryption (E2EE) controls embedded cleanly in Settings > Account.
struct CloudSyncE2eeCard: View {
    @Bindable var model: BackupSyncSettingsModel
    let isDark: Bool

    var body: some View {
        let state = model.cloudE2ee
        let enabled = state?.enabled == true
        let hasKey = state?.hasLocalKey == true
        let keyMissing = (state?.keyMissingError == true) || (enabled && !hasKey)

        VStack(alignment: .leading, spacing: SettingsMetrics.cardPadV) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text("End-to-End Encryption (E2EE)")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text(
                        enabled
                            ? "Synced payloads are encrypted on this Mac before upload. Flash servers cannot read them."
                            : "Optional zero-knowledge encryption using a 256-bit Keychain key and Recovery Key."
                    )
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                if enabled, let fp = state?.keyFingerprint, !fp.isEmpty {
                    let badgeColor = keyMissing ? FlashStyle.statusDanger : FlashStyle.statusSuccess
                    let shape = RoundedRectangle(cornerRadius: StudioMetrics.badgeRadius, style: .continuous)
                    Text(keyMissing ? "Key Missing" : "Key \(fp)")
                        .font(FlashTextStyle.keyword)
                        .foregroundStyle(badgeColor)
                        .padding(.horizontal, StudioMetrics.badgePadH)
                        .padding(.vertical, StudioMetrics.badgePadV)
                        .background(
                            shape.fill(StudioColorCodec.statusPillFill(badgeColor))
                                .overlay(
                                    shape.strokeBorder(
                                        StudioColorCodec.statusPillBorder(badgeColor),
                                        lineWidth: PageMetrics.dividerWidth))
                        )
                        .accessibilityIdentifier("flash.sync.e2ee.fingerprint")
                }
            }

            if let recoveryKey = model.revealedRecoveryKey {
                VStack(alignment: .leading, spacing: StudioMetrics.compactGap) {
                    Text("Save this Recovery Key in a password manager — it is required to unlock new devices:")
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.statusWarning)
                    Text(recoveryKey)
                        .font(FlashTextStyle.keyword)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .textSelection(.enabled)
                        .padding(StudioMetrics.recoveryBoxPad)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: StudioMetrics.recoveryBoxRadius, style: .continuous)
                                .fill(StudioColorCodec.recoveryBoxFill(dark: isDark))
                        )
                        .accessibilityIdentifier("flash.sync.e2ee.recoveryKey")
                    HStack(spacing: StudioMetrics.compactGap) {
                        StitchPillButton(
                            title: "Copy Concealed", isDark: isDark,
                            identifier: "flash.sync.e2ee.copyRecoveryKey"
                        ) {
                            model.copyRevealedRecoveryKey()
                        }
                        StitchPillButton(
                            title: "I Saved It", isDark: isDark,
                            identifier: "flash.sync.e2ee.dismissRecoveryKey"
                        ) {
                            model.dismissRevealedRecoveryKey()
                        }
                    }
                }
            }

            HStack(spacing: SettingsMetrics.rowSpacing) {
                if !enabled {
                    StitchPillButton(
                        title: "Enable E2EE", isDark: isDark,
                        identifier: "flash.sync.e2ee.enable"
                    ) {
                        _ = model.enableE2ee()
                    }
                    StitchPillButton(
                        title: "Unlock with Recovery Key\u{2026}", isDark: isDark,
                        identifier: "flash.sync.e2ee.unlock"
                    ) {
                        model.showingUnlockE2eeSheet = true
                    }
                } else {
                    if keyMissing {
                        StitchInvertedButton(
                            title: "Unlock with Recovery Key", keycap: nil,
                            identifier: "flash.sync.e2ee.unlock"
                        ) {
                            model.showingUnlockE2eeSheet = true
                        }
                    } else {
                        StitchPillButton(
                            title: "Show Recovery Key", isDark: isDark,
                            identifier: "flash.sync.e2ee.exportKey"
                        ) {
                            _ = model.exportRecoveryKey()
                        }
                    }
                    Spacer(minLength: 0)
                    Button("Disable E2EE\u{2026}") {
                        model.showingDisableE2eeConfirm = true
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .accessibilityIdentifier("flash.sync.e2ee.disable")
                }
            }

            if let error = model.errorMessage {
                Text(error)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.statusDanger)
            } else if let status = model.statusMessage {
                Text(status)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .padding(SettingsMetrics.cardPadH)
        .onAppear { model.reload() }
        .sheet(isPresented: $model.showingUnlockE2eeSheet) {
            UnlockE2eeSheet(model: model, isDark: isDark)
        }
        .confirmationDialog(
            "Disable Cloud Sync end-to-end encryption?",
            isPresented: $model.showingDisableE2eeConfirm,
            titleVisibility: .visible
        ) {
            Button("Disable E2EE", role: .destructive) { model.disableE2ee(deleteKey: false) }
            Button("Disable & Remove Local Key", role: .destructive) { model.disableE2ee(deleteKey: true) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Future synced changes will no longer be encrypted client-side on this Mac.")
        }
    }
}

private struct UnlockE2eeSheet: View {
    @Bindable var model: BackupSyncSettingsModel
    let isDark: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Unlock Encrypted Cloud Sync")
                .font(FlashTextStyle.sheetTitle)
            Text("Enter your FLSH-\u{2026} Recovery Key to store the master key in this Mac\u{2019}s Keychain.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            SecureField("FLSH-XXXX-XXXX-\u{2026}", text: $model.unlockRecoveryKeyInput)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .accessibilityIdentifier("flash.sync.e2ee.unlockInput")
            if let error = model.errorMessage {
                Text(error)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
            }
            HStack {
                Spacer()
                Button("Cancel") {
                    model.unlockRecoveryKeyInput = ""
                    model.showingUnlockE2eeSheet = false
                }
                .keyboardShortcut(.cancelAction)
                Button("Unlock") {
                    _ = model.unlockE2ee()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(model.unlockRecoveryKeyInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .accessibilityIdentifier("flash.sync.e2ee.unlockConfirm")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: StudioMetrics.sheetMinWidth)
    }
}

import AppKit
import FlashCore
import Foundation
import Observation
import UniformTypeIdentifiers

/// View model for Scheduled Encrypted Backups (`.flashbackup`), BYO-Folder Sync, and Cloud Sync E2EE.
///
/// Privacy invariant: passphrases and recovery keys are kept only in transient in-memory fields,
/// wiped immediately after dispatch, copied only via concealed/transient pasteboard writes, and
/// NEVER logged.
@MainActor
@Observable
public final class BackupSyncSettingsModel {
    public static let backupSchedules: [(value: String, label: String)] = [
        ("off", "Off"),
        ("daily", "Daily"),
        ("weekly", "Weekly"),
        ("monthly", "Monthly"),
    ]

    public static let minKeepLastN = 1
    public static let maxKeepLastN = 50

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let copyTransient: AccountModel.TransientCopy
    @ObservationIgnored public var onDataRestored: (@MainActor () -> Void)?
    @ObservationIgnored public var onStudioChanged: (@MainActor () -> Void)?

    // MARK: Scheduled Encrypted Backups
    public private(set) var backup: BackupStateDTO?
    public private(set) var backups: [BackupFileInfoDTO] = []
    public var passphraseInput: String = ""
    public var restorePassphraseInput: String = ""
    public var pendingArchivePath: String?
    public private(set) var pendingPreview: BackupPreviewSummaryDTO?
    public var showingRestoreSheet: Bool = false

    // MARK: BYO-Folder Sync
    public private(set) var byoSync: ByoSyncStateDTO?
    public private(set) var byoConflicts: [ByoConflictRecordDTO] = []
    public var showingByoConflictsSheet: Bool = false

    // MARK: Cloud Sync E2EE
    public private(set) var cloudE2ee: CloudE2eeStateDTO?
    public var revealedRecoveryKey: String?
    public var unlockRecoveryKeyInput: String = ""
    public var showingUnlockE2eeSheet: Bool = false
    public var showingDisableE2eeConfirm: Bool = false

    public var statusMessage: String?
    public var errorMessage: String?
    public var isBusy: Bool = false
    @ObservationIgnored private var hasLoaded = false

    public init(
        core: CoreClient,
        copyTransient: @escaping AccountModel.TransientCopy = BackupSyncSettingsModel.liveCopyConcealed,
        deferLoad: Bool = false
    ) {
        self.core = core
        self.copyTransient = copyTransient
        if !deferLoad {
            reload()
        }
    }

    public func ensureLoaded() {
        guard !hasLoaded else { return }
        reload()
    }

    public func detach() {
        passphraseInput = ""
        restorePassphraseInput = ""
        revealedRecoveryKey = nil
        unlockRecoveryKeyInput = ""
        pendingArchivePath = nil
        pendingPreview = nil
        core = UnavailableCore()
    }

    public func reload() {
        hasLoaded = true
        guard let snap = StudioJSON.state(from: core) else { return }
        backup = snap.backup
        byoSync = snap.byoSync
        cloudE2ee = snap.cloudE2ee
        reloadBackupsList()
        if snap.byoSync.conflictsCount > 0 || showingByoConflictsSheet {
            loadByoConflicts()
        } else {
            byoConflicts = []
        }
    }

    // MARK: Scheduled Encrypted Backups

    public func reloadBackupsList() {
        guard let raw = try? core.studioCommandJSON(StudioJSON.command("backup_list")),
            let reply = StudioJSON.decode(BackupListReplyDTO.self, raw)
        else {
            return
        }
        backups = reply.backups
    }

    public func setBackupEnabled(_ enabled: Bool) {
        writeSetting("backup.enabled", enabled ? "true" : "false")
    }

    public func setBackupSchedule(_ schedule: String) {
        writeSetting("backup.schedule", SettingsModel.tomlString(schedule))
    }

    public func setBackupKeepLastN(_ count: Int) {
        let clamped = min(max(count, Self.minKeepLastN), Self.maxKeepLastN)
        writeSetting("backup.keep_last_n", "\(clamped)")
    }

    public func setBackupSkipOnBattery(_ skip: Bool) {
        writeSetting("backup.skip_on_battery", skip ? "true" : "false")
    }

    public func setBackupDirectory(_ path: String) {
        writeSetting("backup.directory", SettingsModel.tomlString(path))
    }

    public func pickBackupDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url {
            setBackupDirectory(url.path(percentEncoded: false))
        }
    }

    @discardableResult
    public func saveBackupPassphrase(_ explicit: String? = nil) -> Bool {
        errorMessage = nil
        statusMessage = nil
        let secret = explicit ?? passphraseInput
        guard !secret.isEmpty else {
            errorMessage = "Enter a passphrase first"
            return false
        }
        do {
            _ = try core.studioCommandJSON(
                StudioJSON.command("backup_set_passphrase", ["passphrase": secret]))
            passphraseInput = ""
            reload()
            statusMessage = "Saved backup passphrase in Keychain"
            onStudioChanged?()
            return true
        } catch {
            errorMessage = error.message
            return false
        }
    }

    public func clearBackupPassphrase() {
        errorMessage = nil
        statusMessage = nil
        do {
            _ = try core.studioCommandJSON(StudioJSON.command("backup_clear_passphrase"))
            passphraseInput = ""
            reload()
            statusMessage = "Cleared saved backup passphrase from Keychain"
            onStudioChanged?()
        } catch {
            errorMessage = error.message
        }
    }

    @discardableResult
    public func backupNow(passphrase explicit: String? = nil, directory: String? = nil) -> BackupNowReplyDTO? {
        errorMessage = nil
        statusMessage = nil
        var fields: [String: Any] = [:]
        let candidate = explicit ?? passphraseInput
        if !candidate.isEmpty {
            fields["passphrase"] = candidate
        }
        if let directory, !directory.isEmpty {
            fields["directory"] = directory
        }
        isBusy = true
        defer { isBusy = false }
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("backup_now", fields))
            passphraseInput = ""
            guard let reply = StudioJSON.decode(BackupNowReplyDTO.self, raw) else {
                errorMessage = "Unexpected encrypted backup response"
                return nil
            }
            reload()
            statusMessage =
                "Encrypted backup saved: \(reply.fileName) (\(reply.counts.snippets) snippets, \(reply.counts.quicklinks) quicklinks, \(reply.counts.notes) notes)"
            onStudioChanged?()
            return reply
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    public func beginRestore(path: String) {
        errorMessage = nil
        statusMessage = nil
        restorePassphraseInput = ""
        pendingArchivePath = path
        pendingPreview = nil
        showingRestoreSheet = true
    }

    public func pickRestoreArchive() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [
            UTType(filenameExtension: "flashbackup") ?? .json,
            .json,
        ]
        if panel.runModal() == .OK, let url = panel.url {
            beginRestore(path: url.path(percentEncoded: false))
        }
    }

    @discardableResult
    public func previewPendingRestore(passphrase explicit: String? = nil) -> BackupPreviewSummaryDTO? {
        errorMessage = nil
        guard let path = pendingArchivePath else {
            errorMessage = "No backup file selected"
            return nil
        }
        let secret = explicit ?? restorePassphraseInput
        guard !secret.isEmpty else {
            errorMessage = "Enter the backup passphrase"
            return nil
        }
        do {
            let raw = try core.studioCommandJSON(
                StudioJSON.command("backup_preview", ["path": path, "passphrase": secret]))
            guard let reply = StudioJSON.decode(BackupPreviewReplyDTO.self, raw) else {
                errorMessage = "Could not decode backup preview"
                return nil
            }
            pendingPreview = reply.preview
            return reply.preview
        } catch {
            pendingPreview = nil
            errorMessage = error.message
            return nil
        }
    }

    @discardableResult
    public func confirmRestore(passphrase explicit: String? = nil) -> BackupRestoreReplyDTO? {
        errorMessage = nil
        statusMessage = nil
        guard let path = pendingArchivePath else {
            errorMessage = "No backup file selected"
            return nil
        }
        let secret = explicit ?? restorePassphraseInput
        guard !secret.isEmpty else {
            errorMessage = "Enter the backup passphrase"
            return nil
        }
        isBusy = true
        defer { isBusy = false }
        do {
            let raw = try core.studioCommandJSON(
                StudioJSON.command("backup_restore", ["path": path, "passphrase": secret]))
            restorePassphraseInput = ""
            guard let reply = StudioJSON.decode(BackupRestoreReplyDTO.self, raw) else {
                errorMessage = "Unexpected restore response"
                return nil
            }
            showingRestoreSheet = false
            pendingArchivePath = nil
            pendingPreview = nil
            reload()
            statusMessage =
                "Restored encrypted backup (\(reply.restored.counts.snippets) snippets, \(reply.restored.counts.quicklinks) quicklinks, \(reply.restored.counts.notes) notes)"
            onDataRestored?()
            onStudioChanged?()
            return reply
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    public func cancelRestore() {
        restorePassphraseInput = ""
        pendingArchivePath = nil
        pendingPreview = nil
        showingRestoreSheet = false
    }

    // MARK: BYO-Folder Sync

    public func setByoEnabled(_ enabled: Bool) {
        writeSetting("byo_sync.enabled", enabled ? "true" : "false")
    }

    public func setByoAutoWatch(_ enabled: Bool) {
        writeSetting("byo_sync.auto_watch", enabled ? "true" : "false")
    }

    public func setByoScope(_ key: String, _ enabled: Bool) {
        writeSetting("byo_sync.\(key)", enabled ? "true" : "false")
    }

    @discardableResult
    public func setByoFolder(_ folder: String, enabled: Bool? = nil) -> Bool {
        errorMessage = nil
        statusMessage = nil
        var fields: [String: Any] = ["folder": folder]
        if let enabled {
            fields["enabled"] = enabled
        }
        do {
            _ = try core.studioCommandJSON(StudioJSON.command("byo_sync_set_folder", fields))
            reload()
            statusMessage = folder.isEmpty ? "Cleared BYO sync folder" : "Updated BYO sync folder"
            onStudioChanged?()
            return true
        } catch {
            errorMessage = error.message
            return false
        }
    }

    public func pickByoFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.allowsMultipleSelection = false
        panel.message = "Choose a folder synced by iCloud Drive, Dropbox, Syncthing, or Git"
        if panel.runModal() == .OK, let url = panel.url {
            _ = setByoFolder(url.path(percentEncoded: false), enabled: true)
        }
    }

    @discardableResult
    public func syncByoNow() -> ByoSyncNowReplyDTO? {
        errorMessage = nil
        statusMessage = nil
        isBusy = true
        defer { isBusy = false }
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("byo_sync_now"))
            guard let reply = StudioJSON.decode(ByoSyncNowReplyDTO.self, raw) else {
                errorMessage = "Unexpected BYO sync response"
                return nil
            }
            reload()
            statusMessage =
                "Folder sync complete: pushed \(reply.pushed), pulled \(reply.pulled), conflicts \(reply.conflictsTotal)"
            onStudioChanged?()
            return reply
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    public func loadByoConflicts() {
        guard let raw = try? core.studioCommandJSON(StudioJSON.command("byo_sync_conflicts")),
            let reply = StudioJSON.decode(ByoConflictsReplyDTO.self, raw)
        else {
            return
        }
        byoConflicts = reply.conflicts
    }

    public func resolveByoConflict(id: String, action: String) {
        errorMessage = nil
        do {
            _ = try core.studioCommandJSON(
                StudioJSON.command("byo_sync_resolve_conflict", ["conflict_id": id, "action": action]))
            loadByoConflicts()
            reload()
            onStudioChanged?()
        } catch {
            errorMessage = error.message
        }
    }

    // MARK: Cloud Sync E2EE

    @discardableResult
    public func enableE2ee() -> CloudE2eeEnableReplyDTO? {
        errorMessage = nil
        statusMessage = nil
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("e2ee_enable"))
            guard let reply = StudioJSON.decode(CloudE2eeEnableReplyDTO.self, raw) else {
                errorMessage = "Unexpected E2EE setup response"
                return nil
            }
            revealedRecoveryKey = reply.recoveryKey
            reload()
            statusMessage = "End-to-end encryption enabled (Key \(reply.keyFingerprint))"
            onStudioChanged?()
            return reply
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    @discardableResult
    public func exportRecoveryKey() -> CloudE2eeExportReplyDTO? {
        errorMessage = nil
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("e2ee_export_recovery_key"))
            guard let reply = StudioJSON.decode(CloudE2eeExportReplyDTO.self, raw) else {
                errorMessage = "Could not load recovery key"
                return nil
            }
            revealedRecoveryKey = reply.recoveryKey
            return reply
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    /// Writes a secret to the pasteboard marked as concealed, transient, and Flash-owned with
    /// `.currentHostOnly` so neither Flash clipboard history, Universal Clipboard, nor third-party
    /// clipboard managers record it.
    public static func liveCopyConcealed(_ text: String) {
        let pb = NSPasteboard.general
        pb.prepareForNewContents(with: .currentHostOnly)
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.transient))
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.concealed))
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.own))
        pb.writeObjects([item])
    }

    public func copyRevealedRecoveryKey() {
        guard let key = revealedRecoveryKey, !key.isEmpty else { return }
        copyTransient(key)
        statusMessage = "Copied Recovery Key transiently (skipped clipboard history)"
    }

    public func dismissRevealedRecoveryKey() {
        revealedRecoveryKey = nil
    }

    @discardableResult
    public func unlockE2ee(recoveryKey explicit: String? = nil) -> CloudE2eeUnlockReplyDTO? {
        errorMessage = nil
        statusMessage = nil
        let key = (explicit ?? unlockRecoveryKeyInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else {
            errorMessage = "Enter your FLSH-\u{2026} Recovery Key"
            return nil
        }
        do {
            let raw = try core.studioCommandJSON(
                StudioJSON.command("e2ee_unlock_with_recovery_key", ["recovery_key": key]))
            unlockRecoveryKeyInput = ""
            guard let reply = StudioJSON.decode(CloudE2eeUnlockReplyDTO.self, raw) else {
                errorMessage = "Unexpected E2EE unlock response"
                return nil
            }
            showingUnlockE2eeSheet = false
            reload()
            statusMessage = "Unlocked encrypted Cloud Sync (Key \(reply.keyFingerprint))"
            onStudioChanged?()
            return reply
        } catch {
            errorMessage = error.message
            return nil
        }
    }

    public func disableE2ee(deleteKey: Bool = false) {
        errorMessage = nil
        statusMessage = nil
        do {
            _ = try core.studioCommandJSON(
                StudioJSON.command("e2ee_disable", ["delete_key": deleteKey]))
            revealedRecoveryKey = nil
            showingDisableE2eeConfirm = false
            reload()
            statusMessage = "Disabled Cloud Sync end-to-end encryption"
            onStudioChanged?()
        } catch {
            errorMessage = error.message
        }
    }

    // MARK: Helpers

    private func writeSetting(_ key: String, _ fragment: String) {
        errorMessage = nil
        do {
            try core.setSetting(key, fragment)
            reload()
            onStudioChanged?()
        } catch {
            errorMessage = error.message
        }
    }
}

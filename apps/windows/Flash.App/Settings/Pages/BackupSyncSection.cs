using System.Globalization;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Settings → Advanced sections for Milestone M7:
/// Scheduled Encrypted Backups (<c>.flashbackup</c>), BYO-Folder Sync (zero-cloud local folder),
/// and Cloud Sync Client-Side E2EE (Recovery Key management).
/// </summary>
internal static class BackupSyncSection
{
    /// <summary>Scheduled Encrypted Local Backups card (<c>[backup]</c>).</summary>
    public static UIElement EncryptedBackupsCard(
        BackupSyncPageModel model,
        Func<Task<string?>>? pickFolder)
    {
        var b = model.Backup;
        var rows = new List<UIElement>
        {
            Row("Scheduled encrypted backups",
                Switch(b.Enabled, "Scheduled encrypted backups", model.SetBackupEnabled, "flash.settings.backup.enabled"),
                Note("Creates PBKDF2-HMAC-SHA256 + ChaCha20-Poly1305 .flashbackup archives locally. Passphrases stay in Windows Credential Manager.")),
            Row("Schedule",
                Choices("backupSchedule", StudioValues.BackupSchedules, b.Schedule, v => _ = model.SetBackupSchedule(v), "flash.settings.backup.schedule")),
            Row("Skip while on battery",
                Switch(b.SkipOnBattery, "Skip while on battery", model.SetBackupSkipOnBattery, "flash.settings.backup.skip-battery"),
                Note(b.OnBattery ? "Currently on battery power." : "Currently on AC power.")),
        };

        var keepField = Field(b.KeepLastN.ToString(CultureInfo.InvariantCulture), "1–50", "flash.settings.backup.keep");
        rows.Add(Row("Keep last N backups", Buttons(
            keepField,
            Button("Save Retention", () =>
            {
                if (int.TryParse(keepField.Text.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var n))
                {
                    _ = model.SetBackupKeepLastN(n);
                }
            }, automationId: "flash.settings.backup.keep-save"))));

        var dirField = Field(b.Directory, b.ResolvedDirectory, "flash.settings.backup.directory");
        var dirButtons = new List<UIElement>
        {
            Button("Save Folder", () => _ = model.SetBackupDirectory(dirField.Text), automationId: "flash.settings.backup.dir-save"),
        };
        if (pickFolder is not null)
        {
            dirButtons.Add(Button("Browse…", async () =>
            {
                if (await pickFolder() is { Length: > 0 } picked)
                {
                    _ = model.SetBackupDirectory(picked);
                }
            }, automationId: "flash.settings.backup.dir-browse"));
        }
        rows.Add(StackedRow("Backup folder",
            Note(string.IsNullOrEmpty(b.ResolvedDirectory) ? "Default: <data_dir>/backups/scheduled" : $"Effective folder: {b.ResolvedDirectory}"),
            FieldWithActions(dirField, dirButtons.ToArray())));

        var passBox = SecretField("Enter backup passphrase (8+ characters)", "flash.settings.backup.passphrase");
        var passButtons = new List<UIElement>
        {
            Button("Save Passphrase", () =>
            {
                if (model.SaveBackupPassphrase(passBox.Password))
                {
                    passBox.Password = "";
                }
            }, automationId: "flash.settings.backup.passphrase-save"),
        };
        if (b.HasSavedPassphrase)
        {
            passButtons.Add(Button("Clear Saved", () => _ = model.ClearBackupPassphrase(), automationId: "flash.settings.backup.passphrase-clear"));
        }
        rows.Add(StackedRow("Backup passphrase",
            model.ErrorOf("backup_passphrase") is { } passErr
                ? Error(passErr)
                : Note(b.HasSavedPassphrase
                    ? "Passphrase saved in Windows Credential Manager."
                    : "No saved passphrase yet. Enter one to save for scheduled backups or run a manual snapshot."),
            FieldWithActions(passBox, passButtons.ToArray())));

        rows.Add(Row("Manual encrypted snapshot",
            Button("Backup Now", () =>
            {
                var oneShot = string.IsNullOrEmpty(passBox.Password) ? null : passBox.Password;
                _ = model.BackupNow(oneShot);
            }, primary: true, automationId: "flash.settings.backup.now"),
            model.ErrorOf("backup") is { } backupErr
                ? Error(backupErr)
                : Note(BackupStatusNote(b, model.LastLine))));

        var restorePassBox = SecretField("Passphrase to preview or restore", "flash.settings.backup.restore-passphrase");
        rows.Add(Row("Decrypt passphrase", restorePassBox,
            model.ErrorOf("backup_restore") is { } restoreErr
                ? Error(restoreErr)
                : model.LastPreview is { } preview
                    ? Note($"Preview verified ({preview.Os}, v{preview.AppVersion}): {StudioValues.CountsSummary(preview.Counts)}")
                    : Note("Enter the archive passphrase, then click Preview or Restore on a backup below.")));

        if (model.Backups.Count == 0)
        {
            rows.Add(Row("Saved encrypted backups", Note("None found")));
        }
        else
        {
            foreach (var file in model.Backups.Take(6))
            {
                var path = file.Path;
                rows.Add(Row(file.FileName, Buttons(
                    Button("Preview", () => _ = model.PreviewBackup(path, restorePassBox.Password), automationId: $"flash.settings.backup.preview.{file.FileName}"),
                    Button("Restore", () => _ = model.RestoreBackup(path, restorePassBox.Password), automationId: $"flash.settings.backup.restore.{file.FileName}")),
                    Note($"{file.Os} · v{file.AppVersion} · {StudioValues.CountsSummary(file.Counts)}")));
            }
        }

        return Card(rows.ToArray());
    }

    /// <summary>Zero-cloud BYO-Folder Sync card (<c>[byo_sync]</c>).</summary>
    public static UIElement ByoFolderSyncCard(
        BackupSyncPageModel model,
        Func<Task<string?>>? pickFolder)
    {
        var s = model.ByoSync;
        var folderField = Field(s.Folder, "OneDrive, Dropbox, Syncthing, or local Git folder", "flash.settings.byo.folder");
        var folderButtons = new List<UIElement>
        {
            Button("Set Folder", () => _ = model.SetByoFolder(folderField.Text, enabled: true), automationId: "flash.settings.byo.set-folder"),
        };
        if (pickFolder is not null)
        {
            folderButtons.Add(Button("Browse…", async () =>
            {
                if (await pickFolder() is { Length: > 0 } picked)
                {
                    _ = model.SetByoFolder(picked, enabled: true);
                }
            }, automationId: "flash.settings.byo.browse"));
        }

        var rows = new List<UIElement>
        {
            Row("Enable BYO-Folder Sync",
                Switch(s.Enabled, "Enable BYO-Folder Sync", model.SetByoEnabled, "flash.settings.byo.enabled"),
                Note("Zero-cloud sync through any user-chosen folder with Last-Write-Wins merging and lossless conflict copies.")),
            StackedRow("Sync folder",
                model.ErrorOf("byo_sync") is { } err
                    ? Error(err)
                    : Note(s.Watching
                        ? $"Watching folder · Device {s.DeviceId}"
                        : string.IsNullOrEmpty(s.Folder)
                            ? "No sync folder configured yet."
                            : $"Configured · Device {s.DeviceId}"),
                FieldWithActions(folderField, folderButtons.ToArray())),
            Row("Watch folder automatically",
                Switch(s.AutoWatch, "Watch folder automatically", model.SetByoAutoWatch, "flash.settings.byo.auto-watch")),
            Row("Sync settings", Switch(s.Settings, "Sync settings", on => model.SetByoScope("settings", on), "flash.settings.byo.scope-settings")),
            Row("Sync snippets", Switch(s.Snippets, "Sync snippets", on => model.SetByoScope("snippets", on), "flash.settings.byo.scope-snippets")),
            Row("Sync quicklinks", Switch(s.Quicklinks, "Sync quicklinks", on => model.SetByoScope("quicklinks", on), "flash.settings.byo.scope-quicklinks")),
            Row("Sync notes & tasks", Switch(s.Notes, "Sync notes & tasks", on => model.SetByoScope("notes", on), "flash.settings.byo.scope-notes")),
            Row("Sync custom themes", Switch(s.Themes, "Sync custom themes", on => model.SetByoScope("themes", on), "flash.settings.byo.scope-themes")),
            Row("Sync AI commands", Switch(s.AiCommands, "Sync AI commands", on => model.SetByoScope("ai_commands", on), "flash.settings.byo.scope-ai")),
            Row("Manual sync",
                Button("Sync Folder Now", () => _ = model.ByoSyncNow(), primary: s.Enabled, automationId: "flash.settings.byo.sync-now"),
                Note(s.ConflictsCount > 0
                    ? $"{s.ConflictsCount} conflict copy{(s.ConflictsCount == 1 ? "" : " copies")} preserved below."
                    : (model.LastLine ?? "Pushes local changes and merges remote items atomically."))),
        };

        foreach (var conflict in model.ByoConflicts)
        {
            var id = conflict.ConflictId;
            rows.Add(Row($"Conflict: {conflict.Kind}/{conflict.ItemId}", Buttons(
                Button("Restore Copy", () => _ = model.ResolveByoConflict(id, "restore"), automationId: $"flash.settings.byo.conflict.restore.{id}"),
                Button("Discard", () => _ = model.ResolveByoConflict(id, "dismiss"), automationId: $"flash.settings.byo.conflict.dismiss.{id}")),
                Note($"Losing device {conflict.LosingDeviceId} vs winner {conflict.WinningDeviceId}")));
        }

        return Card(rows.ToArray());
    }

    /// <summary>Cloud Sync Client-Side E2EE card (<c>[sync_e2ee]</c>).</summary>
    public static UIElement CloudE2eeCard(BackupSyncPageModel model)
    {
        var e = model.CloudE2ee;
        var rows = new List<UIElement>
        {
            Row("Client-side encryption status",
                Buttons(
                    e.Enabled
                        ? Button("Disable E2EE", () => _ = model.DisableE2ee(deleteKey: false), automationId: "flash.settings.e2ee.disable")
                        : Button("Enable E2EE", () => _ = model.EnableE2ee(), primary: true, automationId: "flash.settings.e2ee.enable"),
                    Button("Show Recovery Key", () => _ = model.ExportRecoveryKey(), automationId: "flash.settings.e2ee.export")),
                model.ErrorOf("e2ee") is { } err
                    ? Error(err)
                    : e.KeyMissingError
                        ? Warning(StudioValues.E2eeSummary(e))
                        : Note(StudioValues.E2eeSummary(e))),
        };

        if (!string.IsNullOrEmpty(model.DisplayedRecoveryKey))
        {
            var keyBox = Field(model.DisplayedRecoveryKey, "Recovery Key", "flash.settings.e2ee.recovery-key-display");
            keyBox.IsReadOnly = true;
            rows.Add(StackedRow("Recovery Key (save securely)",
                Warning("Store this Recovery Key offline (e.g. in your password manager). Flash Cloud never sees your key and cannot recover encrypted data without it."),
                FieldWithActions(
                    keyBox,
                    Button("Copy Key", model.CopyDisplayedRecoveryKey, primary: true, automationId: "flash.settings.e2ee.copy-key"),
                    Button("Hide", model.ClearDisplayedRecoveryKey, automationId: "flash.settings.e2ee.hide-key"))));
        }

        var unlockBox = SecretField("FLSH-XXXX-XXXX-…", "flash.settings.e2ee.unlock-input");
        rows.Add(StackedRow("Unlock on this device",
            Note("Paste your Crockford Base32 Recovery Key to restore your 256-bit Master Key into Windows Credential Manager."),
            FieldWithActions(
                unlockBox,
                Button("Unlock with Recovery Key", () =>
                {
                    if (model.UnlockE2ee(unlockBox.Password))
                    {
                        unlockBox.Password = "";
                    }
                }, automationId: "flash.settings.e2ee.unlock"))));

        return Card(rows.ToArray());
    }

    private static PasswordBox SecretField(string placeholder, string automationId)
    {
        var box = new PasswordBox
        {
            PlaceholderText = placeholder,
            Padding = new Thickness(SettingsLayout.FieldPadding),
            BorderThickness = new Thickness(SettingsLayout.Border),
            MinWidth = FlashTokens.Settings.ControlMinWidth,
            Height = FlashTokens.Settings.ControlHeight,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(box, placeholder);
        AutomationProperties.SetAutomationId(box, automationId);
        return box;
    }

    private static string BackupStatusNote(BackupState b, string? lastLine)
    {
        if (!string.IsNullOrWhiteSpace(lastLine))
        {
            return lastLine;
        }
        if (b.BackupCount == 0)
        {
            return "No encrypted backups created yet.";
        }
        var latest = string.IsNullOrEmpty(b.LastFileName) ? "" : $" · Latest: {b.LastFileName}";
        return $"{b.BackupCount} encrypted backup{(b.BackupCount == 1 ? "" : "s")} stored{latest}";
    }
}

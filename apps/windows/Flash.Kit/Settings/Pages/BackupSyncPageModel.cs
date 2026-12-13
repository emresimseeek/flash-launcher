using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings model for Scheduled Encrypted Backups (<c>[backup]</c>), BYO-Folder Sync (<c>[byo_sync]</c>),
/// and Cloud Sync Client-Side E2EE (<c>[sync_e2ee]</c>).
/// Passphrases and recovery keys are never written to <c>config.toml</c>, never logged, and cleared on dispose.
/// </summary>
public sealed class BackupSyncPageModel : PageModel
{
    /// <summary>Core settings sections that trigger a reload of this model.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["backup", "byo_sync", "sync_e2ee"];

    private readonly StudioController _studio;

    /// <summary>Creates a Backup &amp; Sync settings model over the core and optional app services.</summary>
    public BackupSyncPageModel(ICoreClient core, SettingsServices? services = null) : base(core)
    {
        var copy = services?.CopyText ?? (_ => { });
        var copyConcealed = services?.CopyConcealed ?? copy;
        _studio = services?.Studio
            ?? new StudioController(new CoreStudio(core), new SettingsStudioHost(copy, copyConcealed), line => LastLine = line);
    }

    /// <summary>Latest redacted scheduled encrypted backup state.</summary>
    public BackupState Backup { get; private set; } = new();

    /// <summary>Latest listed encrypted <c>.flashbackup</c> files.</summary>
    public IReadOnlyList<BackupFileInfo> Backups { get; private set; } = [];

    /// <summary>Latest decrypted preview summary, if the user clicked Preview.</summary>
    public BackupPreviewSummary? LastPreview { get; private set; }

    /// <summary>Latest BYO-Folder Sync state.</summary>
    public ByoSyncState ByoSync { get; private set; } = new();

    /// <summary>Latest preserved BYO-Folder Sync conflicts.</summary>
    public IReadOnlyList<ByoConflictRecord> ByoConflicts { get; private set; } = [];

    /// <summary>Latest redacted Cloud Sync E2EE state.</summary>
    public CloudE2eeState CloudE2ee { get; private set; } = new();

    /// <summary>Transient Recovery Key displayed once after enable/export; cleared on hide or dispose.</summary>
    public string? DisplayedRecoveryKey { get; private set; }

    /// <summary>Last non-sensitive status line.</summary>
    public string? LastLine { get; private set; }

    /// <inheritdoc />
    public override void Reload()
    {
        _ = _studio.Refresh();
        Backup = _studio.Current.Backup;
        ByoSync = _studio.Current.ByoSync;
        CloudE2ee = _studio.Current.CloudE2ee;
        Backups = _studio.ListBackups()?.Backups ?? [];
        ByoConflicts = ByoSync.ConflictsCount > 0 ? _studio.ListByoConflicts() : [];
        RaiseChanged();
    }

    // -------------------------------------------------------------------------
    // Scheduled Encrypted Backups ([backup])
    // -------------------------------------------------------------------------

    /// <summary>Enables or disables scheduled encrypted backups.</summary>
    public void SetBackupEnabled(bool on) => Write("backup", () => Core.SetSetting("backup.enabled", on ? "true" : "false"));

    /// <summary>Sets the schedule cadence (<c>off</c>, <c>daily</c>, <c>weekly</c>, or <c>monthly</c>).</summary>
    public bool SetBackupSchedule(string schedule)
    {
        var trimmed = schedule.Trim();
        if (!StudioValues.IsValidBackupSchedule(trimmed))
        {
            SetError("backup", "Schedule must be off, daily, weekly, or monthly.");
            RaiseChanged();
            return false;
        }
        return Write("backup", () => Core.SetSetting("backup.schedule", Toml.Quote(trimmed)));
    }

    /// <summary>Sets the encrypted backup destination folder (empty uses the default folder).</summary>
    public bool SetBackupDirectory(string directory) =>
        Write("backup", () => Core.SetSetting("backup.directory", Toml.Quote((directory ?? "").Trim())));

    /// <summary>Sets the retention count (<c>1..=50</c>).</summary>
    public bool SetBackupKeepLastN(int count)
    {
        if (count is < 1 or > 50)
        {
            SetError("backup", "Keep last N must be between 1 and 50.");
            RaiseChanged();
            return false;
        }
        return Write("backup", () => Core.SetSetting("backup.keep_last_n", count.ToString(System.Globalization.CultureInfo.InvariantCulture)));
    }

    /// <summary>Toggles skipping scheduled backups while on battery power.</summary>
    public void SetBackupSkipOnBattery(bool on) =>
        Write("backup", () => Core.SetSetting("backup.skip_on_battery", on ? "true" : "false"));

    /// <summary>Saves a scheduled-backup passphrase into Windows Credential Manager (never logged).</summary>
    public bool SaveBackupPassphrase(string passphrase)
    {
        if (string.IsNullOrEmpty(passphrase) || passphrase.Length < StudioValues.MinBackupPassphraseLength)
        {
            SetError("backup_passphrase", $"Passphrase must be at least {StudioValues.MinBackupPassphraseLength} characters.");
            RaiseChanged();
            return false;
        }
        var result = _studio.SetBackupPassphrase(passphrase);
        LastLine = _studio.LastLine;
        var ok = result is { Ok: true };
        SetError("backup_passphrase", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Clears the saved scheduled-backup passphrase from Windows Credential Manager.</summary>
    public bool ClearBackupPassphrase()
    {
        var result = _studio.ClearBackupPassphrase();
        LastLine = _studio.LastLine;
        var ok = result is { Ok: true };
        SetError("backup_passphrase", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Creates an encrypted <c>.flashbackup</c> snapshot now.</summary>
    public BackupNowResult? BackupNow(string? passphrase = null)
    {
        var result = _studio.BackupNow(passphrase);
        LastLine = _studio.LastLine;
        SetError("backup", result is { Ok: true } ? null : LastLine);
        Reload();
        return result;
    }

    /// <summary>Decrypts and previews an encrypted <c>.flashbackup</c> file in memory without modifying local data.</summary>
    public BackupPreviewSummary? PreviewBackup(string path, string passphrase)
    {
        var preview = _studio.PreviewBackup(passphrase, path: path);
        LastPreview = preview;
        LastLine = preview is not null
            ? $"Verified backup ({StudioValues.CountsSummary(preview.Counts)})"
            : _studio.LastLine;
        SetError("backup_restore", preview is not null ? null : LastLine ?? "Could not decrypt backup (wrong passphrase or damaged file).");
        RaiseChanged();
        return preview;
    }

    /// <summary>Restores an encrypted <c>.flashbackup</c> file atomically.</summary>
    public bool RestoreBackup(string path, string passphrase)
    {
        var result = _studio.RestoreBackup(passphrase, path: path);
        LastLine = _studio.LastLine;
        var ok = result is { Ok: true };
        SetError("backup_restore", ok ? null : LastLine ?? "Backup restore failed.");
        Reload();
        return ok;
    }

    // -------------------------------------------------------------------------
    // BYO-Folder Sync ([byo_sync])
    // -------------------------------------------------------------------------

    /// <summary>Enables or disables BYO-Folder Sync.</summary>
    public void SetByoEnabled(bool on) =>
        Write("byo_sync", () => Core.SetSetting("byo_sync.enabled", on ? "true" : "false"));

    /// <summary>Validates and sets the BYO-Folder Sync local directory path.</summary>
    public bool SetByoFolder(string folder, bool? enabled = null)
    {
        var result = _studio.SetByoSyncFolder(folder, enabled);
        LastLine = _studio.LastLine;
        var ok = result is { Ok: true };
        SetError("byo_sync", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Toggles automatic file-system watching on the sync folder.</summary>
    public void SetByoAutoWatch(bool on) =>
        Write("byo_sync", () => Core.SetSetting("byo_sync.auto_watch", on ? "true" : "false"));

    /// <summary>Toggles one BYO-Folder Sync data scope (<c>settings</c>, <c>snippets</c>, <c>quicklinks</c>, <c>notes</c>, <c>themes</c>, <c>ai_commands</c>).</summary>
    public void SetByoScope(string scopeKey, bool on) =>
        Write("byo_sync", () => Core.SetSetting($"byo_sync.{scopeKey}", on ? "true" : "false"));

    /// <summary>Runs one BYO-Folder Sync pass immediately.</summary>
    public ByoSyncNowResult? ByoSyncNow()
    {
        var result = _studio.ByoSyncNow();
        LastLine = _studio.LastLine;
        SetError("byo_sync", result is { Ok: true } ? null : LastLine);
        Reload();
        return result;
    }

    /// <summary>Resolves one BYO-Folder Sync conflict (<c>"dismiss"</c> or <c>"restore"</c>).</summary>
    public bool ResolveByoConflict(string conflictId, string action)
    {
        var result = _studio.ResolveByoConflict(conflictId, action);
        LastLine = _studio.LastLine;
        var ok = result is { Ok: true };
        SetError("byo_sync", ok ? null : LastLine);
        Reload();
        return ok;
    }

    // -------------------------------------------------------------------------
    // Cloud Sync Client-Side E2EE ([sync_e2ee])
    // -------------------------------------------------------------------------

    /// <summary>Enables Cloud Sync E2EE and holds the newly generated Recovery Key transiently for user copy.</summary>
    public E2eeEnableResult? EnableE2ee()
    {
        var result = _studio.EnableE2ee();
        LastLine = _studio.LastLine;
        if (result is not null)
        {
            DisplayedRecoveryKey = result.RecoveryKey;
            SetError("e2ee", null);
        }
        else
        {
            SetError("e2ee", LastLine);
        }
        Reload();
        return result;
    }

    /// <summary>Exports the Recovery Key from Windows Credential Manager into transient UI display.</summary>
    public E2eeExportKeyResult? ExportRecoveryKey()
    {
        var result = _studio.ExportE2eeRecoveryKey();
        LastLine = _studio.LastLine;
        if (result is not null)
        {
            DisplayedRecoveryKey = result.RecoveryKey;
            SetError("e2ee", null);
        }
        else
        {
            SetError("e2ee", LastLine);
        }
        RaiseChanged();
        return result;
    }

    /// <summary>Copies the currently displayed Recovery Key to the clipboard without logging it.</summary>
    public void CopyDisplayedRecoveryKey()
    {
        if (!string.IsNullOrWhiteSpace(DisplayedRecoveryKey))
        {
            _studio.CopyRecoveryKey(DisplayedRecoveryKey);
            LastLine = _studio.LastLine;
            RaiseChanged();
        }
    }

    /// <summary>Clears the transiently displayed Recovery Key from memory.</summary>
    public void ClearDisplayedRecoveryKey()
    {
        DisplayedRecoveryKey = null;
        RaiseChanged();
    }

    /// <summary>Unlocks Cloud Sync E2EE on this device using a Crockford Base32 Recovery Key.</summary>
    public bool UnlockE2ee(string recoveryKey)
    {
        var result = _studio.UnlockE2ee(recoveryKey);
        LastLine = _studio.LastLine;
        var ok = result is { HasLocalKey: true };
        SetError("e2ee", ok ? null : LastLine ?? "Invalid Recovery Key.");
        Reload();
        return ok;
    }

    /// <summary>Disables Cloud Sync E2EE (optionally deleting the local key from Credential Manager).</summary>
    public bool DisableE2ee(bool deleteKey = false)
    {
        var result = _studio.DisableE2ee(deleteKey);
        LastLine = _studio.LastLine;
        var ok = result is not null;
        if (ok)
        {
            DisplayedRecoveryKey = null;
        }
        SetError("e2ee", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <inheritdoc />
    protected override void Released() => DisplayedRecoveryKey = null;

    private sealed class SettingsStudioHost(Action<string> copy, Action<string> copyConcealed) : IStudioHost
    {
        public void Copy(string text, Action<string?> done)
        {
            copy(text);
            done(null);
        }

        public void CopyConcealed(string text, Action<string?> done)
        {
            copyConcealed(text);
            done(null);
        }
    }
}

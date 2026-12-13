using System.Text.Json.Serialization;

namespace Flash.Kit.Studio;

/// <summary>Item count summary inside an encrypted <c>.flashbackup</c> archive.</summary>
public sealed record BackupMetaCounts
{
    /// <summary>Number of snippets.</summary>
    [JsonPropertyName("snippets")]
    public int Snippets { get; set; }

    /// <summary>Number of quicklinks.</summary>
    [JsonPropertyName("quicklinks")]
    public int Quicklinks { get; set; }

    /// <summary>Number of local notes.</summary>
    [JsonPropertyName("notes")]
    public int Notes { get; set; }

    /// <summary>Number of local tasks.</summary>
    [JsonPropertyName("tasks")]
    public int Tasks { get; set; }

    /// <summary>Number of custom <c>.flashtheme</c> files.</summary>
    [JsonPropertyName("themes")]
    public int Themes { get; set; }

    /// <summary>Number of custom AI commands.</summary>
    [JsonPropertyName("ai_commands")]
    public int AiCommands { get; set; }

    /// <summary>Number of Focus categories.</summary>
    [JsonPropertyName("focus_categories")]
    public int FocusCategories { get; set; }
}

/// <summary>Redacted scheduled encrypted backup state inside <see cref="StudioState"/> (never contains passphrases).</summary>
public sealed record BackupState
{
    /// <summary>Whether scheduled backups are enabled.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>Schedule cadence: <c>"off"</c>, <c>"daily"</c>, <c>"weekly"</c>, or <c>"monthly"</c>.</summary>
    [JsonPropertyName("schedule")]
    public string Schedule { get; set; } = StudioValues.ScheduleWeekly;

    /// <summary>Custom destination folder, or empty for default.</summary>
    [JsonPropertyName("directory")]
    public string Directory { get; set; } = "";

    /// <summary>Effective destination folder path.</summary>
    [JsonPropertyName("resolved_directory")]
    public string ResolvedDirectory { get; set; } = "";

    /// <summary>Maximum number of backups retained (<c>1..=50</c>).</summary>
    [JsonPropertyName("keep_last_n")]
    public int KeepLastN { get; set; } = 7;

    /// <summary>Defer scheduled backups while on battery.</summary>
    [JsonPropertyName("skip_on_battery")]
    public bool SkipOnBattery { get; set; } = true;

    /// <summary>Latest battery state reported by the native host.</summary>
    [JsonPropertyName("on_battery")]
    public bool OnBattery { get; set; }

    /// <summary>True when a scheduled-backup passphrase is saved in Credential Manager / Keychain.</summary>
    [JsonPropertyName("has_saved_passphrase")]
    public bool HasSavedPassphrase { get; set; }

    /// <summary>Last completed backup timestamp in Unix ms (0 if none).</summary>
    [JsonPropertyName("last_backup_ms")]
    public long LastBackupMs { get; set; }

    /// <summary>Last created backup file name.</summary>
    [JsonPropertyName("last_file_name")]
    public string LastFileName { get; set; } = "";

    /// <summary>Last scheduler status code.</summary>
    [JsonPropertyName("last_status")]
    public string LastStatus { get; set; } = "";

    /// <summary>Number of stored <c>.flashbackup</c> files in the backup folder.</summary>
    [JsonPropertyName("backup_count")]
    public int BackupCount { get; set; }
}

/// <summary>One stored <c>.flashbackup</c> archive entry returned by <c>backup_list</c>.</summary>
public sealed record BackupFileInfo
{
    /// <summary>File name.</summary>
    [JsonPropertyName("file_name")]
    public string FileName { get; set; } = "";

    /// <summary>Full file path (redacted from <see cref="ToString"/>).</summary>
    [JsonPropertyName("path")]
    public string Path { get; set; } = "";

    /// <summary>File size in bytes.</summary>
    [JsonPropertyName("size_bytes")]
    public ulong SizeBytes { get; set; }

    /// <summary>Creation timestamp in Unix ms.</summary>
    [JsonPropertyName("created_ms")]
    public long CreatedMs { get; set; }

    /// <summary>Source OS tag (<c>"macos"</c> or <c>"windows"</c>).</summary>
    [JsonPropertyName("os")]
    public string Os { get; set; } = "";

    /// <summary>Source Flash version.</summary>
    [JsonPropertyName("app_version")]
    public string AppVersion { get; set; } = "";

    /// <summary>Item counts from envelope metadata.</summary>
    [JsonPropertyName("counts")]
    public BackupMetaCounts Counts { get; set; } = new();

    /// <inheritdoc />
    public override string ToString() =>
        $"BackupFileInfo {{ FileName = {FileName}, SizeBytes = {SizeBytes}, Os = {Os}, AppVersion = {AppVersion} }}";
}

/// <summary>Authenticated preview summary of an encrypted <c>.flashbackup</c> file.</summary>
public sealed record BackupPreviewSummary
{
    /// <summary>Creation timestamp in Unix ms.</summary>
    [JsonPropertyName("created_ms")]
    public long CreatedMs { get; set; }

    /// <summary>Source OS tag.</summary>
    [JsonPropertyName("os")]
    public string Os { get; set; } = "";

    /// <summary>Whether the backup matches this OS.</summary>
    [JsonPropertyName("is_same_os")]
    public bool IsSameOs { get; set; }

    /// <summary>Source Flash version.</summary>
    [JsonPropertyName("app_version")]
    public string AppVersion { get; set; } = "";

    /// <summary>Authenticated item counts.</summary>
    [JsonPropertyName("counts")]
    public BackupMetaCounts Counts { get; set; } = new();
}

/// <summary>Response of <c>backup_now</c>.</summary>
public sealed record BackupNowResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Created file name.</summary>
    [JsonPropertyName("file_name")]
    public string FileName { get; set; } = "";

    /// <summary>Created full file path (redacted from <see cref="ToString"/>).</summary>
    [JsonPropertyName("path")]
    public string Path { get; set; } = "";

    /// <summary>Creation timestamp in Unix ms.</summary>
    [JsonPropertyName("created_ms")]
    public long CreatedMs { get; set; }

    /// <summary>Backed-up item counts.</summary>
    [JsonPropertyName("counts")]
    public BackupMetaCounts Counts { get; set; } = new();

    /// <inheritdoc />
    public override string ToString() =>
        $"BackupNowResult {{ Ok = {Ok}, FileName = {FileName}, CreatedMs = {CreatedMs} }}";
}

/// <summary>Response of <c>backup_list</c>.</summary>
public sealed record BackupListResult
{
    /// <summary>Listed backup directory (redacted from <see cref="ToString"/>).</summary>
    [JsonPropertyName("directory")]
    public string Directory { get; set; } = "";

    /// <summary>Stored backup files newest first.</summary>
    [JsonPropertyName("backups")]
    public IReadOnlyList<BackupFileInfo> Backups { get; set; } = [];

    /// <inheritdoc />
    public override string ToString() => $"BackupListResult {{ Count = {Backups.Count} }}";
}

/// <summary>Response of <c>backup_preview</c>.</summary>
public sealed record BackupPreviewResult
{
    /// <summary>Decrypted preview summary.</summary>
    [JsonPropertyName("preview")]
    public BackupPreviewSummary? Preview { get; set; }
}

/// <summary>Response of <c>backup_restore</c>.</summary>
public sealed record BackupRestoreResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Restored summary.</summary>
    [JsonPropertyName("restored")]
    public BackupPreviewSummary? Restored { get; set; }
}

/// <summary>Response of <c>backup_check_schedule</c>.</summary>
public sealed record BackupScheduleCheckResult
{
    /// <summary><c>"disabled"</c>, <c>"not_due"</c>, <c>"deferred_on_battery"</c>, <c>"missing_passphrase"</c>, or <c>"completed"</c>.</summary>
    [JsonPropertyName("decision")]
    public string Decision { get; set; } = "";

    /// <summary>Created file name when <c>decision == "completed"</c>.</summary>
    [JsonPropertyName("file_name")]
    public string? FileName { get; set; }

    /// <summary>Backed-up counts when <c>decision == "completed"</c>.</summary>
    [JsonPropertyName("counts")]
    public BackupMetaCounts? Counts { get; set; }
}

/// <summary>Response of <c>backup_set_passphrase</c> or <c>backup_clear_passphrase</c>.</summary>
public sealed record BackupPassphraseResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Whether a passphrase is now saved in the OS vault.</summary>
    [JsonPropertyName("has_saved_passphrase")]
    public bool HasSavedPassphrase { get; set; }
}

/// <summary>Response of <c>backup_set_battery_state</c>.</summary>
public sealed record BackupBatteryResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Recorded battery state.</summary>
    [JsonPropertyName("on_battery")]
    public bool OnBattery { get; set; }
}

/// <summary>BYO-Folder Sync state inside <see cref="StudioState"/>.</summary>
public sealed record ByoSyncState
{
    /// <summary>Master enable switch.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>User-selected local sync folder path.</summary>
    [JsonPropertyName("folder")]
    public string Folder { get; set; } = "";

    /// <summary>Whether auto-watch is enabled.</summary>
    [JsonPropertyName("auto_watch")]
    public bool AutoWatch { get; set; } = true;

    /// <summary>Whether the core folder watcher is actively running.</summary>
    [JsonPropertyName("watching")]
    public bool Watching { get; set; }

    /// <summary>Sync settings scope.</summary>
    [JsonPropertyName("settings")]
    public bool Settings { get; set; } = true;

    /// <summary>Sync snippets scope.</summary>
    [JsonPropertyName("snippets")]
    public bool Snippets { get; set; } = true;

    /// <summary>Sync quicklinks scope.</summary>
    [JsonPropertyName("quicklinks")]
    public bool Quicklinks { get; set; } = true;

    /// <summary>Sync notes &amp; tasks scope.</summary>
    [JsonPropertyName("notes")]
    public bool Notes { get; set; } = true;

    /// <summary>Sync custom <c>.flashtheme</c> scope.</summary>
    [JsonPropertyName("themes")]
    public bool Themes { get; set; } = true;

    /// <summary>Sync custom AI commands scope.</summary>
    [JsonPropertyName("ai_commands")]
    public bool AiCommands { get; set; } = true;

    /// <summary>Stable per-device id.</summary>
    [JsonPropertyName("device_id")]
    public string DeviceId { get; set; } = "";

    /// <summary>Last completed sync timestamp in Unix ms (0 if none).</summary>
    [JsonPropertyName("last_sync_ms")]
    public long LastSyncMs { get; set; }

    /// <summary>Number of preserved conflict records.</summary>
    [JsonPropertyName("conflicts_count")]
    public int ConflictsCount { get; set; }

    /// <inheritdoc />
    public override string ToString() =>
        $"ByoSyncState {{ Enabled = {Enabled}, Watching = {Watching}, ConflictsCount = {ConflictsCount}, LastSyncMs = {LastSyncMs} }}";
}

/// <summary>Response of <c>byo_sync_set_folder</c>.</summary>
public sealed record ByoSyncFolderResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Configured folder path (redacted from <see cref="ToString"/>).</summary>
    [JsonPropertyName("folder")]
    public string Folder { get; set; } = "";

    /// <summary>Current enabled state.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <inheritdoc />
    public override string ToString() => $"ByoSyncFolderResult {{ Ok = {Ok}, Enabled = {Enabled} }}";
}

/// <summary>Response of <c>byo_sync_now</c>.</summary>
public sealed record ByoSyncNowResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Items pushed to the sync folder.</summary>
    [JsonPropertyName("pushed")]
    public int Pushed { get; set; }

    /// <summary>Items pulled from the sync folder.</summary>
    [JsonPropertyName("pulled")]
    public int Pulled { get; set; }

    /// <summary>New conflicts created during this pass.</summary>
    [JsonPropertyName("conflicts_created")]
    public int ConflictsCreated { get; set; }

    /// <summary>Total conflicts currently stored.</summary>
    [JsonPropertyName("conflicts_total")]
    public int ConflictsTotal { get; set; }

    /// <summary>Sync completion timestamp in Unix ms.</summary>
    [JsonPropertyName("synced_at_ms")]
    public long SyncedAtMs { get; set; }
}

/// <summary>One preserved BYO-Folder sync conflict record.</summary>
public sealed record ByoConflictRecord
{
    /// <summary>Unique conflict identifier.</summary>
    [JsonPropertyName("conflict_id")]
    public string ConflictId { get; set; } = "";

    /// <summary>Item kind (<c>"settings"</c>, <c>"snippets"</c>, <c>"quicklinks"</c>, <c>"notes"</c>, <c>"tasks"</c>, <c>"themes"</c>, <c>"ai_commands"</c>).</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "";

    /// <summary>Stable item id.</summary>
    [JsonPropertyName("item_id")]
    public string ItemId { get; set; } = "";

    /// <summary>Conflict detection timestamp in Unix ms.</summary>
    [JsonPropertyName("detected_ms")]
    public long DetectedMs { get; set; }

    /// <summary>Losing device id.</summary>
    [JsonPropertyName("losing_device_id")]
    public string LosingDeviceId { get; set; } = "";

    /// <summary>Losing item updated timestamp in Unix ms.</summary>
    [JsonPropertyName("losing_updated_ms")]
    public long LosingUpdatedMs { get; set; }

    /// <summary>Winning device id.</summary>
    [JsonPropertyName("winning_device_id")]
    public string WinningDeviceId { get; set; } = "";
}

/// <summary>Response of <c>byo_sync_conflicts</c>.</summary>
public sealed record ByoSyncConflictsResult
{
    /// <summary>Preserved conflict records.</summary>
    [JsonPropertyName("conflicts")]
    public IReadOnlyList<ByoConflictRecord> Conflicts { get; set; } = [];
}

/// <summary>Response of <c>byo_sync_resolve_conflict</c>.</summary>
public sealed record ByoResolveConflictResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Remaining conflicts after resolution.</summary>
    [JsonPropertyName("conflicts_remaining")]
    public int ConflictsRemaining { get; set; }
}

/// <summary>Redacted Cloud Sync Client-Side E2EE status (never contains keys or recovery keys).</summary>
public sealed record CloudE2eeState
{
    /// <summary>Whether client-side E2EE is enabled.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>Whether the 256-bit Master Key is present in Credential Manager / Keychain.</summary>
    [JsonPropertyName("has_local_key")]
    public bool HasLocalKey { get; set; }

    /// <summary>Non-secret 8-hex key fingerprint (<c>kid</c>).</summary>
    [JsonPropertyName("key_fingerprint")]
    public string KeyFingerprint { get; set; } = "";

    /// <summary>Whether Flash Cloud Sync is currently enabled.</summary>
    [JsonPropertyName("sync_enabled")]
    public bool SyncEnabled { get; set; }

    /// <summary>True when encrypted cloud records arrived but the local master key is missing.</summary>
    [JsonPropertyName("key_missing_error")]
    public bool KeyMissingError { get; set; }
}

/// <summary>Response of <c>e2ee_enable</c>; <see cref="RecoveryKey"/> is strictly redacted from <see cref="ToString"/>.</summary>
public sealed record E2eeEnableResult
{
    /// <summary>True when E2EE is now enabled.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>Non-secret 8-hex key fingerprint.</summary>
    [JsonPropertyName("key_fingerprint")]
    public string KeyFingerprint { get; set; } = "";

    /// <summary>Sensitive Crockford Base32 Recovery Key (<c>FLSH-XXXX-...</c>); never logged or serialized to disk.</summary>
    [JsonPropertyName("recovery_key")]
    public string RecoveryKey { get; set; } = "";

    /// <inheritdoc />
    public override string ToString() =>
        $"E2eeEnableResult {{ Enabled = {Enabled}, KeyFingerprint = {KeyFingerprint}, HasRecoveryKey = {!string.IsNullOrEmpty(RecoveryKey)} }}";
}

/// <summary>Response of <c>e2ee_unlock_with_recovery_key</c>.</summary>
public sealed record E2eeUnlockResult
{
    /// <summary>True when E2EE is enabled.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>True when the master key is stored in the local vault.</summary>
    [JsonPropertyName("has_local_key")]
    public bool HasLocalKey { get; set; }

    /// <summary>Non-secret 8-hex key fingerprint.</summary>
    [JsonPropertyName("key_fingerprint")]
    public string KeyFingerprint { get; set; } = "";
}

/// <summary>Response of <c>e2ee_export_recovery_key</c>; <see cref="RecoveryKey"/> is strictly redacted from <see cref="ToString"/>.</summary>
public sealed record E2eeExportKeyResult
{
    /// <summary>Non-secret 8-hex key fingerprint.</summary>
    [JsonPropertyName("key_fingerprint")]
    public string KeyFingerprint { get; set; } = "";

    /// <summary>Sensitive Crockford Base32 Recovery Key (<c>FLSH-XXXX-...</c>); never logged.</summary>
    [JsonPropertyName("recovery_key")]
    public string RecoveryKey { get; set; } = "";

    /// <inheritdoc />
    public override string ToString() =>
        $"E2eeExportKeyResult {{ KeyFingerprint = {KeyFingerprint}, HasRecoveryKey = {!string.IsNullOrEmpty(RecoveryKey)} }}";
}

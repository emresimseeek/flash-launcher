using Flash.Core;
using Flash.Kit.Look;
using Flash.Kit.Support;

namespace Flash.Kit.Studio;

/// <summary>Core Studio JSON bridge; production wraps <see cref="ICoreClient"/>, tests may fake it.</summary>
public interface IStudioCore
{
    /// <summary>Returns the redacted Studio state JSON.</summary>
    string State();

    /// <summary>Runs one JSON-encoded Studio command and returns its JSON response.</summary>
    string Command(string json);
}

/// <summary><see cref="IStudioCore"/> over <see cref="ICoreClient"/>.</summary>
public sealed class CoreStudio(ICoreClient core) : IStudioCore
{
    /// <inheritdoc />
    public string State() => core.StudioStateJson();

    /// <inheritdoc />
    public string Command(string json) => core.StudioCommandJson(json);
}

/// <summary>Desktop host bridge for Studio actions (clipboard copy, theme repaint, widget dispatch).</summary>
public interface IStudioHost
{
    /// <summary>Copies text to the clipboard; <paramref name="done"/> receives a failure message or null.</summary>
    void Copy(string text, Action<string?> done);

    /// <summary>Copies secret text (such as an E2EE Recovery Key) using concealed/transient clipboard markers so clipboard history and cloud clipboard ignore it.</summary>
    void CopyConcealed(string text, Action<string?> done) => Copy(text, done);

    /// <summary>Called when the active or live-previewed custom theme palette changes (null reverts to built-in).</summary>
    void ApplyCustomTheme(CustomThemePalette? palette) { }

    /// <summary>Called when the Root Search widgets snapshot changes.</summary>
    void OnWidgetsChanged(WidgetsSnapshot snapshot) { }

    /// <summary>Dispatches a widget action outcome returned by the core.</summary>
    void DispatchWidgetOutcome(WidgetActionOutcome outcome) { }
}

/// <summary>
/// Milestone M7 Studio controller unifying Theme Studio &amp; <c>.flashtheme</c> live preview, Opt-In Root Search
/// Widgets, Scheduled Encrypted Backups, BYO-Folder Sync, and Cloud Sync Client-Side E2EE.
/// Never logs passphrases, recovery keys, or private file paths.
/// </summary>
public sealed class StudioController
{
    private readonly IStudioCore _core;
    private readonly IStudioHost _host;
    private readonly Action<string> _status;
    private string _fingerprint = "";
    private CustomThemePalette? _livePreview;

    /// <summary>Creates a Studio controller over the core and desktop host.</summary>
    public StudioController(IStudioCore core, IStudioHost host, Action<string> status)
    {
        _core = core;
        _host = host;
        _status = line =>
        {
            LastLine = line;
            status(line);
        };
    }

    /// <summary>Latest redacted Studio state snapshot.</summary>
    public StudioState Current { get; private set; } = StudioState.Empty;

    /// <summary>Active live-preview custom palette while editing in Theme Studio, or null.</summary>
    public CustomThemePalette? LivePreview => _livePreview;

    /// <summary>Effective custom palette (live preview takes precedence over active saved custom theme).</summary>
    public CustomThemePalette? EffectiveCustomPalette =>
        _livePreview ?? Current.Themes.ActiveResolved?.ToCustomPalette();

    /// <summary>Last user-facing status line (never contains passphrases or recovery keys).</summary>
    public string? LastLine { get; private set; }

    /// <summary>Raised whenever the Studio state refreshes.</summary>
    public event Action? Changed;

    /// <summary>Reads the latest redacted Studio state from the core; returns true when state changed.</summary>
    public bool Refresh()
    {
        StudioState state;
        try
        {
            state = StudioJson.State(_core.State());
        }
        catch (FlashException e)
        {
            AppLog.Warn($"studio state not read kind={e.Kind}");
            return false;
        }
        return ApplyState(state);
    }

    /// <summary>Handles <see cref="StudioChangedEvent"/> from the core.</summary>
    public bool OnCoreChanged() => Refresh();

    /// <summary>Resolves the effective <see cref="ThemeResolution"/> combining curated <c>[ui]</c> settings with any active/previewed custom theme.</summary>
    public ThemeResolution ResolveTheme(string? curatedTheme, string? curatedAccent)
    {
        if (EffectiveCustomPalette is { } custom)
        {
            return ThemeResolution.FromSettings(curatedTheme, curatedAccent, custom, custom.Revision);
        }
        return ThemeResolution.FromSettings(curatedTheme, curatedAccent);
    }

    // -------------------------------------------------------------------------
    // Pillar 1: Theme Studio & .flashtheme
    // -------------------------------------------------------------------------

    /// <summary>Lists all saved custom themes.</summary>
    public ThemeListResult? ListThemes() =>
        Send(StudioJson.Op("theme_list"), quiet: true) is { } json ? StudioJson.ThemeList(json) : null;

    /// <summary>Loads one custom theme by slug.</summary>
    public ThemeSummary? GetTheme(string id) =>
        Send(StudioJson.WithId("theme_get", id), quiet: true) is { } json ? StudioJson.ThemeGet(json).Theme : null;

    /// <summary>Previews a theme draft (derives 31 roles and WCAG 2.1 AA contrast report in Rust).</summary>
    public ThemePreviewResult? PreviewTheme(ThemeDocument doc, bool applyLive = false)
    {
        if (Send(StudioJson.WithTheme("theme_preview", doc), quiet: true) is not { } json)
        {
            return null;
        }
        var preview = StudioJson.ThemePreview(json);
        if (applyLive && Current.Themes.LivePreview)
        {
            BeginLivePreview(preview.Resolved);
        }
        return preview;
    }

    /// <summary>Applies a transient live-preview palette across all open windows without saving yet.</summary>
    public void BeginLivePreview(ResolvedPalette resolved)
    {
        _livePreview = resolved.ToCustomPalette(ActiveTheme.NextRevision());
        _host.ApplyCustomTheme(_livePreview);
    }

    /// <summary>Ends transient live preview and restores the active saved theme.</summary>
    public void EndLivePreview()
    {
        if (_livePreview is null)
        {
            return;
        }
        _livePreview = null;
        _host.ApplyCustomTheme(Current.Themes.ActiveResolved?.ToCustomPalette(ActiveTheme.NextRevision()));
    }

    /// <summary>Validates and atomically saves a <c>.flashtheme</c> document.</summary>
    public ThemeSaveResult? SaveTheme(ThemeDocument doc)
    {
        if (Send(StudioJson.WithTheme("theme_save", doc)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ThemeSave(json);
        _ = Refresh();
        _status($"Saved theme \"{result.Theme.Name}\"");
        return result;
    }

    /// <summary>Deletes a saved custom theme by slug.</summary>
    public ThemeDeleteResult? DeleteTheme(string id)
    {
        if (Send(StudioJson.WithId("theme_delete", id)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ThemeDelete(json);
        if (result.ClearedActive)
        {
            _livePreview = null;
        }
        _ = Refresh();
        _status($"Deleted custom theme \"{id}\"");
        return result;
    }

    /// <summary>Activates a custom theme by slug, or passes empty string to revert to the curated <c>[ui] theme</c>.</summary>
    public ThemeActivateResult? ActivateTheme(string id)
    {
        if (Send(StudioJson.WithId("theme_activate", id)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ThemeActivate(json);
        _livePreview = null;
        _ = Refresh();
        var palette = result.Resolved?.ToCustomPalette(ActiveTheme.NextRevision());
        _host.ApplyCustomTheme(palette);
        _status(string.IsNullOrEmpty(result.ActiveThemeId)
            ? "Switched back to built-in Flash theme"
            : $"Activated theme \"{result.Resolved?.Name ?? result.ActiveThemeId}\"");
        return result;
    }

    /// <summary>Exports a saved theme as canonical <c>.flashtheme</c> JSON.</summary>
    public ThemeExportResult? ExportTheme(string id, bool copyToClipboard = false)
    {
        if (Send(StudioJson.WithId("theme_export", id)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ThemeExport(json);
        if (copyToClipboard)
        {
            _host.Copy(result.Json, err => _status(err ?? $"Copied {result.FileName} to clipboard"));
        }
        return result;
    }

    /// <summary>Validates and imports raw <c>.flashtheme</c> JSON.</summary>
    public ThemeSaveResult? ImportTheme(string rawJson)
    {
        if (Send(StudioJson.ThemeImportCommand(rawJson)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ThemeSave(json);
        _ = Refresh();
        _status($"Imported theme \"{result.Theme.Name}\"");
        return result;
    }

    // -------------------------------------------------------------------------
    // Pillar 2: Opt-In Root Search Widgets
    // -------------------------------------------------------------------------

    /// <summary>Refreshes and returns the latest Root Search widgets snapshot.</summary>
    public WidgetsSnapshot RefreshWidgets()
    {
        if (Send(StudioJson.Op("widgets_snapshot"), quiet: true) is not { } json)
        {
            return Current.Widgets;
        }
        var snap = StudioJson.Widgets(json);
        Current = Current with { Widgets = snap };
        _host.OnWidgetsChanged(snap);
        return snap;
    }

    /// <summary>Enables or disables the opt-in Root Search widget strip.</summary>
    public WidgetsSnapshot? SetWidgetsEnabled(bool enabled)
    {
        if (Send(StudioJson.WidgetsSetEnabledCommand(enabled)) is not { } json)
        {
            return null;
        }
        var snap = StudioJson.Widgets(json);
        _ = Refresh();
        _status(enabled ? "Root Search Widgets enabled" : "Root Search Widgets disabled");
        return snap;
    }

    /// <summary>Updates the ordered built-in widget list and optional plugin widget slots.</summary>
    public WidgetsSnapshot? SetWidgetsOrder(IReadOnlyList<string> order, IReadOnlyList<string>? pluginSlots = null)
    {
        if (Send(StudioJson.WidgetsSetOrderCommand(order, pluginSlots)) is not { } json)
        {
            return null;
        }
        var snap = StudioJson.Widgets(json);
        _ = Refresh();
        return snap;
    }

    /// <summary>Sets the layout (<c>"strip"</c>/<c>"grid"</c>) and/or the shortcut badge mode; null leaves one as it is.</summary>
    public WidgetsSnapshot? SetWidgetsLayout(string? layout, string? shortcutDisplay) =>
        ApplyWidgets(StudioJson.WidgetsSetLayoutCommand(layout, shortcutDisplay));

    /// <summary>Sets one widget's size tier; null clears the override so the core's default applies.</summary>
    public WidgetsSnapshot? SetWidgetSize(string id, string? size) =>
        ApplyWidgets(StudioJson.WidgetsSetSizeCommand(id, size));

    /// <summary>Sets one field of a widget's configuration, keeping its other fields.</summary>
    public WidgetsSnapshot? SetWidgetConfig(string id, string key, object value) =>
        ApplyWidgets(StudioJson.WidgetsSetConfigCommand(id, Current.Widgets.ConfigOf(id), key, value));

    /// <summary>Checks or unchecks one open task from the Notes &amp; Tasks widget.</summary>
    public WidgetToggleTaskResult? ToggleWidgetTask(string taskId)
    {
        if (string.IsNullOrWhiteSpace(taskId) || Send(StudioJson.WidgetsToggleTaskCommand(taskId)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.WidgetToggleTask(json);
        Current = Current with { Widgets = result.Widgets };
        _host.OnWidgetsChanged(result.Widgets);
        return result;
    }

    private WidgetsSnapshot? ApplyWidgets(string command)
    {
        if (Send(command) is not { } json)
        {
            return null;
        }
        var snap = StudioJson.Widgets(json);
        Current = Current with { Widgets = snap };
        _host.OnWidgetsChanged(snap);
        return snap;
    }

    /// <summary>Routes a widget click or quick shortcut through the core and dispatches the outcome on the desktop host.</summary>
    public WidgetActionOutcome? RunWidgetAction(string id, string? actionId = null, string? actionTarget = null)
    {
        if (Send(StudioJson.WidgetsActionCommand(id, actionId, actionTarget), quiet: true) is not { } json)
        {
            return null;
        }
        var outcome = StudioJson.WidgetAction(json);
        _host.DispatchWidgetOutcome(outcome);
        return outcome;
    }

    /// <summary>Activates the widget currently assigned to 1-based slot <paramref name="slot"/> (<c>1..=9</c>).</summary>
    public WidgetActionOutcome? ActivateWidgetSlot(int slot)
    {
        if (!Current.Widgets.Enabled || slot < 1 || slot > StudioValues.MaxWidgetSlots)
        {
            return null;
        }
        var card = Current.Widgets.Cards.FirstOrDefault(c => c.Slot == slot);
        return card is null ? null : RunWidgetAction(card.Id, card.ActionId, card.ActionTarget);
    }

    // -------------------------------------------------------------------------
    // Pillar 3: Scheduled Encrypted Backups (.flashbackup)
    // -------------------------------------------------------------------------

    /// <summary>Saves the scheduled-backup passphrase into Windows Credential Manager (never logged).</summary>
    public BackupPassphraseResult? SetBackupPassphrase(string passphrase)
    {
        if (Send(StudioJson.BackupSetPassphraseCommand(passphrase)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.BackupPassphrase(json);
        _ = Refresh();
        _status("Saved backup passphrase to Windows Credential Manager");
        return result;
    }

    /// <summary>Clears the saved scheduled-backup passphrase from Windows Credential Manager.</summary>
    public BackupPassphraseResult? ClearBackupPassphrase()
    {
        if (Send(StudioJson.Op("backup_clear_passphrase")) is not { } json)
        {
            return null;
        }
        var result = StudioJson.BackupPassphrase(json);
        _ = Refresh();
        _status("Cleared saved backup passphrase");
        return result;
    }

    /// <summary>Reports the host machine's AC/battery power state to the backup scheduler.</summary>
    public BackupBatteryResult? SetBatteryState(bool onBattery) =>
        Send(StudioJson.BackupSetBatteryCommand(onBattery), quiet: true) is { } json
            ? StudioJson.BackupBattery(json)
            : null;

    /// <summary>Checks whether a scheduled encrypted backup is due and runs it when eligible.</summary>
    public BackupScheduleCheckResult? CheckBackupSchedule()
    {
        if (Send(StudioJson.Op("backup_check_schedule"), quiet: true) is not { } json)
        {
            return null;
        }
        var result = StudioJson.BackupScheduleCheck(json);
        if (result.Decision == "completed")
        {
            _ = Refresh();
            _status($"Scheduled encrypted backup completed ({result.FileName})");
        }
        return result;
    }

    /// <summary>Creates an encrypted <c>.flashbackup</c> snapshot now using <paramref name="passphrase"/> or the saved vault passphrase.</summary>
    public BackupNowResult? BackupNow(string? passphrase = null, string? directory = null)
    {
        if (Send(StudioJson.BackupNowCommand(passphrase, directory)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.BackupNow(json);
        _ = Refresh();
        _status($"Encrypted backup created: {result.FileName} ({StudioValues.CountsSummary(result.Counts)})");
        return result;
    }

    /// <summary>Lists encrypted <c>.flashbackup</c> archives in the backup folder.</summary>
    public BackupListResult? ListBackups(string? directory = null) =>
        Send(StudioJson.BackupListCommand(directory), quiet: true) is { } json
            ? StudioJson.BackupList(json)
            : null;

    /// <summary>Decrypts and authenticates an encrypted backup in memory without modifying local data.</summary>
    public BackupPreviewSummary? PreviewBackup(string passphrase, string? path = null, string? archiveJson = null) =>
        Send(StudioJson.BackupArchiveCommand("backup_preview", passphrase, path, archiveJson)) is { } json
            ? StudioJson.BackupPreview(json).Preview
            : null;

    /// <summary>Restores an encrypted <c>.flashbackup</c> archive atomically (after writing a pre-restore safety backup).</summary>
    public BackupRestoreResult? RestoreBackup(string passphrase, string? path = null, string? archiveJson = null)
    {
        if (Send(StudioJson.BackupArchiveCommand("backup_restore", passphrase, path, archiveJson)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.BackupRestore(json);
        _ = Refresh();
        _status(result.Restored is { } r
            ? $"Restored encrypted backup ({StudioValues.CountsSummary(r.Counts)})"
            : "Restored encrypted backup");
        return result;
    }

    // -------------------------------------------------------------------------
    // Pillar 4A: BYO-Folder Sync
    // -------------------------------------------------------------------------

    /// <summary>Validates and sets the BYO-Folder sync target path.</summary>
    public ByoSyncFolderResult? SetByoSyncFolder(string folder, bool? enabled = null)
    {
        if (Send(StudioJson.ByoSyncSetFolderCommand(folder, enabled)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ByoSyncFolder(json);
        _ = Refresh();
        _status(string.IsNullOrEmpty(result.Folder) ? "Cleared BYO-Folder sync folder" : "Updated BYO-Folder sync folder");
        return result;
    }

    /// <summary>Runs one atomic BYO-Folder sync pass (LWW merge + lossless conflict preservation).</summary>
    public ByoSyncNowResult? ByoSyncNow()
    {
        if (Send(StudioJson.Op("byo_sync_now")) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ByoSyncNow(json);
        _ = Refresh();
        var conflictSuffix = result.ConflictsTotal > 0 ? $" · {result.ConflictsTotal} conflict{(result.ConflictsTotal == 1 ? "" : "s")}" : "";
        _status($"Folder sync finished: pushed {result.Pushed}, pulled {result.Pulled}{conflictSuffix}");
        return result;
    }

    /// <summary>Lists preserved BYO-Folder sync conflicts.</summary>
    public IReadOnlyList<ByoConflictRecord> ListByoConflicts() =>
        Send(StudioJson.Op("byo_sync_conflicts"), quiet: true) is { } json
            ? StudioJson.ByoSyncConflicts(json).Conflicts
            : [];

    /// <summary>Resolves one BYO-Folder sync conflict (<c>"dismiss"</c> or <c>"restore"</c>).</summary>
    public ByoResolveConflictResult? ResolveByoConflict(string conflictId, string action)
    {
        if (Send(StudioJson.ByoResolveConflictCommand(conflictId, action)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.ByoResolveConflict(json);
        _ = Refresh();
        _status(action == "restore" ? "Restored conflict copy" : "Dismissed conflict");
        return result;
    }

    // -------------------------------------------------------------------------
    // Pillar 4B: Cloud Sync Client-Side E2EE
    // -------------------------------------------------------------------------

    /// <summary>Reads current Cloud Sync E2EE status.</summary>
    public CloudE2eeState? GetE2eeStatus() =>
        Send(StudioJson.Op("e2ee_status"), quiet: true) is { } json ? StudioJson.CloudE2ee(json) : null;

    /// <summary>Enables client-side E2EE, generating and storing a 256-bit Master Key in Credential Manager, and returns the Recovery Key once.</summary>
    public E2eeEnableResult? EnableE2ee()
    {
        if (Send(StudioJson.Op("e2ee_enable")) is not { } json)
        {
            return null;
        }
        var result = StudioJson.E2eeEnable(json);
        _ = Refresh();
        _status($"Cloud Sync E2EE enabled (Key ID {result.KeyFingerprint}) — save your Recovery Key");
        return result;
    }

    /// <summary>Unlocks E2EE on this device using a Recovery Key (<c>FLSH-XXXX-...</c>).</summary>
    public E2eeUnlockResult? UnlockE2ee(string recoveryKey)
    {
        if (Send(StudioJson.E2eeUnlockCommand(recoveryKey)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.E2eeUnlock(json);
        _ = Refresh();
        _status($"Cloud Sync E2EE unlocked (Key ID {result.KeyFingerprint})");
        return result;
    }

    /// <summary>Exports the Crockford Base32 Recovery Key from the local OS vault on explicit user request.</summary>
    public E2eeExportKeyResult? ExportE2eeRecoveryKey() =>
        Send(StudioJson.Op("e2ee_export_recovery_key")) is { } json
            ? StudioJson.E2eeExportKey(json)
            : null;

    /// <summary>Disables client-side E2EE, optionally removing the local master key from the OS vault.</summary>
    public CloudE2eeState? DisableE2ee(bool deleteKey = false)
    {
        if (Send(StudioJson.E2eeDisableCommand(deleteKey)) is not { } json)
        {
            return null;
        }
        var result = StudioJson.CloudE2ee(json);
        _ = Refresh();
        _status(deleteKey ? "Cloud Sync E2EE disabled and local key deleted" : "Cloud Sync E2EE disabled");
        return result;
    }

    /// <summary>Copies a recovery key to the clipboard with concealed/transient markers without ever logging it.</summary>
    public void CopyRecoveryKey(string recoveryKey)
    {
        if (string.IsNullOrWhiteSpace(recoveryKey))
        {
            return;
        }
        _host.CopyConcealed(recoveryKey, err => _status(err ?? "Recovery Key copied to clipboard"));
    }

    private bool ApplyState(StudioState state)
    {
        var previousThemeId = Current.Themes.ActiveThemeId;
        var previousResolved = Current.Themes.ActiveResolved;
        Current = state;
        var next = state.ConfigFingerprint();
        var changed = next != _fingerprint;
        _fingerprint = next;
        if (_livePreview is null
            && (!string.Equals(previousThemeId, state.Themes.ActiveThemeId, StringComparison.Ordinal)
                || !Equals(previousResolved, state.Themes.ActiveResolved)))
        {
            _host.ApplyCustomTheme(state.Themes.ActiveResolved?.ToCustomPalette(ActiveTheme.NextRevision()));
        }
        _host.OnWidgetsChanged(state.Widgets);
        Changed?.Invoke();
        return changed;
    }

    private string? Send(string command, bool quiet = false)
    {
        try
        {
            return _core.Command(command);
        }
        catch (FlashException e)
        {
            if (!quiet)
            {
                _status(e.Message);
            }
            AppLog.Warn($"studio command refused kind={e.Kind}");
            return null;
        }
    }
}

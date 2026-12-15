using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.Studio;

/// <summary>Reads core Milestone M7 Studio JSON payloads and writes JSON commands without reflection (NativeAOT).</summary>
public static class StudioJson
{
    /// <summary>Parses <c>StudioStateJson()</c>.</summary>
    public static StudioState State(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.StudioState) ?? StudioState.Empty;

    /// <summary>Parses <c>theme_list</c>.</summary>
    public static ThemeListResult ThemeList(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemeListResult) ?? new ThemeListResult();

    /// <summary>Parses <c>theme_get</c>.</summary>
    public static ThemeGetResult ThemeGet(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemeGetResult) ?? new ThemeGetResult();

    /// <summary>Parses <c>theme_save</c> or <c>theme_import</c>.</summary>
    public static ThemeSaveResult ThemeSave(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemeSaveResult) ?? new ThemeSaveResult();

    /// <summary>Parses <c>theme_delete</c>.</summary>
    public static ThemeDeleteResult ThemeDelete(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemeDeleteResult) ?? new ThemeDeleteResult();

    /// <summary>Parses <c>theme_activate</c>.</summary>
    public static ThemeActivateResult ThemeActivate(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemeActivateResult) ?? new ThemeActivateResult();

    /// <summary>Parses <c>theme_preview</c>.</summary>
    public static ThemePreviewResult ThemePreview(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemePreviewResult) ?? new ThemePreviewResult();

    /// <summary>Parses <c>theme_export</c>.</summary>
    public static ThemeExportResult ThemeExport(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ThemeExportResult) ?? new ThemeExportResult();

    /// <summary>Parses <c>widgets_snapshot</c>, <c>widgets_set_enabled</c>, or <c>widgets_set_order</c>.</summary>
    public static WidgetsSnapshot Widgets(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.WidgetsSnapshot) ?? WidgetsSnapshot.Empty;

    /// <summary>Parses <c>widgets_toggle_task</c>.</summary>
    public static WidgetToggleTaskResult WidgetToggleTask(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.WidgetToggleTaskResult) ?? new WidgetToggleTaskResult();

    /// <summary>Parses <c>widgets_action</c>.</summary>
    public static WidgetActionOutcome WidgetAction(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.WidgetActionOutcome) ?? new WidgetActionOutcome();

    /// <summary>Parses <c>backup_set_passphrase</c> or <c>backup_clear_passphrase</c>.</summary>
    public static BackupPassphraseResult BackupPassphrase(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupPassphraseResult) ?? new BackupPassphraseResult();

    /// <summary>Parses <c>backup_set_battery_state</c>.</summary>
    public static BackupBatteryResult BackupBattery(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupBatteryResult) ?? new BackupBatteryResult();

    /// <summary>Parses <c>backup_check_schedule</c>.</summary>
    public static BackupScheduleCheckResult BackupScheduleCheck(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupScheduleCheckResult) ?? new BackupScheduleCheckResult();

    /// <summary>Parses <c>backup_now</c>.</summary>
    public static BackupNowResult BackupNow(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupNowResult) ?? new BackupNowResult();

    /// <summary>Parses <c>backup_list</c>.</summary>
    public static BackupListResult BackupList(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupListResult) ?? new BackupListResult();

    /// <summary>Parses <c>backup_preview</c>.</summary>
    public static BackupPreviewResult BackupPreview(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupPreviewResult) ?? new BackupPreviewResult();

    /// <summary>Parses <c>backup_restore</c>.</summary>
    public static BackupRestoreResult BackupRestore(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.BackupRestoreResult) ?? new BackupRestoreResult();

    /// <summary>Parses <c>byo_sync_set_folder</c>.</summary>
    public static ByoSyncFolderResult ByoSyncFolder(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ByoSyncFolderResult) ?? new ByoSyncFolderResult();

    /// <summary>Parses <c>byo_sync_now</c>.</summary>
    public static ByoSyncNowResult ByoSyncNow(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ByoSyncNowResult) ?? new ByoSyncNowResult();

    /// <summary>Parses <c>byo_sync_conflicts</c>.</summary>
    public static ByoSyncConflictsResult ByoSyncConflicts(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ByoSyncConflictsResult) ?? new ByoSyncConflictsResult();

    /// <summary>Parses <c>byo_sync_resolve_conflict</c>.</summary>
    public static ByoResolveConflictResult ByoResolveConflict(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.ByoResolveConflictResult) ?? new ByoResolveConflictResult();

    /// <summary>Parses <c>e2ee_status</c> or <c>e2ee_disable</c>.</summary>
    public static CloudE2eeState CloudE2ee(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.CloudE2eeState) ?? new CloudE2eeState();

    /// <summary>Parses <c>e2ee_enable</c>.</summary>
    public static E2eeEnableResult E2eeEnable(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.E2eeEnableResult) ?? new E2eeEnableResult();

    /// <summary>Parses <c>e2ee_unlock_with_recovery_key</c>.</summary>
    public static E2eeUnlockResult E2eeUnlock(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.E2eeUnlockResult) ?? new E2eeUnlockResult();

    /// <summary>Parses <c>e2ee_export_recovery_key</c>.</summary>
    public static E2eeExportKeyResult E2eeExportKey(string json) =>
        JsonSerializer.Deserialize(json, StudioJsonContext.Default.E2eeExportKeyResult) ?? new E2eeExportKeyResult();

    /// <summary>Builds a command containing only its op.</summary>
    public static string Op(string op) => Command(op, _ => { });

    /// <summary>Builds a command with an <c>id</c> string field.</summary>
    public static string WithId(string op, string id) => Command(op, w => w.WriteString("id", id));

    /// <summary>Builds a <c>theme_save</c> or <c>theme_preview</c> command carrying <paramref name="theme"/>.</summary>
    public static string WithTheme(string op, ThemeDocument theme) => Command(op, w =>
    {
        w.WritePropertyName("theme");
        JsonSerializer.Serialize(w, theme, StudioJsonContext.Default.ThemeDocument);
    });

    /// <summary>Builds a <c>theme_import</c> command.</summary>
    public static string ThemeImportCommand(string rawJson) => Command("theme_import", w =>
        w.WriteString("json", rawJson));

    /// <summary>Builds a <c>widgets_set_enabled</c> command.</summary>
    public static string WidgetsSetEnabledCommand(bool enabled) => Command("widgets_set_enabled", w =>
        w.WriteBoolean("enabled", enabled));

    /// <summary>Builds a <c>widgets_set_order</c> command.</summary>
    public static string WidgetsSetOrderCommand(IReadOnlyList<string> order, IReadOnlyList<string>? pluginSlots = null) => Command("widgets_set_order", w =>
    {
        WriteStringArray(w, "order", order);
        if (pluginSlots is not null)
        {
            WriteStringArray(w, "plugin_slots", pluginSlots);
        }
    });

    /// <summary>Builds a <c>widgets_set_layout</c> command; a null argument leaves that setting as it is.</summary>
    public static string WidgetsSetLayoutCommand(string? layout, string? shortcutDisplay) => Command("widgets_set_layout", w =>
    {
        WriteIfAny(w, "layout", layout);
        WriteIfAny(w, "shortcut_display", shortcutDisplay);
    });

    /// <summary>Builds a <c>widgets_set_size</c> command; a null size clears the override.</summary>
    public static string WidgetsSetSizeCommand(string id, string? size) => Command("widgets_set_size", w =>
    {
        w.WriteString("id", id);
        if (string.IsNullOrWhiteSpace(size))
        {
            w.WriteNull("size");
        }
        else
        {
            w.WriteString("size", size.Trim());
        }
    });

    /// <summary>
    /// Builds a <c>widgets_set_config</c> command that keeps every field of <paramref name="current"/> and sets
    /// <paramref name="key"/> to <paramref name="value"/> (a string, bool or whole number).
    /// </summary>
    public static string WidgetsSetConfigCommand(string id, JsonElement current, string key, object value) => Command("widgets_set_config", w =>
    {
        w.WriteString("id", id);
        w.WriteStartObject("config");
        if (current.ValueKind == JsonValueKind.Object)
        {
            foreach (var field in current.EnumerateObject())
            {
                if (!string.Equals(field.Name, key, StringComparison.Ordinal))
                {
                    field.WriteTo(w);
                }
            }
        }
        switch (value)
        {
            case bool b:
                w.WriteBoolean(key, b);
                break;
            case int n:
                w.WriteNumber(key, n);
                break;
            case long n:
                w.WriteNumber(key, n);
                break;
            default:
                w.WriteString(key, Convert.ToString(value, System.Globalization.CultureInfo.InvariantCulture)?.Trim() ?? "");
                break;
        }
        w.WriteEndObject();
    });

    /// <summary>Builds a <c>widgets_toggle_task</c> command.</summary>
    public static string WidgetsToggleTaskCommand(string taskId) => Command("widgets_toggle_task", w =>
        w.WriteString("task_id", taskId));

    /// <summary>Builds a <c>widgets_action</c> command.</summary>
    public static string WidgetsActionCommand(string id, string? actionId = null, string? actionTarget = null) => Command("widgets_action", w =>
    {
        w.WriteString("id", id);
        WriteIfAny(w, "action_id", actionId);
        WriteIfAny(w, "action_target", actionTarget);
    });

    /// <summary>Builds a <c>backup_set_passphrase</c> command.</summary>
    public static string BackupSetPassphraseCommand(string passphrase) => Command("backup_set_passphrase", w =>
        w.WriteString("passphrase", passphrase));

    /// <summary>Builds a <c>backup_set_battery_state</c> command.</summary>
    public static string BackupSetBatteryCommand(bool onBattery) => Command("backup_set_battery_state", w =>
        w.WriteBoolean("on_battery", onBattery));

    /// <summary>Builds a <c>backup_now</c> command.</summary>
    public static string BackupNowCommand(string? passphrase = null, string? directory = null) => Command("backup_now", w =>
    {
        if (!string.IsNullOrEmpty(passphrase))
        {
            w.WriteString("passphrase", passphrase);
        }
        WriteIfAny(w, "directory", directory);
    });

    /// <summary>Builds a <c>backup_list</c> command.</summary>
    public static string BackupListCommand(string? directory = null) => Command("backup_list", w =>
        WriteIfAny(w, "directory", directory));

    /// <summary>Builds a <c>backup_preview</c> or <c>backup_restore</c> command.</summary>
    public static string BackupArchiveCommand(string op, string passphrase, string? path = null, string? archiveJson = null) => Command(op, w =>
    {
        w.WriteString("passphrase", passphrase);
        if (!string.IsNullOrWhiteSpace(archiveJson))
        {
            w.WriteString("archive_json", archiveJson);
        }
        else if (!string.IsNullOrWhiteSpace(path))
        {
            w.WriteString("path", path.Trim());
        }
    });

    /// <summary>Builds a <c>byo_sync_set_folder</c> command.</summary>
    public static string ByoSyncSetFolderCommand(string folder, bool? enabled = null) => Command("byo_sync_set_folder", w =>
    {
        w.WriteString("folder", folder.Trim());
        if (enabled is { } e)
        {
            w.WriteBoolean("enabled", e);
        }
    });

    /// <summary>Builds a <c>byo_sync_resolve_conflict</c> command (<c>action</c> is <c>"dismiss"</c> or <c>"restore"</c>).</summary>
    public static string ByoResolveConflictCommand(string conflictId, string action) => Command("byo_sync_resolve_conflict", w =>
    {
        w.WriteString("conflict_id", conflictId);
        w.WriteString("action", action);
    });

    /// <summary>Builds an <c>e2ee_unlock_with_recovery_key</c> command.</summary>
    public static string E2eeUnlockCommand(string recoveryKey) => Command("e2ee_unlock_with_recovery_key", w =>
        w.WriteString("recovery_key", recoveryKey.Trim()));

    /// <summary>Builds an <c>e2ee_disable</c> command.</summary>
    public static string E2eeDisableCommand(bool deleteKey = false) => Command("e2ee_disable", w =>
        w.WriteBoolean("delete_key", deleteKey));

    private static string Command(string op, Action<Utf8JsonWriter> fields)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var w = new Utf8JsonWriter(buffer))
        {
            w.WriteStartObject();
            w.WriteString("op", op);
            fields(w);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    private static void WriteStringArray(Utf8JsonWriter w, string name, IReadOnlyList<string> values)
    {
        w.WriteStartArray(name);
        foreach (var value in values)
        {
            w.WriteStringValue(value);
        }
        w.WriteEndArray();
    }

    private static void WriteIfAny(Utf8JsonWriter w, string name, string? value)
    {
        if (!string.IsNullOrWhiteSpace(value))
        {
            w.WriteString(name, value.Trim());
        }
    }
}

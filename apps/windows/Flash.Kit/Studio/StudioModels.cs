using System.Text.Json.Serialization;
using Flash.Kit.Look;

namespace Flash.Kit.Studio;

/// <summary>Glass surface parameters inside a <c>.flashtheme</c> v1 document.</summary>
public sealed record ThemeGlass
{
    /// <summary>Background surface opacity (<c>0.20..=0.95</c>).</summary>
    [JsonPropertyName("opacity")]
    public float GlassOpacity { get; set; } = StudioValues.DefaultGlassOpacity;

    /// <summary>Optional tint overlay alpha (<c>0.0..=0.40</c>).</summary>
    [JsonPropertyName("tint_alpha")]
    public float TintAlpha { get; set; } = StudioValues.DefaultGlassTintAlpha;

    /// <summary>Blur style: <c>"regular"</c> or <c>"clear"</c>.</summary>
    [JsonPropertyName("blur_style")]
    public string BlurStyle { get; set; } = StudioValues.BlurRegular;
}

/// <summary>Core swatches and optional 31-role overrides inside a <c>.flashtheme</c> v1 document.</summary>
public sealed record ThemePaletteInput
{
    /// <summary>Primary window surface (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("surface")]
    public string Surface { get; set; } = "#141414";

    /// <summary>Elevated surface for popovers/cards (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("surface_elevated")]
    public string SurfaceElevated { get; set; } = "#1C1C1C";

    /// <summary>Divider / border color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("border")]
    public string Border { get; set; } = "#2F2F2F";

    /// <summary>Primary text color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("text_primary")]
    public string TextPrimary { get; set; } = "#F2F2F2";

    /// <summary>Secondary text color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("text_secondary")]
    public string TextSecondary { get; set; } = "#A6A6A6";

    /// <summary>Primary accent fill color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("accent")]
    public string Accent { get; set; } = "#FF6363";

    /// <summary>Optional danger status color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("status_danger")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StatusDanger { get; set; }

    /// <summary>Optional success status color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("status_success")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StatusSuccess { get; set; }

    /// <summary>Optional warning status color (<c>#RRGGBB</c>).</summary>
    [JsonPropertyName("status_warning")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? StatusWarning { get; set; }

    /// <summary>Optional explicit overrides for any of the 31 semantic roles.</summary>
    [JsonPropertyName("overrides")]
    public Dictionary<string, string> Overrides { get; set; } = new(StringComparer.Ordinal);
}

/// <summary>Canonical <c>.flashtheme</c> v1 JSON document.</summary>
public sealed record ThemeDocument
{
    /// <summary>Always <c>"flash-theme"</c>.</summary>
    [JsonPropertyName("format")]
    public string Format { get; set; } = StudioValues.ThemeFormat;

    /// <summary>Schema version (<c>1</c>).</summary>
    [JsonPropertyName("version")]
    public uint Version { get; set; } = StudioValues.ThemeVersion;

    /// <summary>Lowercase theme slug (<c>[a-z0-9][a-z0-9_-]{0,47}</c>).</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "my-custom-theme";

    /// <summary>Display name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "My Custom Theme";

    /// <summary>Optional author name.</summary>
    [JsonPropertyName("author")]
    public string Author { get; set; } = "";

    /// <summary>Fixed polarity: <c>"dark"</c> or <c>"light"</c>.</summary>
    [JsonPropertyName("appearance")]
    public string Appearance { get; set; } = StudioValues.AppearanceDark;

    /// <summary>Glass surface parameters.</summary>
    [JsonPropertyName("glass")]
    public ThemeGlass Glass { get; set; } = new();

    /// <summary>Core swatches and optional overrides.</summary>
    [JsonPropertyName("palette")]
    public ThemePaletteInput Palette { get; set; } = new();
}

/// <summary>Complete core-derived 31-role palette consumed directly by <see cref="CustomThemePalette"/>.</summary>
public sealed record ResolvedPalette
{
    /// <summary>Theme slug.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Display name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Author name.</summary>
    [JsonPropertyName("author")]
    public string Author { get; set; } = "";

    /// <summary><c>"dark"</c> or <c>"light"</c>.</summary>
    [JsonPropertyName("appearance")]
    public string Appearance { get; set; } = StudioValues.AppearanceDark;

    /// <summary>Convenience polarity boolean (<c>appearance == "dark"</c>).</summary>
    [JsonPropertyName("is_dark")]
    public bool IsDark { get; set; } = true;

    /// <summary>Clamped glass surface opacity (<c>0.20..=0.95</c>).</summary>
    [JsonPropertyName("glass_opacity")]
    public float GlassOpacity { get; set; } = StudioValues.DefaultGlassOpacity;

    /// <summary>Clamped glass tint alpha (<c>0.0..=0.40</c>).</summary>
    [JsonPropertyName("glass_tint_alpha")]
    public float GlassTintAlpha { get; set; } = StudioValues.DefaultGlassTintAlpha;

    /// <summary><c>"regular"</c> or <c>"clear"</c>.</summary>
    [JsonPropertyName("blur_style")]
    public string BlurStyle { get; set; } = StudioValues.BlurRegular;

    /// <summary>All 31 semantic roles formatted as <c>#RRGGBB</c>.</summary>
    [JsonPropertyName("roles")]
    public Dictionary<string, string> Roles { get; set; } = new(StringComparer.Ordinal);

    /// <summary>All 31 semantic roles as <c>0xRRGGBB</c> integers.</summary>
    [JsonPropertyName("roles_rgb")]
    public Dictionary<string, uint> RolesRgb { get; set; } = new(StringComparer.Ordinal);

    /// <summary>Converts this core-resolved palette into a <see cref="CustomThemePalette"/> for <see cref="ThemeResolution"/>.</summary>
    public CustomThemePalette ToCustomPalette(ulong revision = 0) =>
        CustomThemePalette.FromRoleMaps(
            Id, Name, IsDark, GlassOpacity, GlassTintAlpha, BlurStyle, RolesRgb, Roles, revision);
}

/// <summary>One evaluated WCAG 2.1 AA contrast pair.</summary>
public sealed record ContrastCheck
{
    /// <summary>Pair identifier (<c>"text_primary/surface"</c>, etc.).</summary>
    [JsonPropertyName("pair")]
    public string Pair { get; set; } = "";

    /// <summary>Foreground semantic role key.</summary>
    [JsonPropertyName("foreground_role")]
    public string ForegroundRole { get; set; } = "";

    /// <summary>Background semantic role key.</summary>
    [JsonPropertyName("background_role")]
    public string BackgroundRole { get; set; } = "";

    /// <summary>Computed WCAG 2.1 contrast ratio (<c>1.0..=21.0</c>).</summary>
    [JsonPropertyName("ratio")]
    public double Ratio { get; set; }

    /// <summary>Minimum threshold (<c>4.5</c> for AA text, <c>1.5</c> advisory for borders).</summary>
    [JsonPropertyName("min_ratio")]
    public double MinRatio { get; set; }

    /// <summary>True when <c>ratio &gt;= min_ratio</c>.</summary>
    [JsonPropertyName("pass")]
    public bool Pass { get; set; }

    /// <summary>Advisory checks inform the author without failing overall AA status.</summary>
    [JsonPropertyName("advisory")]
    public bool Advisory { get; set; }
}

/// <summary>Complete WCAG 2.1 AA contrast report for a resolved theme palette.</summary>
public sealed record ContrastReport
{
    /// <summary>Empty default report.</summary>
    public static ContrastReport Empty { get; } = new();

    /// <summary>True iff all mandatory AA checks pass.</summary>
    [JsonPropertyName("passes_aa")]
    public bool PassesAa { get; set; }

    /// <summary>Individual pair checks.</summary>
    [JsonPropertyName("checks")]
    public IReadOnlyList<ContrastCheck> Checks { get; set; } = [];
}

/// <summary>Saved custom theme entry returned by <c>studio_state_json</c> and <c>theme_list</c>.</summary>
public sealed record ThemeSummary
{
    /// <summary>Theme slug.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Display name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>Author name.</summary>
    [JsonPropertyName("author")]
    public string Author { get; set; } = "";

    /// <summary><c>"dark"</c> or <c>"light"</c>.</summary>
    [JsonPropertyName("appearance")]
    public string Appearance { get; set; } = StudioValues.AppearanceDark;

    /// <summary>True when all mandatory WCAG 2.1 AA checks pass.</summary>
    [JsonPropertyName("passes_aa")]
    public bool PassesAa { get; set; }

    /// <summary>Resolved 31-role palette.</summary>
    [JsonPropertyName("resolved")]
    public ResolvedPalette Resolved { get; set; } = new();

    /// <summary>Original editable <c>.flashtheme</c> document.</summary>
    [JsonPropertyName("document")]
    public ThemeDocument Document { get; set; } = new();
}

/// <summary>Theme Studio section inside <see cref="StudioState"/>.</summary>
public sealed record ThemeStudioState
{
    /// <summary>Active custom theme slug, or empty string when using a curated <c>[ui] theme</c>.</summary>
    [JsonPropertyName("active_theme_id")]
    public string ActiveThemeId { get; set; } = "";

    /// <summary>Whether live preview across windows is enabled.</summary>
    [JsonPropertyName("live_preview")]
    public bool LivePreview { get; set; } = true;

    /// <summary>Resolved 31-role palette of the active custom theme, or null.</summary>
    [JsonPropertyName("active_resolved")]
    public ResolvedPalette? ActiveResolved { get; set; }

    /// <summary>All saved custom <c>.flashtheme</c> entries.</summary>
    [JsonPropertyName("themes")]
    public IReadOnlyList<ThemeSummary> Themes { get; set; } = [];
}

/// <summary>Response of <c>theme_preview</c> / <c>theme_preview_contrast</c>.</summary>
public sealed record ThemePreviewResult
{
    /// <summary>Resolved 31-role palette.</summary>
    [JsonPropertyName("resolved")]
    public ResolvedPalette Resolved { get; set; } = new();

    /// <summary>WCAG 2.1 AA contrast report.</summary>
    [JsonPropertyName("contrast")]
    public ContrastReport Contrast { get; set; } = new();
}

/// <summary>Response of <c>theme_save</c> or <c>theme_import</c>.</summary>
public sealed record ThemeSaveResult
{
    /// <summary>Saved theme summary.</summary>
    [JsonPropertyName("theme")]
    public ThemeSummary Theme { get; set; } = new();

    /// <summary>WCAG 2.1 AA contrast report.</summary>
    [JsonPropertyName("contrast")]
    public ContrastReport Contrast { get; set; } = new();
}

/// <summary>Response of <c>theme_delete</c>.</summary>
public sealed record ThemeDeleteResult
{
    /// <summary>True on success.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>True if the deleted theme had been active and was cleared.</summary>
    [JsonPropertyName("cleared_active")]
    public bool ClearedActive { get; set; }
}

/// <summary>Response of <c>theme_activate</c>.</summary>
public sealed record ThemeActivateResult
{
    /// <summary>Newly active custom theme id, or empty string for built-in.</summary>
    [JsonPropertyName("active_theme_id")]
    public string ActiveThemeId { get; set; } = "";

    /// <summary>Resolved palette of the active custom theme, or null when reverted to built-in.</summary>
    [JsonPropertyName("resolved")]
    public ResolvedPalette? Resolved { get; set; }
}

/// <summary>Response of <c>theme_export</c>.</summary>
public sealed record ThemeExportResult
{
    /// <summary>Theme slug.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Suggested filename (<c>&lt;id&gt;.flashtheme</c>).</summary>
    [JsonPropertyName("file_name")]
    public string FileName { get; set; } = "";

    /// <summary>Canonical pretty-printed <c>.flashtheme</c> JSON.</summary>
    [JsonPropertyName("json")]
    public string Json { get; set; } = "";
}

/// <summary>Response of <c>theme_list</c>.</summary>
public sealed record ThemeListResult
{
    /// <summary>Active custom theme slug.</summary>
    [JsonPropertyName("active_theme_id")]
    public string ActiveThemeId { get; set; } = "";

    /// <summary>Saved custom themes.</summary>
    [JsonPropertyName("themes")]
    public IReadOnlyList<ThemeSummary> Themes { get; set; } = [];
}

/// <summary>Response of <c>theme_get</c>.</summary>
public sealed record ThemeGetResult
{
    /// <summary>Loaded theme summary.</summary>
    [JsonPropertyName("theme")]
    public ThemeSummary? Theme { get; set; }
}

/// <summary>One compact live widget card rendered in the opt-in Root Search widget strip.</summary>
public sealed record WidgetCard
{
    /// <summary>Widget id (<c>"next_event"</c>, <c>"now_playing"</c>, <c>"focus"</c>, <c>"pinned_notes"</c>, <c>"ai_sessions"</c>, or <c>"plugin:&lt;id&gt;"</c>).</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Kind category.</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "";

    /// <summary>1-based quick-access slot (<c>1..=9</c>).</summary>
    [JsonPropertyName("slot")]
    public byte Slot { get; set; }

    /// <summary>Primary label.</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>Secondary detail line.</summary>
    [JsonPropertyName("subtitle")]
    public string Subtitle { get; set; } = "";

    /// <summary>Compact status badge.</summary>
    [JsonPropertyName("badge")]
    public string Badge { get; set; } = "";

    /// <summary>Semantic icon token (<c>"calendar"</c>, <c>"music"</c>, <c>"focus"</c>, <c>"note"</c>, <c>"sparkles"</c>, <c>"puzzle"</c>).</summary>
    [JsonPropertyName("icon")]
    public string Icon { get; set; } = "";

    /// <summary>Highlights active live state.</summary>
    [JsonPropertyName("active")]
    public bool Active { get; set; }

    /// <summary>Primary click/shortcut action id.</summary>
    [JsonPropertyName("action_id")]
    public string ActionId { get; set; } = "";

    /// <summary>Optional target argument for <see cref="ActionId"/>.</summary>
    [JsonPropertyName("action_target")]
    public string ActionTarget { get; set; } = "";

    /// <summary>Optional secondary quick action id.</summary>
    [JsonPropertyName("secondary_action_id")]
    public string? SecondaryActionId { get; set; }
}

/// <summary>Complete snapshot of the opt-in Root Search widget strip (<c>[widgets] enabled = false</c> by default).</summary>
public sealed record WidgetsSnapshot
{
    /// <summary>Empty disabled default snapshot.</summary>
    public static WidgetsSnapshot Empty { get; } = new();

    /// <summary>Mirrors <c>[widgets] enabled</c> (<c>false</c> by default).</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>Mirrors <c>[widgets] compact</c>.</summary>
    [JsonPropertyName("compact")]
    public bool Compact { get; set; } = true;

    /// <summary>Mirrors <c>[widgets] show_shortcuts</c>.</summary>
    [JsonPropertyName("show_shortcuts")]
    public bool ShowShortcuts { get; set; } = true;

    /// <summary>Ordered enabled built-in widget ids.</summary>
    [JsonPropertyName("order")]
    public IReadOnlyList<string> Order { get; set; } = StudioValues.DefaultWidgetOrder;

    /// <summary>Optional plugin widget ids.</summary>
    [JsonPropertyName("plugin_slots")]
    public IReadOnlyList<string> PluginSlots { get; set; } = [];

    /// <summary>Live widget cards in display order (always empty when <see cref="Enabled"/> is false).</summary>
    [JsonPropertyName("cards")]
    public IReadOnlyList<WidgetCard> Cards { get; set; } = [];
}

/// <summary>Result of dispatching a widget click or <c>Ctrl+Alt+1..9</c> / <c>Alt+1..9</c> shortcut.</summary>
public sealed record WidgetActionOutcome
{
    /// <summary>Native dispatch kind: <c>"open_url"</c>, <c>"flash_command"</c>, <c>"show_scope"</c>, <c>"system"</c>, or <c>"none"</c>.</summary>
    [JsonPropertyName("dispatch")]
    public string Dispatch { get; set; } = "none";

    /// <summary>Target command, scope, or URL.</summary>
    [JsonPropertyName("target")]
    public string Target { get; set; } = "";

    /// <summary>Optional secondary argument.</summary>
    [JsonPropertyName("arg")]
    public string Arg { get; set; } = "";
}

/// <summary>Redacted Milestone M7 Studio state snapshot returned by <c>StudioStateJson()</c> (never holds passphrases or recovery keys).</summary>
public sealed record StudioState
{
    /// <summary>Empty default state before the core answers.</summary>
    public static StudioState Empty { get; } = new();

    /// <summary>Theme Studio state and saved custom themes.</summary>
    [JsonPropertyName("themes")]
    public ThemeStudioState Themes { get; set; } = new();

    /// <summary>Opt-in Root Search Widgets snapshot.</summary>
    [JsonPropertyName("widgets")]
    public WidgetsSnapshot Widgets { get; set; } = new();

    /// <summary>Scheduled encrypted local backups state.</summary>
    [JsonPropertyName("backup")]
    public BackupState Backup { get; set; } = new();

    /// <summary>BYO-Folder Sync state.</summary>
    [JsonPropertyName("byo_sync")]
    public ByoSyncState ByoSync { get; set; } = new();

    /// <summary>Cloud Sync Client-Side E2EE state.</summary>
    [JsonPropertyName("cloud_e2ee")]
    public CloudE2eeState CloudE2ee { get; set; } = new();

    /// <summary>Redacted structural fingerprint for suppressing redundant UI rebuilds.</summary>
    public string ConfigFingerprint() => string.Join('\u001f',
        Themes.ActiveThemeId, Themes.LivePreview,
        string.Join(',', Themes.Themes.Select(t => $"{t.Id}:{t.Name}:{t.Appearance}:{(t.PassesAa ? 1 : 0)}")),
        Widgets.Enabled, Widgets.Compact, Widgets.ShowShortcuts,
        string.Join(',', Widgets.Order), string.Join(',', Widgets.PluginSlots),
        string.Join('|', Widgets.Cards.Select(c => $"{c.Id}:{c.Slot}:{c.Title}:{c.Badge}:{(c.Active ? 1 : 0)}")),
        Backup.Enabled, Backup.Schedule, Backup.KeepLastN, Backup.SkipOnBattery, Backup.OnBattery,
        Backup.HasSavedPassphrase, Backup.LastBackupMs, Backup.LastStatus, Backup.BackupCount,
        ByoSync.Enabled, ByoSync.AutoWatch, ByoSync.Watching,
        ByoSync.Settings, ByoSync.Snippets, ByoSync.Quicklinks, ByoSync.Notes, ByoSync.Themes, ByoSync.AiCommands,
        ByoSync.LastSyncMs, ByoSync.ConflictsCount,
        CloudE2ee.Enabled, CloudE2ee.HasLocalKey, CloudE2ee.KeyFingerprint, CloudE2ee.SyncEnabled, CloudE2ee.KeyMissingError);
}

/// <summary>Constants, picker options, validation helpers, and human-readable summaries for Milestone M7 Studio.</summary>
public static class StudioValues
{
    /// <summary>Canonical <c>.flashtheme</c> format marker.</summary>
    public const string ThemeFormat = "flash-theme";

    /// <summary>Current <c>.flashtheme</c> schema version.</summary>
    public const uint ThemeVersion = 1;

    /// <summary>Dark theme appearance value.</summary>
    public const string AppearanceDark = "dark";

    /// <summary>Light theme appearance value.</summary>
    public const string AppearanceLight = "light";

    /// <summary>Regular glass blur style.</summary>
    public const string BlurRegular = "regular";

    /// <summary>Clear glass blur style.</summary>
    public const string BlurClear = "clear";

    /// <summary>Default glass opacity.</summary>
    public const float DefaultGlassOpacity = 0.78f;

    /// <summary>Default glass tint alpha.</summary>
    public const float DefaultGlassTintAlpha = 0.12f;

    /// <summary>Backup schedule values.</summary>
    public const string ScheduleOff = "off", ScheduleDaily = "daily", ScheduleWeekly = "weekly", ScheduleMonthly = "monthly";

    /// <summary>Minimum passphrase length accepted by the core for encrypted backups.</summary>
    public const int MinBackupPassphraseLength = 8;

    /// <summary>Maximum number of widget slots.</summary>
    public const int MaxWidgetSlots = 9;

    /// <summary>Default built-in widget order matching <c>m7_schema.rs</c>.</summary>
    public static IReadOnlyList<string> DefaultWidgetOrder { get; } =
    [
        "next_event",
        "now_playing",
        "focus",
        "pinned_notes",
        "ai_sessions",
    ];

    /// <summary>All built-in widgets with display labels.</summary>
    public static IReadOnlyList<(string Id, string Label)> BuiltinWidgets { get; } =
    [
        ("next_event", "Next Calendar Event"),
        ("now_playing", "Now Playing"),
        ("focus", "Flash Focus"),
        ("pinned_notes", "Pinned Notes"),
        ("ai_sessions", "Flash AI Sessions"),
    ];

    /// <summary>Theme appearance choices.</summary>
    public static IReadOnlyList<(string Value, string Label)> Appearances { get; } =
    [
        (AppearanceDark, "Dark"),
        (AppearanceLight, "Light"),
    ];

    /// <summary>Glass blur style choices.</summary>
    public static IReadOnlyList<(string Value, string Label)> BlurStyles { get; } =
    [
        (BlurRegular, "Regular"),
        (BlurClear, "Clear"),
    ];

    /// <summary>Encrypted backup schedule choices.</summary>
    public static IReadOnlyList<(string Value, string Label)> BackupSchedules { get; } =
    [
        (ScheduleOff, "Off"),
        (ScheduleDaily, "Daily"),
        (ScheduleWeekly, "Weekly"),
        (ScheduleMonthly, "Monthly"),
    ];

    /// <summary>Returns a starter custom dark <c>.flashtheme</c> template that passes WCAG 2.1 AA.</summary>
    public static ThemeDocument StarterTheme(string id = "ocean-studio", string name = "Ocean Studio") => new()
    {
        Format = ThemeFormat,
        Version = ThemeVersion,
        Id = id,
        Name = name,
        Author = "",
        Appearance = AppearanceDark,
        Glass = new ThemeGlass
        {
            GlassOpacity = DefaultGlassOpacity,
            TintAlpha = DefaultGlassTintAlpha,
            BlurStyle = BlurRegular,
        },
        Palette = new ThemePaletteInput
        {
            Surface = "#101622",
            SurfaceElevated = "#192234",
            Border = "#31415E",
            TextPrimary = "#F3F6FC",
            TextSecondary = "#B2C0D9",
            Accent = "#529BFF",
            StatusDanger = "#FF6B6B",
            StatusSuccess = "#4CD964",
            StatusWarning = "#FFC145",
        },
    };

    /// <summary>True when <paramref name="schedule"/> is one of off, daily, weekly, or monthly.</summary>
    public static bool IsValidBackupSchedule(string? schedule) =>
        schedule is ScheduleOff or ScheduleDaily or ScheduleWeekly or ScheduleMonthly;

    /// <summary>Human-readable label for a built-in widget id.</summary>
    public static string WidgetLabel(string id)
    {
        foreach (var (wid, label) in BuiltinWidgets)
        {
            if (string.Equals(wid, id, StringComparison.Ordinal))
            {
                return label;
            }
        }
        return id.StartsWith("plugin:", StringComparison.Ordinal) ? $"Plugin: {id["plugin:".Length..]}" : id;
    }

    /// <summary>Human-readable summary for Cloud Sync E2EE state (never contains recovery keys).</summary>
    public static string E2eeSummary(CloudE2eeState state)
    {
        if (state.KeyMissingError)
        {
            return "Encrypted sync data detected — unlock with your Recovery Key to decrypt on this device.";
        }
        if (!state.Enabled)
        {
            return "Off (standard TLS + server-side encryption). Enable for zero-knowledge client-side encryption.";
        }
        var fp = string.IsNullOrEmpty(state.KeyFingerprint) ? "pending" : state.KeyFingerprint;
        var keyNote = state.HasLocalKey ? "Master Key stored in Windows Credential Manager" : "Local key missing — unlock required";
        return $"Enabled · Key ID {fp} · {keyNote}";
    }

    /// <summary>Human-readable summary of backup counts.</summary>
    public static string CountsSummary(BackupMetaCounts counts) =>
        $"{counts.Snippets} snippets, {counts.Quicklinks} quicklinks, {counts.Notes} notes, {counts.Tasks} tasks, {counts.Themes} themes, {counts.AiCommands} AI commands";

    /// <summary>Maps a widget card semantic icon token to a <c>SymbolNames</c> key.</summary>
    public static string WidgetSymbolName(string icon) => icon switch
    {
        "calendar" => "Calendar",
        "music" => "Audio",
        "focus" => "Target",
        "note" => "Document",
        "sparkles" => "Comment",
        "puzzle" => "AllApps",
        _ => "ViewAll",
    };
}

/// <summary>Source-generated serializer for Milestone M7 Studio JSON payloads (zero reflection under NativeAOT).</summary>
[JsonSerializable(typeof(StudioState))]
[JsonSerializable(typeof(ThemeStudioState))]
[JsonSerializable(typeof(ThemeDocument))]
[JsonSerializable(typeof(ThemeSummary))]
[JsonSerializable(typeof(ResolvedPalette))]
[JsonSerializable(typeof(ContrastReport))]
[JsonSerializable(typeof(ThemePreviewResult))]
[JsonSerializable(typeof(ThemeSaveResult))]
[JsonSerializable(typeof(ThemeDeleteResult))]
[JsonSerializable(typeof(ThemeActivateResult))]
[JsonSerializable(typeof(ThemeExportResult))]
[JsonSerializable(typeof(ThemeListResult))]
[JsonSerializable(typeof(ThemeGetResult))]
[JsonSerializable(typeof(WidgetsSnapshot))]
[JsonSerializable(typeof(WidgetActionOutcome))]
[JsonSerializable(typeof(BackupNowResult))]
[JsonSerializable(typeof(BackupListResult))]
[JsonSerializable(typeof(BackupPreviewResult))]
[JsonSerializable(typeof(BackupRestoreResult))]
[JsonSerializable(typeof(BackupScheduleCheckResult))]
[JsonSerializable(typeof(BackupPassphraseResult))]
[JsonSerializable(typeof(BackupBatteryResult))]
[JsonSerializable(typeof(ByoSyncFolderResult))]
[JsonSerializable(typeof(ByoSyncNowResult))]
[JsonSerializable(typeof(ByoSyncConflictsResult))]
[JsonSerializable(typeof(ByoResolveConflictResult))]
[JsonSerializable(typeof(CloudE2eeState))]
[JsonSerializable(typeof(E2eeEnableResult))]
[JsonSerializable(typeof(E2eeUnlockResult))]
[JsonSerializable(typeof(E2eeExportKeyResult))]
internal sealed partial class StudioJsonContext : JsonSerializerContext;

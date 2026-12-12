using System.Buffers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Flash.Kit.Focus;

/// <summary>The phase of the one Focus session the core keeps.</summary>
public enum FocusStatus
{
    /// <summary>No session.</summary>
    Idle,
    /// <summary>Counting down and enforcing.</summary>
    Active,
    /// <summary>The countdown and enforcement are held.</summary>
    Paused,
    /// <summary>Enforcement is held until the snooze ends; the countdown runs on.</summary>
    Snoozed,
}

/// <summary>The core's string values of Focus modes and snooze policies, with what the user reads.</summary>
public static class FocusValues
{
    /// <summary>Blocks the listed apps.</summary>
    public const string Block = "block";

    /// <summary>Allows only the listed apps.</summary>
    public const string Allow = "allow";

    /// <summary>The modes in picker order.</summary>
    public static IReadOnlyList<(string Value, string Label)> Modes { get; } = [(Block, "Block listed apps"), (Allow, "Allow only listed apps")];

    /// <summary>The snooze policies in picker order; "none" refuses every snooze.</summary>
    public static IReadOnlyList<(string Value, string Label)> SnoozePolicies { get; } =
        [("none", "Never (strict)"), ("1m", "1 minute"), ("3m", "3 minutes"), ("5m", "5 minutes"), ("10m", "10 minutes")];

    /// <summary>The session lengths the pickers offer, in minutes.</summary>
    public static IReadOnlyList<int> DurationChoices { get; } = [15, 25, 30, 45, 60, 90, 120];

    /// <summary>The status a core string names; an unknown one reads as idle.</summary>
    public static FocusStatus ParseStatus(string? raw) => raw switch
    {
        "active" => FocusStatus.Active,
        "paused" => FocusStatus.Paused,
        "snoozed" => FocusStatus.Snoozed,
        _ => FocusStatus.Idle,
    };

    /// <summary>The mode a setting holds; anything but "allow" blocks, as the core reads it.</summary>
    public static string ParseMode(string? raw) => string.Equals(raw?.Trim(), Allow, StringComparison.OrdinalIgnoreCase) ? Allow : Block;

    /// <summary>The snooze policy a setting holds; an unknown one is the core's default.</summary>
    public static string ParseSnooze(string? raw)
    {
        var value = raw?.Trim().ToLowerInvariant();
        return SnoozePolicies.Any(p => p.Value == value) ? value! : "5m";
    }
}

/// <summary>An app Focus closed, so it can be opened again when the session ends. Snake case, as the core
/// stores it.</summary>
/// <param name="AppId">The AUMID, else the lower-case exe name.</param>
/// <param name="LaunchPath">The executable to start again, or empty.</param>
/// <param name="Name">What the user calls the app.</param>
public sealed record RestoreApp(
    [property: JsonPropertyName("app_id")] string AppId,
    [property: JsonPropertyName("launch_path")] string LaunchPath = "",
    [property: JsonPropertyName("name")] string Name = "");

/// <summary>One saved Focus category. Snake case, as the core stores and exports it.</summary>
public sealed record FocusCategory
{
    /// <summary>The stable id; empty lets the core derive one from the name.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>The name.</summary>
    [JsonPropertyName("name")]
    public string Name { get; set; } = "";

    /// <summary>"block" or "allow".</summary>
    [JsonPropertyName("mode")]
    public string Mode { get; set; } = FocusValues.Block;

    /// <summary>App ids the mode applies to.</summary>
    [JsonPropertyName("apps")]
    public IReadOnlyList<string> Apps { get; set; } = [];

    /// <summary>Domains for a browser bridge.</summary>
    [JsonPropertyName("urls")]
    public IReadOnlyList<string> Urls { get; set; } = [];

    /// <summary>Turn on Focus Dimmer with this category.</summary>
    [JsonPropertyName("pair_dimmer")]
    public bool PairDimmer { get; set; }

    /// <summary>Start Ambient Noise with this category.</summary>
    [JsonPropertyName("pair_ambient")]
    public bool PairAmbient { get; set; }

    /// <summary>Start a timer with this category.</summary>
    [JsonPropertyName("pair_pomodoro")]
    public bool PairPomodoro { get; set; }

    /// <summary>When the core last saved it.</summary>
    [JsonPropertyName("updated_at_ms")]
    public long UpdatedAtMs { get; set; }
}

/// <summary>The core's Focus state payload (camel case).</summary>
public sealed record FocusState
{
    /// <summary>The idle state, before the core answered.</summary>
    public static FocusState Idle { get; } = new();

    /// <summary>"idle", "active", "paused" or "snoozed".</summary>
    [JsonPropertyName("status")]
    public string StatusText { get; set; } = "idle";

    /// <summary>The phase.</summary>
    [JsonIgnore]
    public FocusStatus Status => FocusValues.ParseStatus(StatusText);

    /// <summary>Whether a session exists (active, paused or snoozed).</summary>
    [JsonIgnore]
    public bool IsRunning => Status != FocusStatus.Idle;

    /// <summary>The category id, empty when idle.</summary>
    [JsonPropertyName("categoryId")]
    public string CategoryId { get; set; } = "";

    /// <summary>The category name, empty when idle.</summary>
    [JsonPropertyName("categoryName")]
    public string CategoryName { get; set; } = "";

    /// <summary>"block" or "allow".</summary>
    [JsonPropertyName("mode")]
    public string Mode { get; set; } = FocusValues.Block;

    /// <summary>Unix ms the session started.</summary>
    [JsonPropertyName("startedAtMs")]
    public long StartedAtMs { get; set; }

    /// <summary>Unix ms the session ends.</summary>
    [JsonPropertyName("endsAtMs")]
    public long EndsAtMs { get; set; }

    /// <summary>Unix ms of the pause, or 0.</summary>
    [JsonPropertyName("pausedAtMs")]
    public long PausedAtMs { get; set; }

    /// <summary>Unix ms the snooze ends, or 0.</summary>
    [JsonPropertyName("snoozeUntilMs")]
    public long SnoozeUntilMs { get; set; }

    /// <summary>Seconds left in the session.</summary>
    [JsonPropertyName("remainingSeconds")]
    public long RemainingSeconds { get; set; }

    /// <summary>Seconds left in the snooze.</summary>
    [JsonPropertyName("snoozeRemainingSeconds")]
    public long SnoozeRemainingSeconds { get; set; }

    /// <summary>The session's snooze policy.</summary>
    [JsonPropertyName("snoozePolicy")]
    public string SnoozePolicy { get; set; } = "5m";

    /// <summary>The session's app ids.</summary>
    [JsonPropertyName("apps")]
    public IReadOnlyList<string> Apps { get; set; } = [];

    /// <summary>The session's domains.</summary>
    [JsonPropertyName("urls")]
    public IReadOnlyList<string> Urls { get; set; } = [];

    /// <summary>Apps closed during the session, to open again at the end.</summary>
    [JsonPropertyName("restoreApps")]
    public IReadOnlyList<RestoreApp> RestoreApps { get; set; } = [];

    /// <summary>Focus Dimmer pairing.</summary>
    [JsonPropertyName("pairDimmer")]
    public bool PairDimmer { get; set; }

    /// <summary>Ambient Noise pairing.</summary>
    [JsonPropertyName("pairAmbient")]
    public bool PairAmbient { get; set; }

    /// <summary>Timer pairing.</summary>
    [JsonPropertyName("pairPomodoro")]
    public bool PairPomodoro { get; set; }

    /// <summary>The core's status line ("Focus: Writing — 24:12").</summary>
    [JsonPropertyName("statusTitle")]
    public string StatusTitle { get; set; } = "";

    /// <summary>The core's second line ("Blocking 3 apps").</summary>
    [JsonPropertyName("statusSubtitle")]
    public string StatusSubtitle { get; set; } = "";

    /// <summary>Whether a snooze is allowed by the session's policy.</summary>
    [JsonIgnore]
    public bool CanSnooze => IsRunning && SnoozePolicy != "none";
}

/// <summary>The answer of <c>toggle</c>, <c>complete</c> and <c>tick</c>: the state plus the apps to open
/// again when the session just ended.</summary>
public sealed record FocusTransition
{
    /// <summary>"started" or "completed" for a toggle; empty otherwise.</summary>
    [JsonPropertyName("action")]
    public string Action { get; set; } = "";

    /// <summary>Whether a tick found the session over.</summary>
    [JsonPropertyName("completed")]
    public bool Completed { get; set; }

    /// <summary>Apps to open again; empty when restore is off.</summary>
    [JsonPropertyName("restoreApps")]
    public IReadOnlyList<RestoreApp> RestoreApps { get; set; } = [];

    /// <summary>The state after the command.</summary>
    [JsonPropertyName("state")]
    public FocusState State { get; set; } = FocusState.Idle;
}

/// <summary>The answer of <c>should_block</c>.</summary>
/// <param name="Blocked">Whether the app breaks the session's rules now.</param>
public sealed record FocusBlockAnswer([property: JsonPropertyName("blocked")] bool Blocked);

/// <summary>The answer of <c>categories_export</c>.</summary>
/// <param name="Json">The exported document.</param>
public sealed record FocusExport([property: JsonPropertyName("json")] string Json);

/// <summary>Reads the core's Focus answers and writes its commands, with no reflection (NativeAOT).</summary>
public static class FocusJson
{
    /// <summary>The state payload in <paramref name="json"/>.</summary>
    public static FocusState State(string json) => JsonSerializer.Deserialize(json, FocusJsonContext.Default.FocusState) ?? FocusState.Idle;

    /// <summary>A wrapped answer (toggle, complete, tick).</summary>
    public static FocusTransition Transition(string json) => JsonSerializer.Deserialize(json, FocusJsonContext.Default.FocusTransition) ?? new FocusTransition();

    /// <summary>The categories list.</summary>
    public static IReadOnlyList<FocusCategory> Categories(string json) =>
        JsonSerializer.Deserialize(json, FocusJsonContext.Default.ListFocusCategory) ?? [];

    /// <summary>One saved category.</summary>
    public static FocusCategory Category(string json) => JsonSerializer.Deserialize(json, FocusJsonContext.Default.FocusCategory) ?? new FocusCategory();

    /// <summary>Whether a should-block answer said yes.</summary>
    public static bool Blocked(string json) => JsonSerializer.Deserialize(json, FocusJsonContext.Default.FocusBlockAnswer)?.Blocked == true;

    /// <summary>The exported document of a categories export.</summary>
    public static string Export(string json) => JsonSerializer.Deserialize(json, FocusJsonContext.Default.FocusExport)?.Json ?? "";

    /// <summary>A command with only its op.</summary>
    public static string Op(string op) => Command(op, _ => { });

    /// <summary><c>start</c>, optionally with a category and a length.</summary>
    public static string Start(string? categoryId, int? minutes) => Command("start", w =>
    {
        if (!string.IsNullOrEmpty(categoryId))
        {
            w.WriteString("category_id", categoryId);
        }
        if (minutes is { } m)
        {
            w.WriteNumber("duration_min", m);
        }
    });

    /// <summary><c>snooze</c>, optionally for fewer minutes than the policy allows.</summary>
    public static string Snooze(int? minutes) => Command("snooze", w =>
    {
        if (minutes is { } m)
        {
            w.WriteNumber("minutes", m);
        }
    });

    /// <summary><c>edit</c> adding minutes to the end.</summary>
    public static string AddMinutes(int minutes) => Command("edit", w => w.WriteNumber("add_minutes", minutes));

    /// <summary><c>should_block</c> for one app.</summary>
    public static string ShouldBlock(string appId) => Command("should_block", w => w.WriteString("app_id", appId));

    /// <summary><c>push_terminated</c> for an app Focus closed.</summary>
    public static string PushTerminated(RestoreApp app) => Command("push_terminated", w =>
    {
        w.WriteString("app_id", app.AppId);
        w.WriteString("launch_path", app.LaunchPath);
        w.WriteString("name", app.Name);
    });

    /// <summary><c>category_save</c>.</summary>
    public static string CategorySave(FocusCategory category) => Command("category_save", w =>
    {
        w.WritePropertyName("category");
        JsonSerializer.Serialize(w, category, FocusJsonContext.Default.FocusCategory);
    });

    /// <summary><c>category_delete</c>.</summary>
    public static string CategoryDelete(string id) => Command("category_delete", w => w.WriteString("id", id));

    /// <summary><c>categories_import</c>: merges, or replaces every category.</summary>
    public static string CategoriesImport(string json, bool replace) => Command("categories_import", w =>
    {
        w.WriteString("json", json);
        w.WriteBoolean("replace", replace);
    });

    /// <summary>A JSON object with "op" first, then what <paramref name="fields"/> writes.</summary>
    internal static string Command(string op, Action<Utf8JsonWriter> fields)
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
}

/// <summary>The source-generated serializer for the Focus payloads.</summary>
[JsonSerializable(typeof(FocusState))]
[JsonSerializable(typeof(FocusTransition))]
[JsonSerializable(typeof(FocusCategory))]
[JsonSerializable(typeof(List<FocusCategory>))]
[JsonSerializable(typeof(FocusBlockAnswer))]
[JsonSerializable(typeof(FocusExport))]
internal sealed partial class FocusJsonContext : JsonSerializerContext;

using System.Globalization;
using System.Text;
using System.Text.Json;
using Flash.Kit.Icons;

namespace Flash.Kit.Studio;

/// <summary>One built-in Root Search widget as the Settings gallery and board describe it.</summary>
/// <param name="Id">Core widget id.</param>
/// <param name="Label">Display name.</param>
/// <param name="Description">One-line gallery description.</param>
/// <param name="Icon">Semantic icon token (the same tokens the core puts on cards).</param>
/// <param name="Tone">Accent tone name the core gives the live card.</param>
/// <param name="Eyebrow">Short card header label that fits a quarter-row card.</param>
public sealed record WidgetInfo(string Id, string Label, string Description, string Icon, string Tone, string Eyebrow);

/// <summary>One choice of a widget configuration picker.</summary>
/// <param name="Value">Stored value.</param>
/// <param name="Label">Display label.</param>
public sealed record WidgetChoice(string Value, string Label);

/// <summary>Ids, choices, sizes and tone mapping for the Root Search widgets, kept in step with <c>m7_schema.rs</c>.</summary>
public static class WidgetValues
{
    /// <summary>Prefix of a plugin widget id.</summary>
    public const string PluginPrefix = "plugin:";

    /// <summary>Layout values.</summary>
    public const string LayoutStrip = "strip", LayoutGrid = "grid";

    /// <summary>Shortcut badge modes.</summary>
    public const string ShortcutsOnModifier = "on_modifier", ShortcutsAlways = "always", ShortcutsOff = "off";

    /// <summary>Size tiers.</summary>
    public const string SizeCompact = "compact", SizeMedium = "medium", SizeWide = "wide";

    /// <summary>Columns of one Bento row.</summary>
    public const int Columns = 12;

    /// <summary>The widgets the core enables by default.</summary>
    public static IReadOnlyList<string> DefaultOrder { get; } = ["next_event", "now_playing", "pinned_notes", "ai_sessions"];

    /// <summary>Every built-in widget in the core's id order.</summary>
    public static IReadOnlyList<WidgetInfo> Builtins { get; } =
    [
        new("now_playing", "Now Playing", "Album art, play state and transport controls", "music", "rose", "Now Playing"),
        new("next_event", "Up Next", "Next meeting with countdown and one-click Join", "calendar", "indigo", "Up Next"),
        new("weather", "Weather", "Current conditions with today's high and low", "cloud.sun", "sky", "Weather"),
        new("system_monitor", "System Monitor", "CPU, memory, disk and battery at a glance", "cpu", "emerald", "System"),
        new("focus_timer", "Focus Timer", "Start a focus session with one click", "timer", "coral", "Focus"),
        new("world_clock", "World Clock", "Team cities with working-hours dots", "globe", "azure", "World Clock"),
        new("pinned_notes", "Notes & Tasks", "Pinned note or checkable open tasks", "note", "amber", "Notes"),
        new("clipboard_quick", "Recent Clipboard", "Latest safe clip with one-click Copy", "clipboard", "teal", "Clipboard"),
        new("ai_sessions", "Flash AI", "Resume your latest chat or start a new one", "sparkles", "violet", "Flash AI"),
    ];

    /// <summary>Layout picker choices.</summary>
    public static IReadOnlyList<WidgetChoice> Layouts { get; } =
        [new(LayoutStrip, "Compact Strip"), new(LayoutGrid, "Bento Grid")];

    /// <summary>Shortcut keycap picker choices.</summary>
    public static IReadOnlyList<WidgetChoice> ShortcutModes { get; } =
        [new(ShortcutsOnModifier, "Hold Alt"), new(ShortcutsAlways, "Always"), new(ShortcutsOff, "Off")];

    /// <summary>Size pills, shortest label first.</summary>
    public static IReadOnlyList<WidgetChoice> Sizes { get; } =
        [new(SizeCompact, "S"), new(SizeMedium, "M"), new(SizeWide, "W")];

    /// <summary>Weather unit choices (<c>[widgets_layout] config.weather.unit</c>).</summary>
    public static IReadOnlyList<WidgetChoice> WeatherUnits { get; } = [new("c", "°C"), new("f", "°F")];

    /// <summary>World clock team presets.</summary>
    public static IReadOnlyList<WidgetChoice> ClockPresets { get; } =
        [new("global_remote", "Global"), new("europe_us", "EU + US"), new("istanbul_apac", "APAC")];

    /// <summary>Focus timer default presets in seconds.</summary>
    public static IReadOnlyList<WidgetChoice> TimerPresets { get; } =
        [new("300", "5m"), new("900", "15m"), new("1500", "25m"), new("2700", "45m")];

    /// <summary>Notes &amp; Tasks modes.</summary>
    public static IReadOnlyList<WidgetChoice> NotesModes { get; } =
        [new("auto", "Auto"), new("notes", "Notes"), new("tasks", "Tasks")];

    /// <summary>System monitor styles.</summary>
    public static IReadOnlyList<WidgetChoice> MonitorStyles { get; } =
        [new("sparkline", "Sparkline"), new("rings", "Rings")];

    /// <summary>The built-in widget <paramref name="id"/>, or null for a plugin or unknown id.</summary>
    public static WidgetInfo? Builtin(string id) =>
        Builtins.FirstOrDefault(w => string.Equals(w.Id, id, StringComparison.Ordinal));

    /// <summary>True for a <c>plugin:&lt;id&gt;</c> widget id.</summary>
    public static bool IsPlugin(string id) => id.StartsWith(PluginPrefix, StringComparison.Ordinal);

    /// <summary>Display label of a widget id.</summary>
    public static string Label(string id) =>
        Builtin(id)?.Label ?? (IsPlugin(id) ? Humanize(id[PluginPrefix.Length..]) : id);

    /// <summary>The size the core gives <paramref name="widgetId"/> when no explicit size is set.</summary>
    public static string DefaultSizeFor(string widgetId) => widgetId switch
    {
        "now_playing" or "next_event" or "weather" or "system_monitor" or "world_clock" or "pinned_notes" => SizeMedium,
        _ => SizeCompact,
    };

    /// <summary>True when <paramref name="widgetId"/> has a Configure flyout.</summary>
    public static bool IsConfigurable(string widgetId) =>
        widgetId is "weather" or "world_clock" or "focus_timer" or "pinned_notes" or "system_monitor";

    /// <summary>The badge tone of an accent tone name; unknown names fall back to slate.</summary>
    public static BadgeTone ToneOf(string accentTone) => accentTone switch
    {
        "indigo" => BadgeTone.Indigo,
        "rose" => BadgeTone.Rose,
        "sky" => BadgeTone.Sky,
        "emerald" => BadgeTone.Emerald,
        "coral" => BadgeTone.Coral,
        "azure" => BadgeTone.Azure,
        "amber" => BadgeTone.Amber,
        "teal" => BadgeTone.Teal,
        "violet" => BadgeTone.Violet,
        "gold" => BadgeTone.Gold,
        "magenta" => BadgeTone.Magenta,
        _ => BadgeTone.Slate,
    };

    /// <summary>A plugin id as a title: <c>"team_status"</c> becomes <c>"Team Status"</c>.</summary>
    public static string Humanize(string id)
    {
        var words = id.Split(['_', '-', '.'], StringSplitOptions.RemoveEmptyEntries);
        return string.Join(' ', words.Select(w => char.ToUpper(w[0], CultureInfo.InvariantCulture) + w[1..]));
    }

    /// <summary>
    /// A structural key of the snapshot: equal keys mean nothing a user can see changed, so a rebuild can be
    /// skipped. Card payloads are included verbatim; they never carry secrets.
    /// </summary>
    public static string Fingerprint(WidgetsSnapshot w)
    {
        var sb = new StringBuilder();
        sb.Append(w.Enabled).Append('|').Append(w.Layout).Append('|').Append(w.ShortcutDisplay).Append('|')
            .AppendJoin(',', w.Order).Append('|').AppendJoin(',', w.PluginSlots).Append('|')
            .AppendJoin(',', w.Sizes.OrderBy(p => p.Key, StringComparer.Ordinal).Select(p => $"{p.Key}={p.Value}"))
            .Append('|').Append(RawOf(w.Config));
        foreach (var card in w.Cards)
        {
            sb.Append('\u001e').Append(CardKey(card));
        }
        return sb.ToString();
    }

    /// <summary>Everything a card shows, as one string: two cards with equal keys render identically.</summary>
    public static string CardKey(WidgetCard c) => string.Join('\u001f',
        c.Id, c.Kind, c.Slot, c.Title, c.Subtitle, c.Badge, c.Icon, c.Active, c.ActionId, c.ActionTarget,
        c.Size, c.ColSpan, c.RowIndex, c.AccentTone, c.StatusKind,
        string.Join(',', c.Actions.Select(a => $"{a.Id}:{a.Label}:{a.Icon}:{a.Target}:{a.Style}")),
        RawOf(c.Payload));

    private static string RawOf(JsonElement e) => e.ValueKind == JsonValueKind.Undefined ? "" : e.GetRawText();
}

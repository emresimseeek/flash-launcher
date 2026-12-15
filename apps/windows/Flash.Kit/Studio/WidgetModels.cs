using System.Text.Json;
using System.Text.Json.Serialization;

namespace Flash.Kit.Studio;

/// <summary>One inline control drawn inside a widget card (a pill, chip, icon button or task checkbox).</summary>
public sealed record WidgetInlineAction
{
    /// <summary>Action id routed through <c>widgets_action</c> (e.g. <c>"timer_preset"</c>, <c>"toggle_task"</c>).</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Short label (<c>"Join"</c>, <c>"25m"</c>, <c>"Copy"</c>); empty for icon-only controls.</summary>
    [JsonPropertyName("label")]
    public string Label { get; set; } = "";

    /// <summary>Semantic icon token (<c>"play"</c>, <c>"pause"</c>, <c>"plus"</c>, <c>"copy"</c>).</summary>
    [JsonPropertyName("icon")]
    public string Icon { get; set; } = "";

    /// <summary>Optional argument passed back with the action (preset seconds, task id, clip id).</summary>
    [JsonPropertyName("target")]
    public string Target { get; set; } = "";

    /// <summary>Presentation hint: <c>"primary"</c>, <c>"secondary"</c>, <c>"icon"</c>, <c>"chip"</c> or <c>"checkbox"</c>.</summary>
    [JsonPropertyName("style")]
    public string Style { get; set; } = "";
}

/// <summary>One live widget card rendered in the Root Search widget strip or Bento grid.</summary>
public sealed record WidgetCard
{
    /// <summary>Widget id: one of <see cref="WidgetValues.Builtins"/> or <c>"plugin:&lt;id&gt;"</c>.</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Kind category used to pick the card renderer.</summary>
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

    /// <summary>Compact status badge (<c>"In 12m"</c>, <c>"Playing"</c>, <c>"25:00"</c>).</summary>
    [JsonPropertyName("badge")]
    public string Badge { get; set; } = "";

    /// <summary>Semantic icon token.</summary>
    [JsonPropertyName("icon")]
    public string Icon { get; set; } = "";

    /// <summary>True while the card shows a live state (playing media, running timer, imminent meeting).</summary>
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

    /// <summary>Resolved size tier: <c>"compact"</c>, <c>"medium"</c> or <c>"wide"</c>.</summary>
    [JsonPropertyName("size")]
    public string Size { get; set; } = "";

    /// <summary>12-column grid span (<c>1..=12</c>); every populated row sums to 12.</summary>
    [JsonPropertyName("col_span")]
    public byte ColSpan { get; set; }

    /// <summary>0-based Bento row index within its page.</summary>
    [JsonPropertyName("row_index")]
    public byte RowIndex { get; set; }

    /// <summary>Accent tone name (<c>"indigo"</c>, <c>"rose"</c>, <c>"sky"</c>, ...).</summary>
    [JsonPropertyName("accent_tone")]
    public string AccentTone { get; set; } = "";

    /// <summary>Lifecycle status: <c>"idle"</c>, <c>"live"</c>, <c>"urgent"</c>, <c>"paused"</c> or <c>"done"</c>.</summary>
    [JsonPropertyName("status_kind")]
    public string StatusKind { get; set; } = "";

    /// <summary>Ordered inline controls.</summary>
    [JsonPropertyName("actions")]
    public IReadOnlyList<WidgetInlineAction> Actions { get; set; } = [];

    /// <summary>Per-kind structured payload (never holds secrets or concealed clips).</summary>
    [JsonPropertyName("payload")]
    public JsonElement Payload { get; set; }
}

/// <summary>Complete snapshot of the opt-in Root Search widgets (<c>[widgets] enabled = false</c> by default).</summary>
public sealed record WidgetsSnapshot
{
    /// <summary>Empty disabled default snapshot.</summary>
    public static WidgetsSnapshot Empty { get; } = new();

    /// <summary>Mirrors <c>[widgets] enabled</c>.</summary>
    [JsonPropertyName("enabled")]
    public bool Enabled { get; set; }

    /// <summary>Mirrors <c>[widgets] compact</c> (true when <see cref="Layout"/> is the strip).</summary>
    [JsonPropertyName("compact")]
    public bool Compact { get; set; } = true;

    /// <summary>Mirrors <c>[widgets] show_shortcuts</c> (false only when <see cref="ShortcutDisplay"/> is off).</summary>
    [JsonPropertyName("show_shortcuts")]
    public bool ShowShortcuts { get; set; } = true;

    /// <summary>Ordered enabled built-in widget ids.</summary>
    [JsonPropertyName("order")]
    public IReadOnlyList<string> Order { get; set; } = WidgetValues.DefaultOrder;

    /// <summary>Plugin widget ids pinned after the built-ins.</summary>
    [JsonPropertyName("plugin_slots")]
    public IReadOnlyList<string> PluginSlots { get; set; } = [];

    /// <summary>Live cards in display order (always empty when <see cref="Enabled"/> is false).</summary>
    [JsonPropertyName("cards")]
    public IReadOnlyList<WidgetCard> Cards { get; set; } = [];

    /// <summary>Layout mode: <c>"strip"</c> or <c>"grid"</c>.</summary>
    [JsonPropertyName("layout")]
    public string Layout { get; set; } = WidgetValues.LayoutStrip;

    /// <summary>Shortcut badge mode: <c>"on_modifier"</c>, <c>"always"</c> or <c>"off"</c>.</summary>
    [JsonPropertyName("shortcut_display")]
    public string ShortcutDisplay { get; set; } = WidgetValues.ShortcutsOnModifier;

    /// <summary>Number of Bento rows on the first page (<c>0</c>, <c>1</c> or <c>2</c>).</summary>
    [JsonPropertyName("row_count")]
    public byte RowCount { get; set; }

    /// <summary>Explicit per-widget size overrides.</summary>
    [JsonPropertyName("sizes")]
    public IReadOnlyDictionary<string, string> Sizes { get; set; } = new Dictionary<string, string>();

    /// <summary>Per-widget configuration object keyed by widget id.</summary>
    [JsonPropertyName("config")]
    public JsonElement Config { get; set; }

    /// <summary>True when the Bento grid (two rows per page) is the layout.</summary>
    public bool IsGrid => string.Equals(Layout, WidgetValues.LayoutGrid, StringComparison.Ordinal);

    /// <summary>Every enabled widget id in slot order: the built-ins, then the plugin slots.</summary>
    public IReadOnlyList<string> EnabledIds() =>
        [.. Order, .. PluginSlots.Select(p => WidgetValues.PluginPrefix + p)];

    /// <summary>The configuration object of <paramref name="widgetId"/>, or an undefined element.</summary>
    public JsonElement ConfigOf(string widgetId) =>
        Config.ValueKind == JsonValueKind.Object && Config.TryGetProperty(widgetId, out var value) ? value : default;

    /// <summary>The explicit size of <paramref name="widgetId"/>, or the size its live card resolved to.</summary>
    public string SizeOf(string widgetId)
    {
        if (Sizes.TryGetValue(widgetId, out var explicitSize) && explicitSize.Length > 0)
        {
            return explicitSize;
        }
        var card = Cards.FirstOrDefault(c => string.Equals(c.Id, widgetId, StringComparison.Ordinal));
        return card is { Size.Length: > 0 } ? card.Size : WidgetValues.DefaultSizeFor(widgetId);
    }
}

/// <summary>Result of dispatching a widget click, inline control or <c>Alt+1..9</c> shortcut.</summary>
public sealed record WidgetActionOutcome
{
    /// <summary>Dispatch kind: <c>"open_url"</c>, <c>"flash_command"</c>, <c>"show_scope"</c>, <c>"system"</c>, <c>"widget_inline"</c> or <c>"none"</c>.</summary>
    [JsonPropertyName("dispatch")]
    public string Dispatch { get; set; } = "none";

    /// <summary>Target command, scope, URL or inline op.</summary>
    [JsonPropertyName("target")]
    public string Target { get; set; } = "";

    /// <summary>Optional argument (task id, clip id, preset seconds, seek position).</summary>
    [JsonPropertyName("arg")]
    public string Arg { get; set; } = "";
}

/// <summary>Reply of <c>widgets_toggle_task</c>.</summary>
public sealed record WidgetToggleTaskResult
{
    /// <summary>True when the task was toggled.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>The toggled task id.</summary>
    [JsonPropertyName("task_id")]
    public string TaskId { get; set; } = "";

    /// <summary>The task's completed state after the toggle.</summary>
    [JsonPropertyName("completed")]
    public bool Completed { get; set; }

    /// <summary>The widgets snapshot rebuilt after the toggle.</summary>
    [JsonPropertyName("widgets")]
    public WidgetsSnapshot Widgets { get; set; } = new();
}

using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Dedicated settings model for Opt-In Root Search Widgets (<c>[widgets]</c>).
/// Manages master opt-in toggle (off by default), compact layout, shortcut badges, built-in widget
/// enable/reorder (Next Event, Now Playing, Pinned Notes, AI Sessions — zero Focus widget), and plugin slots.
/// </summary>
public sealed class WidgetsPageModel : PageModel, ISettingsTargetPage
{
    /// <summary>Core settings sections that trigger a reload of this page.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["widgets"];

    private readonly StudioController _studio;

    /// <summary>Creates a Widgets settings page model over the core and optional app services.</summary>
    public WidgetsPageModel(ICoreClient core, SettingsServices? services = null) : base(core)
    {
        var copy = services?.CopyText ?? (_ => { });
        _studio = services?.Studio
            ?? new StudioController(new CoreStudio(core), new SettingsStudioHost(copy), line => LastLine = line);
    }

    /// <summary>Latest Opt-In Root Search Widgets snapshot.</summary>
    public WidgetsSnapshot Widgets { get; private set; } = WidgetsSnapshot.Empty;

    /// <summary>Last status line reported by the studio controller.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Comma-separated view of <c>[widgets] plugin_slots</c>.</summary>
    public string PluginSlotsText => string.Join(", ", Widgets.PluginSlots);

    /// <inheritdoc />
    public void Focus(SettingsTarget target)
    {
        _ = target;
        Reload();
    }

    /// <inheritdoc />
    public override void Reload()
    {
        _ = _studio.Refresh();
        Widgets = _studio.Current.Widgets;
        RaiseChanged();
    }

    /// <summary>Turns opt-in Root Search Widgets on or off (off by default).</summary>
    public bool SetWidgetsEnabled(bool enabled)
    {
        var snap = _studio.SetWidgetsEnabled(enabled);
        LastLine = _studio.LastLine;
        var ok = snap is not null;
        SetError("widgets", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Toggles compact single-row widget strip layout.</summary>
    public void SetWidgetsCompact(bool compact) =>
        Write("widgets", () => Core.SetSetting("widgets.compact", compact ? "true" : "false"));

    /// <summary>Toggles shortcut badges (<c>Alt+1..9</c>) on widget cards.</summary>
    public void SetWidgetsShowShortcuts(bool show) =>
        Write("widgets", () => Core.SetSetting("widgets.show_shortcuts", show ? "true" : "false"));

    /// <summary>Enables or disables one built-in widget in <c>[widgets] order</c>.</summary>
    public bool ToggleWidget(string widgetId)
    {
        var next = Widgets.Order.ToList();
        var index = next.FindIndex(id => string.Equals(id, widgetId, StringComparison.Ordinal));
        if (index >= 0)
        {
            next.RemoveAt(index);
        }
        else if (next.Count < StudioValues.MaxWidgetSlots)
        {
            next.Add(widgetId);
        }
        return ApplyWidgetOrder(next, Widgets.PluginSlots);
    }

    /// <summary>Moves an enabled widget up (<paramref name="delta"/> &lt; 0) or down (<paramref name="delta"/> &gt; 0).</summary>
    public bool MoveWidget(string widgetId, int delta)
    {
        var next = Widgets.Order.ToList();
        var index = next.FindIndex(id => string.Equals(id, widgetId, StringComparison.Ordinal));
        var target = index + delta;
        if (index < 0 || target < 0 || target >= next.Count)
        {
            return false;
        }
        (next[index], next[target]) = (next[target], next[index]);
        return ApplyWidgetOrder(next, Widgets.PluginSlots);
    }

    /// <summary>Saves comma-separated plugin widget ids into <c>[widgets] plugin_slots</c>.</summary>
    public bool SetPluginSlots(string raw)
    {
        var slots = (raw ?? "")
            .Split([',', '\r', '\n'], StringSplitOptions.RemoveEmptyEntries)
            .Select(s => s.Trim())
            .Where(s => s.Length > 0)
            .Distinct(StringComparer.Ordinal)
            .ToList();
        return ApplyWidgetOrder(Widgets.Order, slots);
    }

    private bool ApplyWidgetOrder(IReadOnlyList<string> order, IReadOnlyList<string> pluginSlots)
    {
        var snap = _studio.SetWidgetsOrder(order, pluginSlots);
        LastLine = _studio.LastLine;
        var ok = snap is not null;
        SetError("widgets", ok ? null : LastLine);
        Reload();
        return ok;
    }

    private sealed class SettingsStudioHost(Action<string> copy) : IStudioHost
    {
        public void Copy(string text, Action<string?> done)
        {
            copy(text);
            done(null);
        }
    }
}

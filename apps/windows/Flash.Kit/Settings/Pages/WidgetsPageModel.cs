using Flash.Core;
using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings model of the Root Search widgets (<c>[widgets]</c> and <c>[widgets_layout]</c>): the master
/// opt-in (off by default), layout and shortcut keycap modes, the active board (order, size, per-widget
/// configuration, remove) and the gallery of built-in and installed plugin widgets.
/// </summary>
public sealed class WidgetsPageModel : PageModel, ISettingsTargetPage
{
    /// <summary>Core settings sections that trigger a reload of this page.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["widgets", "widgets_layout"];

    private readonly StudioController _studio;
    private readonly Action<bool, WidgetsSnapshot?>? _setPreviewLive;
    private bool _previewLive;

    /// <summary>Creates a Widgets settings page model over the core and optional app services.</summary>
    public WidgetsPageModel(ICoreClient core, SettingsServices? services = null) : base(core)
    {
        var copy = services?.CopyText ?? (_ => { });
        _studio = services?.Studio
            ?? new StudioController(new CoreStudio(core), new SettingsStudioHost(copy), line => LastLine = line);
        WidgetLive = services?.WidgetLive;
        _setPreviewLive = services?.SetWidgetPreviewLive;
    }

    /// <summary>Shared live widget feed coordinator, when running inside the app.</summary>
    public WidgetLiveCoordinator? WidgetLive { get; }

    /// <summary>Latest Root Search widgets snapshot.</summary>
    public WidgetsSnapshot Widgets { get; private set; } = WidgetsSnapshot.Empty;

    /// <summary>Installed plugins the gallery offers as widgets, by id and name.</summary>
    public IReadOnlyList<WidgetChoice> InstalledPlugins { get; private set; } = [];

    /// <summary>Last status line reported by the studio controller.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Comma-separated view of <c>[widgets] plugin_slots</c>.</summary>
    public string PluginSlotsText => string.Join(", ", Widgets.PluginSlots);

    /// <summary>Enabled widget ids in slot order (built-ins, then plugins).</summary>
    public IReadOnlyList<string> ActiveIds => Widgets.EnabledIds();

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
        InstalledPlugins = ReadPlugins();
        if (_previewLive)
        {
            _setPreviewLive?.Invoke(true, Widgets);
        }
        RaiseChanged();
    }

    /// <summary>Activates or deactivates the live widget feeds for the Settings → Widgets canvas preview.</summary>
    public void SetPreviewLive(bool visible)
    {
        _previewLive = visible;
        _setPreviewLive?.Invoke(visible, visible ? Widgets : null);
    }

    /// <inheritdoc />
    protected override void Released() => SetPreviewLive(false);

    /// <summary>True when <paramref name="widgetId"/> is on the board.</summary>
    public bool IsActive(string widgetId) => ActiveIds.Contains(widgetId, StringComparer.Ordinal);

    /// <summary>Turns Root Search widgets on or off (off by default).</summary>
    public bool SetWidgetsEnabled(bool enabled) => Apply(_studio.SetWidgetsEnabled(enabled) is not null);

    /// <summary>Picks the Compact Strip (<c>"strip"</c>) or Bento Grid (<c>"grid"</c>) layout.</summary>
    public bool SetLayout(string layout) =>
        WidgetValues.Layouts.Any(c => c.Value == layout) && Apply(_studio.SetWidgetsLayout(layout, null) is not null);

    /// <summary>Picks when slot keycaps show: <c>"on_modifier"</c>, <c>"always"</c> or <c>"off"</c>.</summary>
    public bool SetShortcutDisplay(string mode) =>
        WidgetValues.ShortcutModes.Any(c => c.Value == mode) && Apply(_studio.SetWidgetsLayout(null, mode) is not null);

    /// <summary>Toggles the single-row strip (kept for the older switch; writes the layout mode).</summary>
    public void SetWidgetsCompact(bool compact) => _ = SetLayout(compact ? WidgetValues.LayoutStrip : WidgetValues.LayoutGrid);

    /// <summary>Toggles slot keycaps (kept for the older switch; writes the shortcut mode).</summary>
    public void SetWidgetsShowShortcuts(bool show) =>
        _ = SetShortcutDisplay(show ? WidgetValues.ShortcutsOnModifier : WidgetValues.ShortcutsOff);

    /// <summary>Sets one widget's size tier (<c>"compact"</c>, <c>"medium"</c> or <c>"wide"</c>).</summary>
    public bool SetSize(string widgetId, string size) =>
        WidgetValues.Sizes.Any(c => c.Value == size) && Apply(_studio.SetWidgetSize(widgetId, size) is not null);

    /// <summary>Sets one field of a widget's configuration (a string, bool or whole number).</summary>
    public bool SetConfig(string widgetId, string key, object value) =>
        Apply(_studio.SetWidgetConfig(widgetId, key, value) is not null);

    /// <summary>Adds (when absent) or removes (when present) a built-in or plugin widget.</summary>
    public bool ToggleWidget(string widgetId) => IsActive(widgetId) ? RemoveWidget(widgetId) : AddWidget(widgetId);

    /// <summary>Adds a built-in or <c>plugin:&lt;id&gt;</c> widget at the end of its list, up to nine widgets.</summary>
    public bool AddWidget(string widgetId)
    {
        if (IsActive(widgetId) || ActiveIds.Count >= StudioValues.MaxWidgetSlots)
        {
            return false;
        }
        if (WidgetValues.IsPlugin(widgetId))
        {
            return ApplyWidgetOrder(Widgets.Order, [.. Widgets.PluginSlots, widgetId[WidgetValues.PluginPrefix.Length..]]);
        }
        return WidgetValues.Builtin(widgetId) is not null && ApplyWidgetOrder([.. Widgets.Order, widgetId], Widgets.PluginSlots);
    }

    /// <summary>Removes a widget from the board.</summary>
    public bool RemoveWidget(string widgetId)
    {
        if (WidgetValues.IsPlugin(widgetId))
        {
            var slug = widgetId[WidgetValues.PluginPrefix.Length..];
            return ApplyWidgetOrder(Widgets.Order, [.. Widgets.PluginSlots.Where(p => p != slug)]);
        }
        return ApplyWidgetOrder([.. Widgets.Order.Where(id => id != widgetId)], Widgets.PluginSlots);
    }

    /// <summary>Moves an active widget one place up (<paramref name="delta"/> &lt; 0) or down within its list.</summary>
    public bool MoveWidget(string widgetId, int delta)
    {
        var plugin = WidgetValues.IsPlugin(widgetId);
        var list = plugin ? Widgets.PluginSlots.ToList() : Widgets.Order.ToList();
        var key = plugin ? widgetId[WidgetValues.PluginPrefix.Length..] : widgetId;
        var index = list.IndexOf(key);
        var target = index + Math.Sign(delta);
        if (index < 0 || target < 0 || target >= list.Count)
        {
            return false;
        }
        (list[index], list[target]) = (list[target], list[index]);
        return plugin ? ApplyWidgetOrder(Widgets.Order, list) : ApplyWidgetOrder(list, Widgets.PluginSlots);
    }

    /// <summary>True when <paramref name="widgetId"/> can move by <paramref name="delta"/> within its list.</summary>
    public bool CanMove(string widgetId, int delta)
    {
        var plugin = WidgetValues.IsPlugin(widgetId);
        var list = plugin ? Widgets.PluginSlots : Widgets.Order;
        var index = list.ToList().IndexOf(plugin ? widgetId[WidgetValues.PluginPrefix.Length..] : widgetId);
        var target = index + Math.Sign(delta);
        return index >= 0 && target >= 0 && target < list.Count;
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

    private bool ApplyWidgetOrder(IReadOnlyList<string> order, IReadOnlyList<string> pluginSlots) =>
        Apply(_studio.SetWidgetsOrder(order, pluginSlots) is not null);

    private bool Apply(bool ok)
    {
        LastLine = _studio.LastLine;
        SetError("widgets", ok ? null : LastLine);
        Reload();
        return ok;
    }

    private IReadOnlyList<WidgetChoice> ReadPlugins()
    {
        try
        {
            return [.. Core.Plugins()
                .Where(p => p.Id.Length is > 0 and <= 64 && p.Id.All(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_' or '.'))
                .Select(p => new WidgetChoice(p.Id, p.Name.Length > 0 ? p.Name : WidgetValues.Humanize(p.Id)))
                .OrderBy(p => p.Label, StringComparer.OrdinalIgnoreCase)];
        }
        catch (FlashException)
        {
            return [];
        }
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

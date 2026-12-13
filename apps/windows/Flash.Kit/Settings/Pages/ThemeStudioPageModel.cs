using System.Globalization;
using Flash.Kit.Studio;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings model for Theme Studio (<c>[theme_studio]</c>) and Opt-In Root Search Widgets (<c>[widgets]</c>).
/// Drives custom <c>.flashtheme</c> CRUD, live WCAG 2.1 AA contrast validation, live multi-window preview,
/// 1-click export/import, and Root Search widget enable/order configuration.
/// </summary>
public sealed class ThemeStudioPageModel : PageModel, ISettingsTargetPage
{
    /// <summary>Core settings sections that trigger a reload of this page.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["theme_studio", "widgets"];

    private readonly StudioController _studio;
    private string _fingerprint = "";

    /// <summary>Creates a Theme Studio &amp; Widgets page model over the core and optional app services.</summary>
    public ThemeStudioPageModel(ICoreClient core, SettingsServices? services = null) : base(core)
    {
        var copy = services?.CopyText ?? (_ => { });
        _studio = services?.Studio
            ?? new StudioController(new CoreStudio(core), new SettingsStudioHost(copy), line => LastLine = line);
        Draft = StudioValues.StarterTheme();
    }

    /// <summary>Latest Theme Studio state.</summary>
    public ThemeStudioState Themes { get; private set; } = new();

    /// <summary>Latest Opt-In Root Search Widgets snapshot.</summary>
    public WidgetsSnapshot Widgets { get; private set; } = WidgetsSnapshot.Empty;

    /// <summary>Current editable <c>.flashtheme</c> document draft.</summary>
    public ThemeDocument Draft { get; private set; }

    /// <summary>Latest core-computed 31-role preview palette for <see cref="Draft"/>.</summary>
    public ResolvedPalette? PreviewResolved { get; private set; }

    /// <summary>Latest core-computed WCAG 2.1 AA contrast report for <see cref="Draft"/>.</summary>
    public ContrastReport Contrast { get; private set; } = ContrastReport.Empty;

    /// <summary>Last status line shown to the user.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Optional pending focus target (e.g., <c>"widgets"</c>).</summary>
    public string? PendingSection { get; private set; }

    /// <summary>Comma-separated view of <c>[widgets] plugin_slots</c>.</summary>
    public string PluginSlotsText => string.Join(", ", Widgets.PluginSlots);

    /// <inheritdoc />
    public void Focus(SettingsTarget target)
    {
        PendingSection = target.ItemKey;
        Reload();
    }

    /// <inheritdoc />
    public override void Reload()
    {
        _ = _studio.Refresh();
        Themes = _studio.Current.Themes;
        Widgets = _studio.Current.Widgets;
        _fingerprint = _studio.Current.ConfigFingerprint();
        if (PreviewResolved is null)
        {
            RefreshPreview(applyLive: false, notify: false);
        }
        RaiseChanged();
    }

    /// <summary>Handles <c>StudioChangedEvent</c> without unnecessary redraws while editing.</summary>
    public bool OnStudioChanged()
    {
        _ = _studio.Refresh();
        if (_studio.Current.ConfigFingerprint() == _fingerprint)
        {
            return false;
        }
        Reload();
        return true;
    }

    /// <summary>Toggles <c>[theme_studio] live_preview</c>.</summary>
    public void SetLivePreview(bool on)
    {
        if (Write("live_preview", () => Core.SetSetting("theme_studio.live_preview", on ? "true" : "false")))
        {
            if (!on)
            {
                _studio.EndLivePreview();
            }
            else
            {
                RefreshPreview(applyLive: true, notify: true);
            }
        }
    }

    /// <summary>Starts editing a fresh starter <c>.flashtheme</c> draft.</summary>
    public void NewDraft()
    {
        var suffix = Themes.Themes.Count + 1;
        Draft = StudioValues.StarterTheme($"custom-theme-{suffix}", $"Custom Theme {suffix}");
        SetError("editor", null);
        RefreshPreview(applyLive: Themes.LivePreview, notify: true);
    }

    /// <summary>Loads an existing saved theme into <see cref="Draft"/> for visual editing.</summary>
    public bool LoadForEdit(string id)
    {
        var found = Themes.Themes.FirstOrDefault(t => string.Equals(t.Id, id, StringComparison.Ordinal))
            ?? _studio.GetTheme(id);
        if (found is null)
        {
            SetError("editor", "Theme not found.");
            RaiseChanged();
            return false;
        }
        Draft = CloneDocument(found.Document);
        SetError("editor", null);
        RefreshPreview(applyLive: Themes.LivePreview, notify: true);
        return true;
    }

    /// <summary>Updates draft metadata/colors/glass, validates WCAG 2.1 AA contrast in Rust, and optionally live-previews across open windows.</summary>
    public bool UpdateDraft(ThemeDocument updated, bool applyLive = true)
    {
        Draft = CloneDocument(updated);
        return RefreshPreview(applyLive: applyLive && Themes.LivePreview, notify: true);
    }

    /// <summary>Evaluates <see cref="Draft"/> via <c>theme_preview</c> in Rust.</summary>
    public bool PreviewDraft(bool applyLive = true) =>
        RefreshPreview(applyLive: applyLive && Themes.LivePreview, notify: true);

    /// <summary>Stops transient live preview and restores the active saved theme.</summary>
    public void EndLivePreview()
    {
        _studio.EndLivePreview();
        LastLine = "Live preview cleared";
        RaiseChanged();
    }

    /// <summary>Saves <see cref="Draft"/> to <c>&lt;data_dir&gt;/themes/&lt;id&gt;.flashtheme</c>, and optionally activates it.</summary>
    public bool SaveDraft(bool activate = false)
    {
        var saved = _studio.SaveTheme(Draft);
        LastLine = _studio.LastLine;
        if (saved is null)
        {
            SetError("editor", LastLine ?? "Theme could not be saved.");
            RaiseChanged();
            return false;
        }
        Contrast = saved.Contrast;
        PreviewResolved = saved.Theme.Resolved;
        SetError("editor", null);
        if (activate)
        {
            _ = ActivateTheme(saved.Theme.Id);
            return true;
        }
        Reload();
        return true;
    }

    /// <summary>Activates a custom theme by slug, or empty string to switch back to the curated <c>[ui] theme</c>.</summary>
    public bool ActivateTheme(string id)
    {
        var result = _studio.ActivateTheme(id);
        LastLine = _studio.LastLine;
        var ok = result is not null;
        SetError("themes", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Deletes a saved custom theme.</summary>
    public bool DeleteTheme(string id)
    {
        var result = _studio.DeleteTheme(id);
        LastLine = _studio.LastLine;
        var ok = result is { Ok: true };
        SetError("themes", ok ? null : LastLine);
        Reload();
        return ok;
    }

    /// <summary>Exports a saved custom theme as canonical <c>.flashtheme</c> JSON and copies it to the clipboard.</summary>
    public ThemeExportResult? ExportTheme(string id, bool copyToClipboard = true)
    {
        var exported = _studio.ExportTheme(id, copyToClipboard);
        LastLine = _studio.LastLine;
        SetError("themes", exported is not null ? null : LastLine);
        RaiseChanged();
        return exported;
    }

    /// <summary>Validates and imports raw <c>.flashtheme</c> JSON.</summary>
    public bool ImportTheme(string rawJson)
    {
        var saved = _studio.ImportTheme(rawJson);
        LastLine = _studio.LastLine;
        if (saved is null)
        {
            SetError("import", LastLine ?? "Invalid .flashtheme JSON.");
            RaiseChanged();
            return false;
        }
        Draft = CloneDocument(saved.Theme.Document);
        PreviewResolved = saved.Theme.Resolved;
        Contrast = saved.Contrast;
        SetError("import", null);
        Reload();
        return true;
    }

    // -------------------------------------------------------------------------
    // Root Search Widgets ([widgets])
    // -------------------------------------------------------------------------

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

    /// <summary>Toggles shortcut badges (<c>Ctrl+Alt+1..9</c>) on widget cards.</summary>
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

    /// <summary>Parses a floating-point glass parameter safely with invariant culture.</summary>
    public static bool TryParseFloat(string? raw, out float value) =>
        float.TryParse((raw ?? "").Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out value);

    /// <inheritdoc />
    protected override void Released() => _studio.EndLivePreview();

    private bool ApplyWidgetOrder(IReadOnlyList<string> order, IReadOnlyList<string> pluginSlots)
    {
        var snap = _studio.SetWidgetsOrder(order, pluginSlots);
        LastLine = _studio.LastLine;
        var ok = snap is not null;
        SetError("widgets", ok ? null : LastLine);
        Reload();
        return ok;
    }

    private bool RefreshPreview(bool applyLive, bool notify)
    {
        var preview = _studio.PreviewTheme(Draft, applyLive: applyLive);
        if (preview is null)
        {
            SetError("editor", _studio.LastLine ?? "Check theme id, hex colors (#RRGGBB), and glass range.");
            if (notify)
            {
                RaiseChanged();
            }
            return false;
        }
        PreviewResolved = preview.Resolved;
        Contrast = preview.Contrast;
        SetError("editor", null);
        if (notify)
        {
            RaiseChanged();
        }
        return true;
    }

    private static ThemeDocument CloneDocument(ThemeDocument doc) => new()
    {
        Format = doc.Format,
        Version = doc.Version,
        Id = doc.Id,
        Name = doc.Name,
        Author = doc.Author,
        Appearance = doc.Appearance,
        Glass = new ThemeGlass
        {
            GlassOpacity = doc.Glass.GlassOpacity,
            TintAlpha = doc.Glass.TintAlpha,
            BlurStyle = doc.Glass.BlurStyle,
        },
        Palette = new ThemePaletteInput
        {
            Surface = doc.Palette.Surface,
            SurfaceElevated = doc.Palette.SurfaceElevated,
            Border = doc.Palette.Border,
            TextPrimary = doc.Palette.TextPrimary,
            TextSecondary = doc.Palette.TextSecondary,
            Accent = doc.Palette.Accent,
            StatusDanger = doc.Palette.StatusDanger,
            StatusSuccess = doc.Palette.StatusSuccess,
            StatusWarning = doc.Palette.StatusWarning,
            Overrides = new Dictionary<string, string>(doc.Palette.Overrides, StringComparer.Ordinal),
        },
    };

    private sealed class SettingsStudioHost(Action<string> copy) : IStudioHost
    {
        public void Copy(string text, Action<string?> done)
        {
            copy(text);
            done(null);
        }
    }
}

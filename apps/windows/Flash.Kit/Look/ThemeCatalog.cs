using Flash.Design;

namespace Flash.Kit.Look;

/// <summary>The curated themes <c>[ui] theme</c> names.</summary>
public enum FlashTheme
{
    /// <summary>Flash Dark, <c>"default"</c>: the base tokens.</summary>
    Default,
    /// <summary>Flash Classic, <c>"flash_classic"</c>.</summary>
    FlashClassic,
    /// <summary>Midnight, <c>"midnight"</c>.</summary>
    Midnight,
    /// <summary>Sunset, <c>"sunset"</c>.</summary>
    Sunset,
    /// <summary>Flash Light, <c>"light"</c>: the only light theme.</summary>
    Light,
}

/// <summary>The accents <c>[ui] accent</c> names; <see cref="Default"/> keeps the theme's own accent.</summary>
public enum FlashAccent
{
    /// <summary><c>"default"</c>: the theme's own accent.</summary>
    Default,
    /// <summary><c>"blue"</c>.</summary>
    Blue,
    /// <summary><c>"purple"</c>.</summary>
    Purple,
    /// <summary><c>"pink"</c>.</summary>
    Pink,
    /// <summary><c>"red"</c>.</summary>
    Red,
    /// <summary><c>"orange"</c>.</summary>
    Orange,
    /// <summary><c>"yellow"</c>.</summary>
    Yellow,
    /// <summary><c>"green"</c>.</summary>
    Green,
    /// <summary><c>"graphite"</c>.</summary>
    Graphite,
}

/// <summary>The themes and accents as the settings store and the pickers name them, in the Mac's order.</summary>
public static class ThemeCatalog
{
    /// <summary>The settings that hold the choices, and the value both fall back to.</summary>
    public const string ThemeKey = "ui.theme", AccentKey = "ui.accent", DefaultValue = "default";

    /// <summary>Every theme: its setting value and its name.</summary>
    public static IReadOnlyList<(FlashTheme Theme, string Value, string Label)> Themes { get; } =
    [
        (FlashTheme.Default, "default", "Flash Dark"),
        (FlashTheme.FlashClassic, "flash_classic", "Flash Classic"),
        (FlashTheme.Midnight, "midnight", "Midnight"),
        (FlashTheme.Sunset, "sunset", "Sunset"),
        (FlashTheme.Light, "light", "Flash Light"),
    ];

    /// <summary>Every accent: its setting value and its name.</summary>
    public static IReadOnlyList<(FlashAccent Accent, string Value, string Label)> Accents { get; } =
    [
        (FlashAccent.Default, "default", "Default"),
        (FlashAccent.Blue, "blue", "Blue"),
        (FlashAccent.Purple, "purple", "Purple"),
        (FlashAccent.Pink, "pink", "Pink"),
        (FlashAccent.Red, "red", "Red"),
        (FlashAccent.Orange, "orange", "Orange"),
        (FlashAccent.Yellow, "yellow", "Yellow"),
        (FlashAccent.Green, "green", "Green"),
        (FlashAccent.Graphite, "graphite", "Graphite"),
    ];

    /// <summary>The theme a setting value names; unknown and retired values are Flash Dark.</summary>
    public static FlashTheme ParseTheme(string? value)
    {
        foreach (var (theme, v, _) in Themes)
        {
            if (v == value)
            {
                return theme;
            }
        }
        return FlashTheme.Default;
    }

    /// <summary>The accent a setting value names; unknown values keep the theme's own.</summary>
    public static FlashAccent ParseAccent(string? value)
    {
        foreach (var (accent, v, _) in Accents)
        {
            if (v == value)
            {
                return accent;
            }
        }
        return FlashAccent.Default;
    }

    /// <summary>The setting value of <paramref name="theme"/>.</summary>
    public static string ValueOf(FlashTheme theme) => Themes.First(t => t.Theme == theme).Value;

    /// <summary>The setting value of <paramref name="accent"/>.</summary>
    public static string ValueOf(FlashAccent accent) => Accents.First(a => a.Accent == accent).Value;

    /// <summary>Every theme has a fixed polarity: only Flash Light is light, whatever Windows' own mode.</summary>
    public static bool IsLight(FlashTheme theme) => theme == FlashTheme.Light;

    /// <summary>The token <paramref name="theme"/> gives <paramref name="role"/>, before any accent.</summary>
    public static ThemedColor ThemeToken(FlashTheme theme, ColorRole role) => theme switch
    {
        FlashTheme.FlashClassic => ThemePalettes.FlashClassic(role),
        FlashTheme.Midnight => ThemePalettes.Midnight(role),
        FlashTheme.Sunset => ThemePalettes.Sunset(role),
        FlashTheme.Light => ThemePalettes.FlashLight(role),
        _ => ThemePalettes.Base(role),
    };

    /// <summary>The token a chosen accent gives <paramref name="role"/>, or null for a role accents leave alone
    /// and for <see cref="FlashAccent.Default"/>.</summary>
    public static ThemedColor? AccentToken(FlashAccent accent, ColorRole role)
    {
        var fill = accent switch
        {
            FlashAccent.Blue => (FlashTokens.Color.AccentPalette.Blue.Fill, FlashTokens.Color.AccentPalette.Blue.FillPressed, FlashTokens.Color.AccentPalette.Blue.OnFill, FlashTokens.Color.AccentPalette.Blue.Text),
            FlashAccent.Purple => (FlashTokens.Color.AccentPalette.Purple.Fill, FlashTokens.Color.AccentPalette.Purple.FillPressed, FlashTokens.Color.AccentPalette.Purple.OnFill, FlashTokens.Color.AccentPalette.Purple.Text),
            FlashAccent.Pink => (FlashTokens.Color.AccentPalette.Pink.Fill, FlashTokens.Color.AccentPalette.Pink.FillPressed, FlashTokens.Color.AccentPalette.Pink.OnFill, FlashTokens.Color.AccentPalette.Pink.Text),
            FlashAccent.Red => (FlashTokens.Color.AccentPalette.Red.Fill, FlashTokens.Color.AccentPalette.Red.FillPressed, FlashTokens.Color.AccentPalette.Red.OnFill, FlashTokens.Color.AccentPalette.Red.Text),
            FlashAccent.Orange => (FlashTokens.Color.AccentPalette.Orange.Fill, FlashTokens.Color.AccentPalette.Orange.FillPressed, FlashTokens.Color.AccentPalette.Orange.OnFill, FlashTokens.Color.AccentPalette.Orange.Text),
            FlashAccent.Yellow => (FlashTokens.Color.AccentPalette.Yellow.Fill, FlashTokens.Color.AccentPalette.Yellow.FillPressed, FlashTokens.Color.AccentPalette.Yellow.OnFill, FlashTokens.Color.AccentPalette.Yellow.Text),
            FlashAccent.Green => (FlashTokens.Color.AccentPalette.Green.Fill, FlashTokens.Color.AccentPalette.Green.FillPressed, FlashTokens.Color.AccentPalette.Green.OnFill, FlashTokens.Color.AccentPalette.Green.Text),
            FlashAccent.Graphite => (FlashTokens.Color.AccentPalette.Graphite.Fill, FlashTokens.Color.AccentPalette.Graphite.FillPressed, FlashTokens.Color.AccentPalette.Graphite.OnFill, FlashTokens.Color.AccentPalette.Graphite.Text),
            _ => ((ThemedColor, ThemedColor, ThemedColor, ThemedColor)?)null,
        };
        if (fill is not var (main, pressed, onFill, text))
        {
            return null;
        }
        return role switch
        {
            ColorRole.AccentFill or ColorRole.StrokeFocus => main,
            ColorRole.AccentFillPressed => pressed,
            ColorRole.AccentOnFill => onFill,
            ColorRole.AccentText => text,
            _ => null,
        };
    }
}

/// <summary>
/// One theme and accent resolved: when a custom <c>.flashtheme</c> palette is active (or live-previewed), its 31
/// semantic roles win; otherwise a chosen accent wins for the accent roles, then the curated theme's palette, then
/// the base tokens, as on the Mac.
/// </summary>
public sealed class ThemeResolution
{
    private readonly Dictionary<ThemedColor, ThemedColor> _remap = [];

    /// <summary>Resolves <paramref name="theme"/> with <paramref name="accent"/>.</summary>
    public ThemeResolution(FlashTheme theme, FlashAccent accent)
        : this(theme, accent, custom: null, revision: 0)
    {
    }

    /// <summary>Resolves <paramref name="theme"/>, <paramref name="accent"/>, and an optional custom <c>.flashtheme</c> palette.</summary>
    public ThemeResolution(FlashTheme theme, FlashAccent accent, CustomThemePalette? custom, ulong revision = 0)
    {
        Theme = theme;
        Accent = accent;
        Custom = custom;
        Revision = revision != 0 ? revision : custom?.Revision ?? 0;
        foreach (var role in Enum.GetValues<ColorRole>())
        {
            var from = ThemePalettes.Base(role);
            var to = Color(role);
            // Roles that share a base pair resolve alike in every palette; the first one wins, as on the Mac.
            if (to != from)
            {
                _ = _remap.TryAdd(from, to);
            }
        }
    }

    /// <summary>Flash Dark with its own accent.</summary>
    public static ThemeResolution Default { get; } = new(FlashTheme.Default, FlashAccent.Default);

    /// <summary>Resolves the stored setting values; unknown ones fall back to the defaults.</summary>
    public static ThemeResolution FromSettings(string? theme, string? accent, CustomThemePalette? custom = null, ulong revision = 0) =>
        new(ThemeCatalog.ParseTheme(theme), ThemeCatalog.ParseAccent(accent), custom, revision);

    /// <summary>Resolves a custom <c>.flashtheme</c> palette (saved or live preview).</summary>
    public static ThemeResolution FromCustom(
        CustomThemePalette custom,
        ulong revision = 0,
        FlashTheme fallbackTheme = FlashTheme.Default,
        FlashAccent fallbackAccent = FlashAccent.Default) =>
        new(fallbackTheme, fallbackAccent, custom, revision != 0 ? revision : custom.Revision);

    /// <summary>The curated theme.</summary>
    public FlashTheme Theme { get; }

    /// <summary>The accent.</summary>
    public FlashAccent Accent { get; }

    /// <summary>The active or live-previewed custom <c>.flashtheme</c> palette, or null when using a curated theme.</summary>
    public CustomThemePalette? Custom { get; }

    /// <summary>Revision counter for custom theme live previews and edits.</summary>
    public ulong Revision { get; }

    /// <summary>Whether the windows draw dark: custom theme's polarity when active, else every theme but Flash Light.</summary>
    public bool IsDark => Custom?.IsDark ?? !ThemeCatalog.IsLight(Theme);

    /// <summary>The colour pair of <paramref name="role"/> under this theme, accent, or custom palette.</summary>
    public ThemedColor Color(ColorRole role) =>
        Custom?.Color(role) ?? ThemeCatalog.AccentToken(Accent, role) ?? ThemeCatalog.ThemeToken(Theme, role);

    /// <summary>The 0xRRGGBB value <paramref name="role"/> draws with, in this theme's polarity.</summary>
    public uint Rgb(ColorRole role) => IsDark ? Color(role).Dark : Color(role).Light;

    /// <summary>
    /// The replacement for a base role token that code paints directly, or <paramref name="token"/> itself, so
    /// surfaces that read <c>FlashTokens.Color.*</c> follow the theme too.
    /// </summary>
    public ThemedColor Remap(ThemedColor token) => _remap.TryGetValue(token, out var to) ? to : token;

    /// <summary>An accent swatch's fill; <see cref="FlashAccent.Default"/> shows this theme's own accent.</summary>
    public uint SwatchRgb(FlashAccent accent)
    {
        if (accent == FlashAccent.Default && Custom is not null)
        {
            return Custom.Rgb(ColorRole.AccentFill);
        }
        var pair = ThemeCatalog.AccentToken(accent, ColorRole.AccentFill) ?? ThemeCatalog.ThemeToken(Theme, ColorRole.AccentFill);
        return IsDark ? pair.Dark : pair.Light;
    }

    /// <summary>A theme preview's window and accent colours, each in that theme's own polarity.</summary>
    public static (uint Window, uint Card, uint Stroke, uint Accent) Preview(FlashTheme theme)
    {
        var dark = !ThemeCatalog.IsLight(theme);
        uint Pick(ColorRole role) => dark ? ThemeCatalog.ThemeToken(theme, role).Dark : ThemeCatalog.ThemeToken(theme, role).Light;
        return (Pick(ColorRole.BgWindow), Pick(ColorRole.BgCard), Pick(ColorRole.StrokeControl), Pick(ColorRole.AccentFill));
    }
}

/// <summary>The theme the app draws with now; any thread may read it, the UI thread sets it.</summary>
public static class ActiveTheme
{
    private static volatile ThemeResolution _current = ThemeResolution.Default;
    private static long _nextRevision;

    /// <summary>The resolved theme, accent, and optional custom palette.</summary>
    public static ThemeResolution Current => _current;

    /// <summary>Allocates the next monotonic custom-theme revision.</summary>
    public static ulong NextRevision() => (ulong)Interlocked.Increment(ref _nextRevision);

    /// <summary>Makes <paramref name="resolution"/> current; true when the theme, accent, custom palette, or revision changed.</summary>
    public static bool Set(ThemeResolution resolution)
    {
        var previous = _current;
        _current = resolution;
        return previous.Theme != resolution.Theme
            || previous.Accent != resolution.Accent
            || previous.Revision != resolution.Revision
            || !Equals(previous.Custom, resolution.Custom);
    }
}

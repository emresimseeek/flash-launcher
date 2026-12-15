using Flash.Design;

namespace Flash.Kit.Look;

/// <summary>The curated themes <c>[ui] theme</c> names.</summary>
public enum FlashTheme
{
    /// <summary>Space Black, <c>"default"</c>: the base tokens in dark.</summary>
    Default,
    /// <summary>System (Windows), <c>"system"</c>: Space Black or Warm Cream, following the Windows app mode.</summary>
    System,
    /// <summary>Warm Cream, <c>"light"</c>: the base tokens in light.</summary>
    Light,
    /// <summary>Midnight, <c>"midnight"</c>.</summary>
    Midnight,
    /// <summary>Nord, <c>"nord"</c>.</summary>
    Nord,
    /// <summary>Warm Paper, <c>"warm_paper"</c>: light.</summary>
    WarmPaper,
    /// <summary>High Contrast, <c>"high_contrast"</c>.</summary>
    HighContrast,
    /// <summary>Sunset, <c>"sunset"</c>.</summary>
    Sunset,
}

/// <summary>The accents <c>[ui] accent</c> names; <see cref="Default"/> keeps the theme's own accent.</summary>
public enum FlashAccent
{
    /// <summary><c>"default"</c>: the theme's own accent.</summary>
    Default,
    /// <summary><c>"windows"</c>: the live Windows personalization accent.</summary>
    Windows,
    /// <summary><c>"ember"</c>: Flash's coral.</summary>
    Ember,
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

/// <summary>The themes and accents as the settings store and the pickers name them: System first, then the dark
/// themes and the light ones.</summary>
public static class ThemeCatalog
{
    /// <summary>The settings that hold the choices, and the value both fall back to.</summary>
    public const string ThemeKey = "ui.theme", AccentKey = "ui.accent", DefaultValue = "default";

    /// <summary>Every theme: its setting value and its name.</summary>
    public static IReadOnlyList<(FlashTheme Theme, string Value, string Label)> Themes { get; } =
    [
        (FlashTheme.System, "system", "System (Windows)"),
        (FlashTheme.Default, "default", "Space Black"),
        (FlashTheme.Light, "light", "Warm Cream"),
        (FlashTheme.Midnight, "midnight", "Midnight"),
        (FlashTheme.Nord, "nord", "Nord"),
        (FlashTheme.WarmPaper, "warm_paper", "Warm Paper"),
        (FlashTheme.HighContrast, "high_contrast", "High Contrast"),
        (FlashTheme.Sunset, "sunset", "Sunset"),
    ];

    /// <summary>Older values that now name another theme: Flash Classic was the first Space Black.</summary>
    private static readonly IReadOnlyDictionary<string, FlashTheme> _aliases = new Dictionary<string, FlashTheme>(StringComparer.Ordinal)
    {
        ["flash_classic"] = FlashTheme.Default,
    };

    /// <summary>Every accent: its setting value and its name.</summary>
    public static IReadOnlyList<(FlashAccent Accent, string Value, string Label)> Accents { get; } =
    [
        (FlashAccent.Default, "default", "Default"),
        (FlashAccent.Windows, "windows", "Windows"),
        (FlashAccent.Ember, "ember", "Ember"),
        (FlashAccent.Blue, "blue", "Blue"),
        (FlashAccent.Purple, "purple", "Purple"),
        (FlashAccent.Pink, "pink", "Pink"),
        (FlashAccent.Red, "red", "Red"),
        (FlashAccent.Orange, "orange", "Orange"),
        (FlashAccent.Yellow, "yellow", "Yellow"),
        (FlashAccent.Green, "green", "Green"),
        (FlashAccent.Graphite, "graphite", "Graphite"),
    ];

    /// <summary>The theme a setting value names; older values map to their successor and unknown ones are Space Black.</summary>
    public static FlashTheme ParseTheme(string? value)
    {
        foreach (var (theme, v, _) in Themes)
        {
            if (v == value)
            {
                return theme;
            }
        }
        return value is not null && _aliases.TryGetValue(value, out var alias) ? alias : FlashTheme.Default;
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

    /// <summary>The theme that draws for <paramref name="theme"/>: System becomes Space Black or Warm Cream by the
    /// Windows mode, every other theme is itself.</summary>
    public static FlashTheme Effective(FlashTheme theme, bool systemDark) =>
        theme == FlashTheme.System ? (systemDark ? FlashTheme.Default : FlashTheme.Light) : theme;

    /// <summary>Whether <paramref name="theme"/> draws light; System follows <paramref name="systemDark"/>, every
    /// other theme has a fixed polarity.</summary>
    public static bool IsLight(FlashTheme theme, bool systemDark = true) =>
        Effective(theme, systemDark) is FlashTheme.Light or FlashTheme.WarmPaper;

    /// <summary>The token <paramref name="theme"/> gives <paramref name="role"/>, before any accent; System reads as
    /// the base tokens, whose polarity picks Space Black or Warm Cream.</summary>
    public static ThemedColor ThemeToken(FlashTheme theme, ColorRole role) => theme switch
    {
        FlashTheme.Midnight => ThemePalettes.Midnight(role),
        FlashTheme.Nord => ThemePalettes.Nord(role),
        FlashTheme.WarmPaper => ThemePalettes.WarmPaper(role),
        FlashTheme.HighContrast => ThemePalettes.HighContrast(role),
        FlashTheme.Sunset => ThemePalettes.Sunset(role),
        _ => ThemePalettes.Base(role),
    };

    /// <summary>The launcher acrylic and settings Mica values of <paramref name="theme"/> drawn in
    /// <paramref name="dark"/> polarity.</summary>
    public static (double TintOpacity, double LuminosityOpacity, double MicaVeil) Glass(FlashTheme theme, bool dark) => theme switch
    {
        FlashTheme.Midnight => (FlashTokens.Glass.Midnight.TintOpacity, FlashTokens.Glass.Midnight.LuminosityOpacity, FlashTokens.Glass.Midnight.MicaVeil),
        FlashTheme.Nord => (FlashTokens.Glass.Nord.TintOpacity, FlashTokens.Glass.Nord.LuminosityOpacity, FlashTokens.Glass.Nord.MicaVeil),
        FlashTheme.WarmPaper => (FlashTokens.Glass.WarmPaper.TintOpacity, FlashTokens.Glass.WarmPaper.LuminosityOpacity, FlashTokens.Glass.WarmPaper.MicaVeil),
        FlashTheme.HighContrast => (FlashTokens.Glass.HighContrast.TintOpacity, FlashTokens.Glass.HighContrast.LuminosityOpacity, FlashTokens.Glass.HighContrast.MicaVeil),
        FlashTheme.Sunset => (FlashTokens.Glass.Sunset.TintOpacity, FlashTokens.Glass.Sunset.LuminosityOpacity, FlashTokens.Glass.Sunset.MicaVeil),
        _ when dark => (FlashTokens.Glass.Dark.TintOpacity, FlashTokens.Glass.Dark.LuminosityOpacity, FlashTokens.Glass.Dark.MicaVeil),
        _ => (FlashTokens.Glass.Light.TintOpacity, FlashTokens.Glass.Light.LuminosityOpacity, FlashTokens.Glass.Light.MicaVeil),
    };

    /// <summary>The opacity of the card colour over the settings Mica veil for <paramref name="theme"/> drawn in
    /// <paramref name="dark"/> polarity: below one so Mica breathes through the cards, one in high contrast.</summary>
    public static double CardVeil(FlashTheme theme, bool dark) => theme switch
    {
        FlashTheme.Midnight => FlashTokens.Glass.Midnight.CardVeil,
        FlashTheme.Nord => FlashTokens.Glass.Nord.CardVeil,
        FlashTheme.WarmPaper => FlashTokens.Glass.WarmPaper.CardVeil,
        FlashTheme.HighContrast => FlashTokens.Glass.HighContrast.CardVeil,
        FlashTheme.Sunset => FlashTokens.Glass.Sunset.CardVeil,
        _ when dark => FlashTokens.Glass.Dark.CardVeil,
        _ => FlashTokens.Glass.Light.CardVeil,
    };

    /// <summary>The token a chosen accent gives <paramref name="role"/>, or null for a role accents leave alone
    /// and for <see cref="FlashAccent.Default"/>. <see cref="FlashAccent.Windows"/> gives its token fallback here;
    /// <see cref="ThemeResolution"/> replaces it with the live accent.</summary>
    public static ThemedColor? AccentToken(FlashAccent accent, ColorRole role)
    {
        var fill = accent switch
        {
            FlashAccent.Ember => (FlashTokens.Color.AccentPalette.Ember.Fill, FlashTokens.Color.AccentPalette.Ember.FillPressed, FlashTokens.Color.AccentPalette.Ember.OnFill, FlashTokens.Color.AccentPalette.Ember.Text),
            FlashAccent.Windows => (FlashTokens.Color.AccentPalette.Windows.Fill, FlashTokens.Color.AccentPalette.Windows.FillPressed, FlashTokens.Color.AccentPalette.Windows.OnFill, FlashTokens.Color.AccentPalette.Windows.Text),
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
/// the base tokens, as on the Mac. The System theme and the Windows accent read <see cref="SystemLook"/>.
/// </summary>
public sealed class ThemeResolution
{
    private readonly Dictionary<ThemedColor, ThemedColor> _remap = [];
    private readonly (ThemedColor Fill, ThemedColor Pressed, ThemedColor OnFill, ThemedColor Text)? _windowsAccent;

    /// <summary>Resolves <paramref name="theme"/> with <paramref name="accent"/> under the current Windows look.</summary>
    public ThemeResolution(FlashTheme theme, FlashAccent accent)
        : this(theme, accent, custom: null, revision: 0)
    {
    }

    /// <summary>Resolves <paramref name="theme"/>, <paramref name="accent"/>, and an optional custom <c>.flashtheme</c> palette.</summary>
    public ThemeResolution(FlashTheme theme, FlashAccent accent, CustomThemePalette? custom, ulong revision = 0, SystemLook? system = null)
    {
        Theme = theme;
        Accent = accent;
        Custom = custom;
        SystemLook = system ?? SystemLook.Current;
        Revision = revision != 0 ? revision : custom?.Revision ?? 0;
        EffectiveTheme = ThemeCatalog.Effective(theme, SystemLook.IsDark);
        if (accent == FlashAccent.Windows)
        {
            _windowsAccent = WindowsAccent.Roles(
                SystemLook.Accent,
                ThemeCatalog.ThemeToken(EffectiveTheme, ColorRole.BgWindow),
                ThemeCatalog.ThemeToken(EffectiveTheme, ColorRole.BgCard));
        }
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

    /// <summary>Space Black with its own accent.</summary>
    public static ThemeResolution Default { get; } = new(FlashTheme.Default, FlashAccent.Default, null, 0, SystemLook.Unknown);

    /// <summary>Resolves the stored setting values; unknown ones fall back to the defaults.</summary>
    public static ThemeResolution FromSettings(string? theme, string? accent, CustomThemePalette? custom = null, ulong revision = 0, SystemLook? system = null) =>
        new(ThemeCatalog.ParseTheme(theme), ThemeCatalog.ParseAccent(accent), custom, revision, system);

    /// <summary>Resolves a custom <c>.flashtheme</c> palette (saved or live preview).</summary>
    public static ThemeResolution FromCustom(
        CustomThemePalette custom,
        ulong revision = 0,
        FlashTheme fallbackTheme = FlashTheme.Default,
        FlashAccent fallbackAccent = FlashAccent.Default) =>
        new(fallbackTheme, fallbackAccent, custom, revision != 0 ? revision : custom.Revision);

    /// <summary>The curated theme as chosen (System stays System).</summary>
    public FlashTheme Theme { get; }

    /// <summary>The theme that draws: System resolved to Space Black or Warm Cream.</summary>
    public FlashTheme EffectiveTheme { get; }

    /// <summary>The accent.</summary>
    public FlashAccent Accent { get; }

    /// <summary>The Windows mode and accent this resolution was made under.</summary>
    public SystemLook SystemLook { get; }

    /// <summary>The active or live-previewed custom <c>.flashtheme</c> palette, or null when using a curated theme.</summary>
    public CustomThemePalette? Custom { get; }

    /// <summary>Revision counter for custom theme live previews and edits.</summary>
    public ulong Revision { get; }

    /// <summary>Whether the windows draw dark: a custom theme's polarity when active, else the effective theme's.</summary>
    public bool IsDark => Custom?.IsDark ?? !ThemeCatalog.IsLight(EffectiveTheme);

    /// <summary>The launcher acrylic tint and luminosity and the settings Mica veil of this theme; a custom theme
    /// keeps its own glass opacity.</summary>
    public (double TintOpacity, double LuminosityOpacity, double MicaVeil) Glass
    {
        get
        {
            var glass = ThemeCatalog.Glass(EffectiveTheme, IsDark);
            return Custom is { } custom ? (custom.GlassOpacity, glass.LuminosityOpacity, Math.Max(glass.MicaVeil, custom.GlassOpacity)) : glass;
        }
    }

    /// <summary>The settings card veil of this theme; a custom theme keeps its cards at least as solid as its glass.</summary>
    public double CardVeil
    {
        get
        {
            var veil = ThemeCatalog.CardVeil(EffectiveTheme, IsDark);
            return Custom is { } custom ? Math.Max(veil, custom.GlassOpacity) : veil;
        }
    }

    /// <summary>The colour pair of <paramref name="role"/> under this theme, accent, or custom palette.</summary>
    public ThemedColor Color(ColorRole role) =>
        Custom?.Color(role) ?? WindowsAccentToken(role) ?? ThemeCatalog.AccentToken(Accent, role) ?? ThemeCatalog.ThemeToken(EffectiveTheme, role);

    /// <summary>The 0xRRGGBB value <paramref name="role"/> draws with, in this theme's polarity.</summary>
    public uint Rgb(ColorRole role) => IsDark ? Color(role).Dark : Color(role).Light;

    /// <summary>
    /// The replacement for a base role token that code paints directly, or <paramref name="token"/> itself, so
    /// surfaces that read <c>FlashTokens.Color.*</c> follow the theme too.
    /// </summary>
    public ThemedColor Remap(ThemedColor token) => _remap.TryGetValue(token, out var to) ? to : token;

    /// <summary>An accent swatch's fill; <see cref="FlashAccent.Default"/> shows this theme's own accent and
    /// <see cref="FlashAccent.Windows"/> the live Windows accent.</summary>
    public uint SwatchRgb(FlashAccent accent)
    {
        if (accent == FlashAccent.Default && Custom is not null)
        {
            return Custom.Rgb(ColorRole.AccentFill);
        }
        var pair = accent == FlashAccent.Windows
            ? WindowsAccent.Roles(SystemLook.Accent, ThemeCatalog.ThemeToken(EffectiveTheme, ColorRole.BgWindow), ThemeCatalog.ThemeToken(EffectiveTheme, ColorRole.BgCard)).Fill
            : ThemeCatalog.AccentToken(accent, ColorRole.AccentFill) ?? ThemeCatalog.ThemeToken(EffectiveTheme, ColorRole.AccentFill);
        return IsDark ? pair.Dark : pair.Light;
    }

    /// <summary>A theme preview's colours, each in that theme's own polarity; System previews the side Windows
    /// is on now unless <paramref name="systemDark"/> says otherwise.</summary>
    public static ThemePreview Preview(FlashTheme theme, bool systemDark = true)
    {
        var effective = ThemeCatalog.Effective(theme, systemDark);
        var dark = !ThemeCatalog.IsLight(effective);
        uint Pick(ColorRole role) => dark ? ThemeCatalog.ThemeToken(effective, role).Dark : ThemeCatalog.ThemeToken(effective, role).Light;
        return new ThemePreview(
            Pick(ColorRole.BgWindow), Pick(ColorRole.BgSidebar), Pick(ColorRole.BgCard), Pick(ColorRole.StrokeControl),
            Pick(ColorRole.AccentFill), Pick(ColorRole.TextPrimary), Pick(ColorRole.TextSecondary), dark);
    }

    /// <summary>Whether <paramref name="other"/> draws exactly what this one does.</summary>
    public bool SameLook(ThemeResolution other) =>
        Theme == other.Theme
        && Accent == other.Accent
        && Revision == other.Revision
        && Equals(Custom, other.Custom)
        && IsDark == other.IsDark
        && Rgb(ColorRole.AccentFill) == other.Rgb(ColorRole.AccentFill)
        && Rgb(ColorRole.AccentText) == other.Rgb(ColorRole.AccentText);

    private ThemedColor? WindowsAccentToken(ColorRole role) => _windowsAccent is not { } w ? null : role switch
    {
        ColorRole.AccentFill or ColorRole.StrokeFocus => w.Fill,
        ColorRole.AccentFillPressed => w.Pressed,
        ColorRole.AccentOnFill => w.OnFill,
        ColorRole.AccentText => w.Text,
        _ => null,
    };
}

/// <summary>The colours a theme preview tile draws, as 0xRRGGBB values.</summary>
public readonly record struct ThemePreview(uint Window, uint Sidebar, uint Card, uint Stroke, uint Accent, uint Text, uint SecondaryText, bool IsDark);

/// <summary>The theme the app draws with now; any thread may read it, the UI thread sets it.</summary>
public static class ActiveTheme
{
    private static volatile ThemeResolution _current = ThemeResolution.Default;
    private static long _nextRevision;

    /// <summary>The resolved theme, accent, and optional custom palette.</summary>
    public static ThemeResolution Current => _current;

    /// <summary>Allocates the next monotonic custom-theme revision.</summary>
    public static ulong NextRevision() => (ulong)Interlocked.Increment(ref _nextRevision);

    /// <summary>Makes <paramref name="resolution"/> current; true when anything it draws changed: the theme, accent,
    /// custom palette or revision, or the Windows mode or accent a System theme or Windows accent follows.</summary>
    public static bool Set(ThemeResolution resolution)
    {
        var previous = _current;
        _current = resolution;
        return !previous.SameLook(resolution);
    }
}

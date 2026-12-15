using Flash.Kit.Look;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Look;

/// <summary>
/// Puts the chosen theme and accent into the token brushes every window reads. The brushes are the same
/// instances everywhere a ThemeResource names them, so a new colour reaches open windows without rebuilding
/// them. The HighContrast dictionary is never touched: Windows' contrast colours still win there.
/// </summary>
internal static class ThemeApplier
{
    /// <summary>The theme each window root takes: light for the light themes, dark for the others.</summary>
    public static ElementTheme ElementTheme => ActiveTheme.Current.IsDark ? ElementTheme.Dark : ElementTheme.Light;

    /// <summary>Makes <paramref name="resolution"/> current and repaints the token brushes in
    /// <paramref name="resources"/>; nothing is repainted when neither the theme, accent, custom palette, nor revision changed.</summary>
    public static bool Apply(ResourceDictionary resources, ThemeResolution resolution)
    {
        if (!ActiveTheme.Set(resolution))
        {
            return false;
        }
        foreach (var themes in TokenThemeDictionaries(resources))
        {
            Repaint(themes, "Light", resolution, dark: false);
            Repaint(themes, "Dark", resolution, dark: true);
        }
        return true;
    }

    /// <summary>Applies a live custom <c>.flashtheme</c> palette immediately onto every open WinUI 3 window's shared brushes.</summary>
    public static bool ApplyCustom(ResourceDictionary resources, CustomThemePalette custom) =>
        Apply(resources, ThemeResolution.FromCustom(custom, ActiveTheme.NextRevision()));

    private static void Repaint(IDictionary<object, object> themes, string key, ThemeResolution resolution, bool dark)
    {
        if (!themes.TryGetValue(key, out var found) || found is not ResourceDictionary dictionary)
        {
            return;
        }
        foreach (var role in Enum.GetValues<ColorRole>())
        {
            // Already resolved, so the pair is not remapped a second time through TokenColor.For.
            var pair = resolution.Color(role);
            var color = TokenColor.FromRgb(dark ? pair.Dark : pair.Light);
            if (dictionary.TryGetValue($"Flash{role}Brush", out var brush) && brush is SolidColorBrush solid)
            {
                solid.Color = color;
            }
            // Code that reads the colour resource itself gets the new value from its next lookup.
            if (dictionary.ContainsKey($"Flash{role}Color"))
            {
                dictionary[$"Flash{role}Color"] = color;
            }
        }
    }

    /// <summary>
    /// The token brush <paramref name="key"/> as the current theme paints it, for code that assigns brushes itself:
    /// a plain lookup on the application resources answers from the theme the app started in.
    /// </summary>
    public static Brush? ThemedBrush(string key, bool highContrast)
    {
        var name = highContrast ? "HighContrast" : ElementTheme == ElementTheme.Light ? "Light" : "Dark";
        foreach (var themes in TokenThemeDictionaries(Application.Current.Resources))
        {
            if (themes.TryGetValue(name, out var found) && found is ResourceDictionary dictionary
                && dictionary.TryGetValue(key, out var value) && value is Brush brush)
            {
                return brush;
            }
        }
        return null;
    }

    // Every copy of the generated token dictionary: the app merges one, and each style dictionary that names token
    // brushes (settings, launcher surfaces, plugin metrics, multiline surfaces) merges its own, which its styles
    // resolve from first. A copy missed here keeps its first colours in every window that uses those styles.
    private static IEnumerable<IDictionary<object, object>> TokenThemeDictionaries(ResourceDictionary root)
    {
        foreach (var merged in root.MergedDictionaries)
        {
            if (merged.ThemeDictionaries.TryGetValue("Dark", out var dark) && dark is ResourceDictionary d
                && d.ContainsKey($"Flash{ColorRole.BgWindow}Brush"))
            {
                yield return merged.ThemeDictionaries;
            }
            foreach (var nested in TokenThemeDictionaries(merged))
            {
                yield return nested;
            }
        }
    }
}

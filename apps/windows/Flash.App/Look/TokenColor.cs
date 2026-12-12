using Flash.Design;
#if !FLASH_COLOR_ONLY
using Microsoft.UI.Xaml.Media;
#endif
using Windows.UI;

namespace Flash.App.Look;

/// <summary>
/// The one place a 0xRRGGBB value becomes a Windows colour, for surfaces that code paints: a token's, or a
/// plugin's swatch colour, which is data the core checked and not a design value.
/// </summary>
internal static class TokenColor
{
    /// <summary>The role's Dark value when <paramref name="dark"/>, its Light value otherwise, after the active
    /// theme and accent replaced it: a base token read here follows the theme like the XAML brushes do.</summary>
    public static Color For(ThemedColor role, bool dark)
    {
        var themed = Flash.Kit.Look.ActiveTheme.Current.Remap(role);
        return FromRgb(dark ? themed.Dark : themed.Light);
    }

    /// <summary>An opaque colour from a 0xRRGGBB token value.</summary>
    public static Color FromRgb(uint rgb) =>
        Color.FromArgb(0xFF, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);

#if !FLASH_COLOR_ONLY
    // The tests compile this file without WinUI, so the brush stays out of their build.

    /// <summary>A new brush of the opaque colour 0xRRGGBB; its owner changes <see cref="SolidColorBrush.Color"/> to reuse it.</summary>
    public static SolidColorBrush Brush(uint rgb) => new(FromRgb(rgb));
#endif
}

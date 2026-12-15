using Flash.Design;
using Fallback = Flash.Design.FlashTokens.Color.AccentPalette.Windows;

namespace Flash.Kit.Look;

/// <summary>The accent ramp Windows reports for the user's personalization colour, as 0xRRGGBB values.</summary>
/// <param name="Accent">UIColorType.Accent.</param>
/// <param name="Light1">UIColorType.AccentLight1.</param>
/// <param name="Light2">UIColorType.AccentLight2.</param>
/// <param name="Light3">UIColorType.AccentLight3.</param>
/// <param name="Dark1">UIColorType.AccentDark1.</param>
/// <param name="Dark2">UIColorType.AccentDark2.</param>
/// <param name="Dark3">UIColorType.AccentDark3.</param>
public readonly record struct WindowsAccentRamp(uint Accent, uint Light1, uint Light2, uint Light3, uint Dark1, uint Dark2, uint Dark3);

/// <summary>
/// What the System theme and the Windows accent follow: whether Windows is in dark mode and, when it could be
/// read, the live accent ramp.
/// </summary>
/// <param name="IsDark">Whether the Windows app mode is dark.</param>
/// <param name="Accent">The accent ramp, or null when it could not be read (the token fallback is used).</param>
public readonly record struct SystemLook(bool IsDark, WindowsAccentRamp? Accent)
{
    /// <summary>Before Windows has been asked: dark, with the token fallback accent.</summary>
    public static SystemLook Unknown { get; } = new(true, null);

    private static SystemLook _current = Unknown;
    private static readonly Lock _gate = new();

    /// <summary>The latest look the app read from Windows; any thread may read it.</summary>
    public static SystemLook Current
    {
        get
        {
            lock (_gate)
            {
                return _current;
            }
        }
        set
        {
            lock (_gate)
            {
                _current = value;
            }
        }
    }

    /// <summary>
    /// Whether a foreground colour reads as light, so the mode is dark: the perceived-brightness test Microsoft's
    /// "Support Dark and Light themes in Win32 apps" guidance applies to <c>UIColorType.Foreground</c>.
    /// </summary>
    public static bool IsColorLight(uint rgb)
    {
        var (r, g, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
        return (5 * g) + (2 * r) + b > 8 * 128;
    }
}

/// <summary>WCAG 2 relative luminance and contrast ratio of opaque 0xRRGGBB colours.</summary>
public static class Contrast
{
    /// <summary>The contrast ratio of two colours, 1 to 21.</summary>
    public static double Ratio(uint a, uint b)
    {
        var (la, lb) = (Luminance(a), Luminance(b));
        return (Math.Max(la, lb) + 0.05) / (Math.Min(la, lb) + 0.05);
    }

    /// <summary>The relative luminance of a colour.</summary>
    public static double Luminance(uint rgb)
    {
        static double Channel(uint c)
        {
            var v = c / 255.0;
            return v <= 0.04045 ? v / 12.92 : Math.Pow((v + 0.055) / 1.055, 2.4);
        }
        return (0.2126 * Channel((rgb >> 16) & 0xFF)) + (0.7152 * Channel((rgb >> 8) & 0xFF)) + (0.0722 * Channel(rgb & 0xFF));
    }
}

/// <summary>
/// Turns the live Windows accent ramp into Flash's four accent roles for one theme, keeping every pair the design
/// checks demand legible: text on the fill and on the pressed fill at least 4.5:1, link text at least 4.5:1 on the
/// window and card, and the fill at least 3:1 on the window. A ramp that cannot meet them falls back to the
/// <c>color.accentPalette.windows</c> tokens, Windows' own default blue.
/// </summary>
public static class WindowsAccent
{
    /// <summary>The text and glyph minimum.</summary>
    public const double TextMinimum = 4.5;

    /// <summary>The non-text (fill on window) minimum.</summary>
    public const double GlyphMinimum = 3.0;

    /// <summary>The accent roles for a dark or light theme whose window and card are given; null when the
    /// ramp cannot be made legible there.</summary>
    public static (uint Fill, uint Pressed, uint OnFill, uint Text)? Resolve(WindowsAccentRamp ramp, bool dark, uint window, uint card)
    {
        // Dark mode uses the lighter end of the ramp and light mode the darker end, as Windows' own controls do
        // (AccentFillColorDefault is AccentLight2 in dark and AccentDark1 in light).
        uint[] fills = dark ? [ramp.Light2, ramp.Light1, ramp.Light3, ramp.Accent] : [ramp.Dark1, ramp.Dark2, ramp.Accent, ramp.Dark3];
        uint[] texts = dark ? [ramp.Light2, ramp.Light3, ramp.Light1] : [ramp.Dark1, ramp.Dark2, ramp.Dark3];
        foreach (var fill in fills)
        {
            if (Contrast.Ratio(fill, window) < GlyphMinimum)
            {
                continue;
            }
            var pressed = Step(ramp, fill);
            if (OnFill(fill, pressed) is not { } onFill)
            {
                continue;
            }
            foreach (var text in texts)
            {
                if (Contrast.Ratio(text, window) >= TextMinimum && Contrast.Ratio(text, card) >= TextMinimum)
                {
                    return (fill, pressed, onFill, text);
                }
            }
        }
        return null;
    }

    /// <summary>The accent role pairs for both polarities, or the token fallback for each one that cannot be made legible.</summary>
    public static (ThemedColor Fill, ThemedColor Pressed, ThemedColor OnFill, ThemedColor Text) Roles(WindowsAccentRamp? ramp, ThemedColor window, ThemedColor card)
    {
        var dark = ramp is { } r ? Resolve(r, dark: true, window.Dark, card.Dark) : null;
        var light = ramp is { } q ? Resolve(q, dark: false, window.Light, card.Light) : null;
        var d = dark ?? (Fallback.Fill.Dark, Fallback.FillPressed.Dark, Fallback.OnFill.Dark, Fallback.Text.Dark);
        var l = light ?? (Fallback.Fill.Light, Fallback.FillPressed.Light, Fallback.OnFill.Light, Fallback.Text.Light);
        return (
            new ThemedColor(l.Fill, d.Fill, Fallback.Fill.HighContrastResource),
            new ThemedColor(l.Pressed, d.Pressed, Fallback.FillPressed.HighContrastResource),
            new ThemedColor(l.OnFill, d.OnFill, Fallback.OnFill.HighContrastResource),
            new ThemedColor(l.Text, d.Text, Fallback.Text.HighContrastResource));
    }

    // Black or white, whichever stays at least 4.5:1 on both the fill and its pressed step.
    private static uint? OnFill(uint fill, uint pressed)
    {
        const uint Black = 0x000000, White = 0xFFFFFF;
        var black = Math.Min(Contrast.Ratio(Black, fill), Contrast.Ratio(Black, pressed));
        var white = Math.Min(Contrast.Ratio(White, fill), Contrast.Ratio(White, pressed));
        var best = black >= white ? (Black, black) : (White, white);
        return best.Item2 >= TextMinimum ? best.Item1 : null;
    }

    // The pressed state is the ramp's next step toward the accent's own darker side.
    private static uint Step(WindowsAccentRamp ramp, uint fill)
    {
        if (fill == ramp.Light3)
        {
            return ramp.Light2;
        }
        if (fill == ramp.Light2)
        {
            return ramp.Light1;
        }
        if (fill == ramp.Light1)
        {
            return ramp.Accent;
        }
        if (fill == ramp.Accent)
        {
            return ramp.Dark1;
        }
        if (fill == ramp.Dark1)
        {
            return ramp.Dark2;
        }
        return ramp.Dark3;
    }
}

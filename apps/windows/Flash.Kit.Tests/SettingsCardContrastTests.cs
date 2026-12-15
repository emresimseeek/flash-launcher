using Flash.Kit.Look;

namespace Flash.Kit.Tests;

/// <summary>
/// The settings cards are translucent over a translucent window veil over Mica, so their text contrast depends
/// on what Mica draws. These tests take the worst case Mica can show behind each theme (pure black and pure
/// white, which the real material never reaches) and require the card's composite colour to keep body text
/// readable.
/// </summary>
public sealed class SettingsCardContrastTests
{
    private static readonly uint[] _micaExtremes = [0x000000u, 0xFFFFFFu];

    public static TheoryData<FlashTheme, bool> Themes()
    {
        var data = new TheoryData<FlashTheme, bool>();
        foreach (var (theme, _, _) in ThemeCatalog.Themes)
        {
            data.Add(theme, false);
            data.Add(theme, true);
        }
        return data;
    }

    [Theory]
    [MemberData(nameof(Themes))]
    public void CardTextKeepsItsContrastOverAnyMica(FlashTheme theme, bool systemDark)
    {
        var resolution = new ThemeResolution(theme, FlashAccent.Default, null, 0, new SystemLook(systemDark, null));
        var micaVeil = resolution.Glass.MicaVeil;
        var cardVeil = resolution.CardVeil;
        var window = resolution.Rgb(ColorRole.BgWindow);
        var card = resolution.Rgb(ColorRole.BgCard);
        foreach (var mica in _micaExtremes)
        {
            var behind = Over(window, micaVeil, mica);
            var surface = Over(card, cardVeil, behind);
            Assert.True(Contrast(resolution.Rgb(ColorRole.TextPrimary), surface) >= 4.5,
                $"{theme} dark={systemDark} primary on card over mica {mica:X6}: {Contrast(resolution.Rgb(ColorRole.TextPrimary), surface):F2}");
            Assert.True(Contrast(resolution.Rgb(ColorRole.TextSecondary), surface) >= 4.5,
                $"{theme} dark={systemDark} secondary on card over mica {mica:X6}: {Contrast(resolution.Rgb(ColorRole.TextSecondary), surface):F2}");
        }
    }

    [Fact]
    public void HighContrastCardsAreSolid() =>
        Assert.Equal(1.0, new ThemeResolution(FlashTheme.HighContrast, FlashAccent.Default).CardVeil);

    [Fact]
    public void EveryOtherThemeLetsMicaThrough()
    {
        foreach (var (theme, _, _) in ThemeCatalog.Themes)
        {
            if (theme != FlashTheme.HighContrast)
            {
                Assert.InRange(new ThemeResolution(theme, FlashAccent.Default).CardVeil, 0.5, 0.95);
            }
        }
    }

    private static uint Over(uint top, double alpha, uint bottom)
    {
        static uint Channel(uint c, int shift) => (c >> shift) & 0xFF;
        uint Mix(int shift) => (uint)Math.Round(Channel(top, shift) * alpha + Channel(bottom, shift) * (1 - alpha));
        return (Mix(16) << 16) | (Mix(8) << 8) | Mix(0);
    }

    private static double Contrast(uint a, uint b)
    {
        var la = Luminance(a);
        var lb = Luminance(b);
        return (Math.Max(la, lb) + 0.05) / (Math.Min(la, lb) + 0.05);
    }

    private static double Luminance(uint rgb)
    {
        static double Linear(uint c)
        {
            var s = c / 255.0;
            return s <= 0.04045 ? s / 12.92 : Math.Pow((s + 0.055) / 1.055, 2.4);
        }
        return 0.2126 * Linear((rgb >> 16) & 0xFF) + 0.7152 * Linear((rgb >> 8) & 0xFF) + 0.0722 * Linear(rgb & 0xFF);
    }
}

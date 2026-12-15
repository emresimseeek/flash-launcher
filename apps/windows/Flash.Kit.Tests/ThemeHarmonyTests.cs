using Flash.Design;
using Flash.Kit.Look;

namespace Flash.Kit.Tests;

/// <summary>The System theme, the live Windows accent, and the curated palettes' legibility and glass.</summary>
public sealed class ThemeHarmonyTests
{
    // Windows 11's default blue accent ramp, as UISettings reports it.
    private static readonly WindowsAccentRamp _defaultBlue = new(0x0078D4, 0x429CE3, 0x76B9ED, 0x99EBFF, 0x005A9E, 0x004275, 0x002642);

    [Fact]
    public void SystemFollowsWindowsDarkAsSpaceBlack()
    {
        var resolved = new ThemeResolution(FlashTheme.System, FlashAccent.Default, null, 0, new SystemLook(true, null));
        Assert.True(resolved.IsDark);
        Assert.Equal(FlashTheme.Default, resolved.EffectiveTheme);
        Assert.Equal(FlashTokens.Color.Bg.Window.Dark, resolved.Rgb(ColorRole.BgWindow));
        Assert.Equal(0x0B0B0Bu, resolved.Rgb(ColorRole.BgWindow));
        Assert.Equal(0xD6CFC2u, resolved.Rgb(ColorRole.AccentFill));
    }

    [Fact]
    public void SystemFollowsWindowsLightAsWarmCream()
    {
        var resolved = new ThemeResolution(FlashTheme.System, FlashAccent.Default, null, 0, new SystemLook(false, null));
        Assert.False(resolved.IsDark);
        Assert.Equal(FlashTheme.Light, resolved.EffectiveTheme);
        Assert.Equal(0xFAF7F0u, resolved.Rgb(ColorRole.BgWindow));
        Assert.Equal(0x264B8Cu, resolved.Rgb(ColorRole.AccentFill));
        Assert.Equal(0x1C1917u, resolved.Rgb(ColorRole.TextPrimary));
    }

    [Fact]
    public void AWindowsModeChangeRepaintsOnlyThemesThatFollowIt()
    {
        var dark = new ThemeResolution(FlashTheme.System, FlashAccent.Default, null, 0, new SystemLook(true, null));
        var light = new ThemeResolution(FlashTheme.System, FlashAccent.Default, null, 0, new SystemLook(false, null));
        Assert.False(dark.SameLook(light));
        var nordDark = new ThemeResolution(FlashTheme.Nord, FlashAccent.Default, null, 0, new SystemLook(true, null));
        var nordLight = new ThemeResolution(FlashTheme.Nord, FlashAccent.Default, null, 0, new SystemLook(false, null));
        Assert.True(nordDark.SameLook(nordLight));
    }

    [Fact]
    public void AWindowsAccentChangeRepaintsTheWindowsAccent()
    {
        var green = new WindowsAccentRamp(0x107C10, 0x3A9A3A, 0x6CCB5F, 0x9FE29A, 0x0B5A0B, 0x084608, 0x053005);
        var blue = new ThemeResolution(FlashTheme.Default, FlashAccent.Windows, null, 0, new SystemLook(true, _defaultBlue));
        var greener = new ThemeResolution(FlashTheme.Default, FlashAccent.Windows, null, 0, new SystemLook(true, green));
        Assert.False(blue.SameLook(greener));
        var ember = new ThemeResolution(FlashTheme.Default, FlashAccent.Ember, null, 0, new SystemLook(true, _defaultBlue));
        var emberAgain = new ThemeResolution(FlashTheme.Default, FlashAccent.Ember, null, 0, new SystemLook(true, green));
        Assert.True(ember.SameLook(emberAgain));
    }

    [Fact]
    public void TheWindowsAccentUsesTheLighterRampInDarkAndTheDarkerInLight()
    {
        var dark = new ThemeResolution(FlashTheme.Default, FlashAccent.Windows, null, 0, new SystemLook(true, _defaultBlue));
        Assert.Equal(_defaultBlue.Light2, dark.Rgb(ColorRole.AccentFill));
        Assert.Equal(_defaultBlue.Light2, dark.Rgb(ColorRole.StrokeFocus));
        var light = new ThemeResolution(FlashTheme.Light, FlashAccent.Windows, null, 0, new SystemLook(false, _defaultBlue));
        Assert.Equal(_defaultBlue.Dark1, light.Rgb(ColorRole.AccentFill));
        Assert.Equal(0xFFFFFFu, light.Rgb(ColorRole.AccentOnFill));
        Assert.Equal(_defaultBlue.Dark1, light.SwatchRgb(FlashAccent.Windows));
    }

    [Fact]
    public void WithoutALiveAccentTheWindowsAccentIsTheTokenFallback()
    {
        var resolved = new ThemeResolution(FlashTheme.Default, FlashAccent.Windows, null, 0, SystemLook.Unknown);
        Assert.Equal(FlashTokens.Color.AccentPalette.Windows.Fill.Dark, resolved.Rgb(ColorRole.AccentFill));
        Assert.Equal(FlashTokens.Color.AccentPalette.Windows.OnFill.Dark, resolved.Rgb(ColorRole.AccentOnFill));
    }

    [Fact]
    public void ARampThatCannotBeMadeLegibleFallsBackToTheTokens()
    {
        // A flat mid grey: no step reaches 3:1 on the Warm Cream window and 4.5:1 text with one ink.
        var grey = new WindowsAccentRamp(0xB0B0B0, 0xB0B0B0, 0xB0B0B0, 0xB0B0B0, 0xB0B0B0, 0xB0B0B0, 0xB0B0B0);
        Assert.Null(WindowsAccent.Resolve(grey, dark: false, 0xFAF7F0, 0xF2EDE3));
        var resolved = new ThemeResolution(FlashTheme.Light, FlashAccent.Windows, null, 0, new SystemLook(false, grey));
        Assert.Equal(FlashTokens.Color.AccentPalette.Windows.Fill.Light, resolved.Rgb(ColorRole.AccentFill));
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void EveryResolvedWindowsAccentMeetsTheContrastMinimums(bool dark)
    {
        var random = new Random(20261215);
        foreach (var theme in ThemeCatalog.Themes.Select(t => t.Theme))
        {
            for (var i = 0; i < 200; i++)
            {
                var ramp = RandomRamp(random);
                var resolved = new ThemeResolution(theme, FlashAccent.Windows, null, 0, new SystemLook(dark, ramp));
                var window = resolved.Rgb(ColorRole.BgWindow);
                var card = resolved.Rgb(ColorRole.BgCard);
                var fill = resolved.Rgb(ColorRole.AccentFill);
                var onFill = resolved.Rgb(ColorRole.AccentOnFill);
                Assert.True(Contrast.Ratio(onFill, fill) >= 4.5, $"{theme} onFill on fill");
                Assert.True(Contrast.Ratio(onFill, resolved.Rgb(ColorRole.AccentFillPressed)) >= 4.5, $"{theme} onFill on pressed");
                Assert.True(Contrast.Ratio(resolved.Rgb(ColorRole.AccentText), window) >= 4.5, $"{theme} text on window");
                Assert.True(Contrast.Ratio(resolved.Rgb(ColorRole.AccentText), card) >= 4.5, $"{theme} text on card");
                Assert.True(Contrast.Ratio(fill, window) >= 3.0, $"{theme} fill on window");
            }
        }
    }

    [Theory]
    [InlineData(0xFFFFFFu, true)]
    [InlineData(0x000000u, false)]
    [InlineData(0xE4E4E4u, true)]
    [InlineData(0x1F1F1Fu, false)]
    public void ALightForegroundMeansDarkMode(uint foreground, bool light) => Assert.Equal(light, SystemLook.IsColorLight(foreground));

    [Fact]
    public void ContrastMatchesTheWcagExtremes()
    {
        Assert.Equal(21.0, Contrast.Ratio(0x000000, 0xFFFFFF), 3);
        Assert.Equal(1.0, Contrast.Ratio(0x777777, 0x777777), 3);
    }

    [Fact]
    public void EveryCuratedThemeKeepsItsTextLegible()
    {
        foreach (var (theme, _, label) in ThemeCatalog.Themes)
        {
            foreach (var systemDark in new[] { true, false })
            {
                var r = new ThemeResolution(theme, FlashAccent.Default, null, 0, new SystemLook(systemDark, null));
                var minimum = theme == FlashTheme.HighContrast ? 7.0 : 4.5;
                Assert.True(Contrast.Ratio(r.Rgb(ColorRole.TextPrimary), r.Rgb(ColorRole.BgWindow)) >= minimum, label);
                Assert.True(Contrast.Ratio(r.Rgb(ColorRole.TextPrimary), r.Rgb(ColorRole.BgCard)) >= minimum, label);
                Assert.True(Contrast.Ratio(r.Rgb(ColorRole.TextSecondary), r.Rgb(ColorRole.BgWindow)) >= 4.5, label);
                Assert.True(Contrast.Ratio(r.Rgb(ColorRole.AccentOnFill), r.Rgb(ColorRole.AccentFill)) >= 4.5, label);
                Assert.True(Contrast.Ratio(r.Rgb(ColorRole.TextOnSelection), r.Rgb(ColorRole.FillSelected)) >= 4.5, label);
            }
        }
    }

    [Fact]
    public void TheNewPalettesUseTheirNamedSurfaces()
    {
        Assert.Equal(0x2E3440u, ThemeResolution.Preview(FlashTheme.Nord).Window);
        Assert.Equal(0x373E4Du, ThemeResolution.Preview(FlashTheme.Nord).Card);
        Assert.Equal(0xECEFF4u, ThemeResolution.Preview(FlashTheme.Nord).Text);
        Assert.Equal(0x0B0F1Au, ThemeResolution.Preview(FlashTheme.Midnight).Window);
        Assert.Equal(0x12192Bu, ThemeResolution.Preview(FlashTheme.Midnight).Card);
        Assert.Equal(0xFBF6EEu, ThemeResolution.Preview(FlashTheme.WarmPaper).Window);
        Assert.Equal(0xFFFDF9u, ThemeResolution.Preview(FlashTheme.WarmPaper).Card);
        Assert.Equal(0x221C16u, ThemeResolution.Preview(FlashTheme.WarmPaper).Text);
        Assert.Equal(0x000000u, ThemeResolution.Preview(FlashTheme.HighContrast).Window);
        Assert.Equal(0xFFFFFFu, ThemeResolution.Preview(FlashTheme.HighContrast).Text);
        Assert.False(ThemeResolution.Preview(FlashTheme.WarmPaper).IsDark);
    }

    [Fact]
    public void EachThemeHasItsOwnGlassAndHighContrastIsSolid()
    {
        foreach (var (theme, _, label) in ThemeCatalog.Themes)
        {
            var glass = new ThemeResolution(theme, FlashAccent.Default, null, 0, SystemLook.Unknown).Glass;
            Assert.InRange(glass.TintOpacity, 0.5, 1.0);
            Assert.InRange(glass.LuminosityOpacity, 0.5, 1.0);
            Assert.InRange(glass.MicaVeil, 0.3, 1.0);
            _ = label;
        }
        var solid = new ThemeResolution(FlashTheme.HighContrast, FlashAccent.Default).Glass;
        Assert.Equal((1.0, 1.0, 1.0), solid);
        var systemLight = new ThemeResolution(FlashTheme.System, FlashAccent.Default, null, 0, new SystemLook(false, null)).Glass;
        Assert.Equal(FlashTokens.Glass.Light.TintOpacity, systemLight.TintOpacity);
        var systemDark = new ThemeResolution(FlashTheme.System, FlashAccent.Default, null, 0, new SystemLook(true, null)).Glass;
        Assert.Equal(FlashTokens.Glass.Dark.TintOpacity, systemDark.TintOpacity);
    }

    private static WindowsAccentRamp RandomRamp(Random random)
    {
        uint Next() => (uint)random.Next(0, 0x1000000);
        return new WindowsAccentRamp(Next(), Next(), Next(), Next(), Next(), Next(), Next());
    }
}

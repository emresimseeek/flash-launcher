using Flash.App.Look;
using Flash.Design;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace Flash.App;

/// <summary>The smoked glass's own marks over the acrylic: the top sheen and the rim hairline.</summary>
public sealed partial class LauncherWindow
{
    private readonly LinearGradientBrush _sheen = new() { StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(0, 1) };

    // Called once from the constructor, after the high-contrast source exists.
    private void InitChrome()
    {
        _sheen.GradientStops.Add(new GradientStop { Offset = 0 });
        _sheen.GradientStops.Add(new GradientStop { Offset = 1 });
        ChromeSheen.Background = _sheen;
        ChromeRim.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        _highContrast.Changed += (_, _) => PaintChrome();
        Panel.ActualThemeChanged += (_, _) => PaintChrome();
        PaintChrome();
    }

    // The sheen is the chrome sheen colour at its token strength fading to clear; high contrast draws neither
    // mark, so the system colours alone frame the panel.
    private void PaintChrome()
    {
        var contrast = _highContrast.HighContrast;
        ChromeSheen.Visibility = contrast ? Visibility.Collapsed : Visibility.Visible;
        ChromeRim.Visibility = contrast ? Visibility.Collapsed : Visibility.Visible;
        var peak = TokenColor.For(FlashTokens.Color.Chrome.Sheen, Panel.ActualTheme != ElementTheme.Light);
        peak.A = (byte)Math.Round(byte.MaxValue * FlashTokens.Launcher.SheenOpacity);
        var clear = peak;
        clear.A = 0;
        _sheen.GradientStops[0].Color = peak;
        _sheen.GradientStops[1].Color = clear;
    }
}

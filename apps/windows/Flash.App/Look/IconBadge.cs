using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Icons;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.UI.ViewManagement;

namespace Flash.App.Look;

/// <summary>
/// A coloured rounded-square badge with a white system glyph: the icon of a built-in page, command or row, as the
/// Mac app's squircle icons draw it. The tones are the same in both themes, so a theme switch leaves them as they
/// are; in high contrast the badge is the system highlight with its highlight text, so it never invents colours.
/// </summary>
internal static class IconBadge
{
    private static readonly AccessibilitySettings _accessibility = new();
    private static readonly LinearGradientBrush?[] _fills = new LinearGradientBrush?[Enum.GetValues<BadgeTone>().Length];
    private static SolidColorBrush? _contrastFill;

    /// <summary>A badge <paramref name="size"/> square with a glyph <paramref name="glyph"/> square, not yet painted.</summary>
    public static Border Create(double size, double radius, double glyph)
    {
        var icon = new SymbolIcon { Style = SettingsUi.StyleOf("IconBadgeGlyph") };
        var badge = new Border
        {
            Width = size,
            Height = size,
            CornerRadius = new CornerRadius(radius),
            VerticalAlignment = VerticalAlignment.Center,
            Child = new Viewbox
            {
                Width = glyph,
                Height = glyph,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Child = icon,
            },
        };
        // The title beside it names the row; the badge only decorates it.
        AutomationProperties.SetAccessibilityView(badge, AccessibilityView.Raw);
        return badge;
    }

    /// <summary>Gives a badge from <see cref="Create"/> (or the launcher row's) its tone and glyph.</summary>
    public static void Paint(Border badge, BadgeTone tone, Symbol symbol)
    {
        badge.Background = Fill(tone);
        if (badge.Child is Viewbox { Child: SymbolIcon icon })
        {
            icon.Symbol = symbol;
        }
    }

    /// <summary>The badge fill of <paramref name="tone"/>: its token gradient, top to bottom, or the contrast
    /// theme's highlight.</summary>
    public static Brush Fill(BadgeTone tone)
    {
        if (_accessibility.HighContrast)
        {
            return _contrastFill ??= TokenColor.Brush(Flash.App.DesktopShell.DockPaint.SystemRgb(Windows.Win32.Graphics.Gdi.SYS_COLOR_INDEX.COLOR_HIGHLIGHT));
        }
        return _fills[(int)tone] ??= Gradient(tone);
    }

    private static LinearGradientBrush Gradient(BadgeTone tone)
    {
        var (top, bottom) = Stops(tone);
        var brush = new LinearGradientBrush
        {
            MappingMode = BrushMappingMode.RelativeToBoundingBox,
            StartPoint = new Point(0.5, 0),
            EndPoint = new Point(0.5, 1),
        };
        // The tones do not change with the theme, so the dark value is the value.
        brush.GradientStops.Add(new GradientStop { Color = TokenColor.FromRgb(top.Dark), Offset = 0 });
        brush.GradientStops.Add(new GradientStop { Color = TokenColor.FromRgb(bottom.Dark), Offset = 1 });
        return brush;
    }

    private static (ThemedColor Top, ThemedColor Bottom) Stops(BadgeTone tone) => tone switch
    {
        BadgeTone.Coral => (FlashTokens.Color.IconTone.CoralTop, FlashTokens.Color.IconTone.CoralBottom),
        BadgeTone.Indigo => (FlashTokens.Color.IconTone.IndigoTop, FlashTokens.Color.IconTone.IndigoBottom),
        BadgeTone.Emerald => (FlashTokens.Color.IconTone.EmeraldTop, FlashTokens.Color.IconTone.EmeraldBottom),
        BadgeTone.Amber => (FlashTokens.Color.IconTone.AmberTop, FlashTokens.Color.IconTone.AmberBottom),
        BadgeTone.Violet => (FlashTokens.Color.IconTone.VioletTop, FlashTokens.Color.IconTone.VioletBottom),
        BadgeTone.Sky => (FlashTokens.Color.IconTone.SkyTop, FlashTokens.Color.IconTone.SkyBottom),
        BadgeTone.Azure => (FlashTokens.Color.IconTone.AzureTop, FlashTokens.Color.IconTone.AzureBottom),
        BadgeTone.Rose => (FlashTokens.Color.IconTone.RoseTop, FlashTokens.Color.IconTone.RoseBottom),
        BadgeTone.Teal => (FlashTokens.Color.IconTone.TealTop, FlashTokens.Color.IconTone.TealBottom),
        BadgeTone.Gold => (FlashTokens.Color.IconTone.GoldTop, FlashTokens.Color.IconTone.GoldBottom),
        BadgeTone.Magenta => (FlashTokens.Color.IconTone.MagentaTop, FlashTokens.Color.IconTone.MagentaBottom),
        _ => (FlashTokens.Color.IconTone.SlateTop, FlashTokens.Color.IconTone.SlateBottom),
    };
}

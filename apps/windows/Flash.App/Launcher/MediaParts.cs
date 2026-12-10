using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.NowPlaying;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

/// <summary>
/// The track position as a bar the pointer drags, shared by the Media Controller and the tray player: a
/// token-styled progress bar in place of a slider, whose look would come from the system accent. A drag
/// moves the bar at once and seeks when the pointer lets go.
/// </summary>
internal sealed class MediaScrubber
{
    private readonly Grid _bar = new();
    private readonly SolidColorBrush _hit = TokenColor.Brush(FlashTokens.Color.Bg.Window.Dark);
    private readonly ProgressBar _position = new() { Minimum = 0, Maximum = PluginMetrics.Scale, IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private bool _dragging;

    public MediaScrubber(Action<double> seek, string automationId)
    {
        // A fully clear brush still takes the pointer, so the whole row's height is the bar's hit area.
        _hit.Color = MediaPaint.Clear(_hit.Color);
        _position.Style = VisualPaint.Bars[(int)MetricTone.Accent];
        _bar.Background = _hit;
        _bar.Height = FlashTokens.Launcher.FooterButtonHeight;
        _bar.Children.Add(_position);
        AutomationProperties.SetName(_bar, "Track Position");
        AutomationProperties.SetAutomationId(_bar, automationId);
        _bar.PointerPressed += (_, e) =>
        {
            if (!CanSeek || !_bar.CapturePointer(e.Pointer))
            {
                return;
            }
            _dragging = true;
            _position.Value = Fraction(e) * PluginMetrics.Scale;
        };
        _bar.PointerMoved += (_, e) =>
        {
            if (_dragging)
            {
                _position.Value = Fraction(e) * PluginMetrics.Scale;
            }
        };
        _bar.PointerReleased += (_, e) =>
        {
            if (!_dragging)
            {
                return;
            }
            _dragging = false;
            _bar.ReleasePointerCapture(e.Pointer);
            seek(Fraction(e));
        };
        _bar.PointerCaptureLost += (_, _) => _dragging = false;
    }

    /// <summary>The bar.</summary>
    public FrameworkElement Root => _bar;

    /// <summary>Whether a press seeks: the player takes a new position and the track has a length.</summary>
    public bool CanSeek { get; set; }

    /// <summary>Moves the bar to where <paramref name="clock"/> stands at <paramref name="now"/>, unless a drag holds it.</summary>
    public void Show(PlaybackClock clock, DateTimeOffset now)
    {
        CanSeek = clock.CanSeek;
        if (!_dragging)
        {
            _position.Value = clock.FractionAt(now) * PluginMetrics.Scale;
        }
    }

    private double Fraction(PointerRoutedEventArgs e)
    {
        var width = _bar.ActualWidth;
        return width > 0 ? Math.Clamp(e.GetCurrentPoint(_bar).Position.X / width, 0, 1) : 0;
    }
}

/// <summary>
/// Values the design has no token for yet. Each is temporary: it is listed as a missing media token and
/// goes once the token exists. The values are the Mac's unless a member says otherwise.
/// </summary>
internal static class MediaLook
{
    /// <summary>The blurred cover's strength behind a dark surface.</summary>
    public const double BackdropOpacityDark = 0.85;

    /// <summary>The blurred cover's strength behind a light surface.</summary>
    public const double BackdropOpacityLight = 0.48;

    /// <summary>The scrim's alpha at the top, dark surface.</summary>
    public const double ScrimTopDark = 0.22;

    /// <summary>The scrim's alpha at the top, light surface.</summary>
    public const double ScrimTopLight = 0.42;

    /// <summary>The scrim's alpha at the bottom, where the text sits, dark surface.</summary>
    public const double ScrimBottomDark = 0.64;

    /// <summary>The scrim's alpha at the bottom, light surface.</summary>
    public const double ScrimBottomLight = 0.78;

    /// <summary>The longer side of the thumbnail the backdrop blurs, in pixels.</summary>
    public const uint BlurThumbnailSide = 220;

    /// <summary>The backdrop blur's radius, in thumbnail pixels.</summary>
    public const int BlurRadius = 16;

    /// <summary>The tray flyout's width: the width it has been drawn at (the Mac's widget is 336).</summary>
    public const double FlyoutWidth = 350;

    /// <summary>The tray flyout's cover side: the side it has been drawn at (the Mac's is 88).</summary>
    public const double FlyoutCoverSide = 90;

    /// <summary>The tray flyout's content height above its footer: the height it has been drawn at (the
    /// Mac's widget is 158 high in all, its footer 28 of that).</summary>
    public const double FlyoutContentHeight = 120;

    /// <summary>The blurred cover's strength for the surface's theme.</summary>
    public static double BackdropOpacity(bool dark) => dark ? BackdropOpacityDark : BackdropOpacityLight;
}

/// <summary>The pieces both media surfaces build the same way.</summary>
internal static class MediaPaint
{
    /// <summary>The small caps line and the inactive lyric line.</summary>
    public static readonly Style Eyebrow = SettingsUi.StyleOf("SettingsSubheading");

    /// <summary>The track title and the active lyric line.</summary>
    public static readonly Style Title = SettingsUi.StyleOf("SettingsBodyMedium");

    /// <summary>The subtitle, the times and the lyrics message.</summary>
    public static readonly Style Note = SettingsUi.StyleOf("SettingsNote");

    /// <summary>A control's face.</summary>
    public static readonly Style ButtonFace = SettingsUi.StyleOf("SettingsSecondaryButton");

    /// <summary>The play button's and the shown player's face.</summary>
    public static readonly Style PrimaryFace = SettingsUi.StyleOf("SettingsPrimaryButton");

    /// <summary><paramref name="color"/> fully transparent, so a fade to it never darkens on the way.</summary>
    public static Windows.UI.Color Clear(Windows.UI.Color color)
    {
        color.A = 0;
        return color;
    }

    /// <summary>The scrim's two stops over the cover: the window colour, light at the top and heavier where
    /// the text sits.</summary>
    public static void Scrim(LinearGradientBrush scrim, bool dark, bool contrast)
    {
        var window = TokenColor.For(FlashTokens.Color.Bg.Window, dark);
        var light = window;
        light.A = (byte)Math.Round(byte.MaxValue * (dark ? MediaLook.ScrimTopDark : MediaLook.ScrimTopLight));
        var heavy = window;
        heavy.A = (byte)Math.Round(byte.MaxValue * (dark ? MediaLook.ScrimBottomDark : MediaLook.ScrimBottomLight));
        scrim.GradientStops[0].Color = contrast ? Clear(light) : light;
        scrim.GradientStops[1].Color = contrast ? Clear(heavy) : heavy;
    }

    /// <summary>A vertical scrim brush with its two stops.</summary>
    public static LinearGradientBrush NewScrim()
    {
        var scrim = new LinearGradientBrush { StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(0, 1) };
        scrim.GradientStops.Add(new GradientStop { Offset = 0 });
        scrim.GradientStops.Add(new GradientStop { Offset = 1 });
        return scrim;
    }

    /// <summary>A one-line text in <paramref name="style"/> at <paramref name="size"/>, cut with an ellipsis.</summary>
    public static TextBlock Text(Style style, double size) => new()
    {
        Style = style,
        FontSize = size,
        TextWrapping = TextWrapping.NoWrap,
        TextTrimming = TextTrimming.CharacterEllipsis,
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>A square glyph button that never takes focus, named for screen readers and the tooltip.</summary>
    public static Button Glyph(Symbol symbol, double size, string name, Action click)
    {
        var button = new Button
        {
            Style = ButtonFace,
            Content = new SymbolIcon(symbol),
            Width = size,
            Height = size,
            Padding = new Thickness(0),
            IsTabStop = false,
            AllowFocusOnInteraction = false,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => click();
        return button;
    }
}

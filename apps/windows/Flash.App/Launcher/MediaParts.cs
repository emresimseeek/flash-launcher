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
/// A level as a bar the pointer drags, shared by the Media Controller and the tray player: the track position
/// and the output volume. It is a token-styled progress bar in place of a slider, whose look would come from
/// the system accent. A drag moves the bar at once. A position seeks once, when the pointer lets go; a live
/// bar (the volume, as the Mac's slider) sets its level all along the drag and says when the drag ended.
/// </summary>
internal sealed class MediaScrubber
{
    private readonly Grid _bar = new();
    private readonly SolidColorBrush _hit = TokenColor.Brush(FlashTokens.Color.Bg.Window.Dark);
    private readonly ProgressBar _position = new() { Minimum = 0, Maximum = PluginMetrics.Scale, IsTabStop = false, VerticalAlignment = VerticalAlignment.Center };
    private readonly Action<double> _set;
    private readonly Action? _dragEnded;
    private bool _isDragging;

    /// <summary>Creates the bar.</summary>
    /// <param name="set">Takes the level the user picked: on release, or all along the drag of a live bar.</param>
    /// <param name="automationId">The bar's automation id.</param>
    /// <param name="name">The bar's name for a screen reader.</param>
    /// <param name="dragEnded">Makes the bar live: called once when its drag ends, by release or by a lost
    /// capture, after the bar is free to show the real level again.</param>
    public MediaScrubber(Action<double> set, string automationId, string name = "Track Position", Action? dragEnded = null)
    {
        _set = set;
        _dragEnded = dragEnded;
        // A fully clear brush still takes the pointer, so the whole row's height is the bar's hit area.
        _hit.Color = MediaPaint.Clear(_hit.Color);
        _position.Style = VisualPaint.Bars[(int)MetricTone.Accent];
        _bar.Background = _hit;
        _bar.Height = FlashTokens.Launcher.FooterButtonHeight;
        _bar.Children.Add(_position);
        AutomationProperties.SetName(_bar, name);
        AutomationProperties.SetAutomationId(_bar, automationId);
        _bar.PointerPressed += (_, e) =>
        {
            if (!CanSeek || !_bar.CapturePointer(e.Pointer))
            {
                return;
            }
            _isDragging = true;
            Drag(Fraction(e));
        };
        _bar.PointerMoved += (_, e) =>
        {
            if (_isDragging)
            {
                Drag(Fraction(e));
            }
        };
        _bar.PointerReleased += (_, e) =>
        {
            if (!_isDragging)
            {
                return;
            }
            var fraction = Fraction(e);
            if (!IsLive)
            {
                _isDragging = false;
                _bar.ReleasePointerCapture(e.Pointer);
                _set(fraction);
                return;
            }
            Drag(fraction);
            EndDrag();
            _bar.ReleasePointerCapture(e.Pointer);
        };
        // A capture lost after the release finds the drag already ended, so a drag ends once either way.
        _bar.PointerCaptureLost += (_, _) => EndDrag();
    }

    /// <summary>The bar.</summary>
    public FrameworkElement Root => _bar;

    /// <summary>Whether a press seeks: the player takes a new position and the track has a length.</summary>
    public bool CanSeek { get; set; }

    /// <summary>Whether the bar reads as usable; a bar with nothing to set is drawn in the disabled state.</summary>
    public bool IsEnabled
    {
        get => _position.IsEnabled;
        set => _position.IsEnabled = value;
    }

    private bool IsLive => _dragEnded is not null;

    /// <summary>Moves the bar to where <paramref name="clock"/> stands at <paramref name="now"/>, unless a drag holds it.</summary>
    public void Show(PlaybackClock clock, DateTimeOffset now)
    {
        CanSeek = clock.CanSeek;
        ShowFraction(clock.FractionAt(now));
    }

    /// <summary>Moves the bar to <paramref name="fraction"/> of full, unless a drag holds it.</summary>
    public void ShowFraction(double fraction)
    {
        if (!_isDragging)
        {
            _position.Value = Math.Clamp(fraction, 0, 1) * PluginMetrics.Scale;
        }
    }

    private void Drag(double fraction)
    {
        _position.Value = fraction * PluginMetrics.Scale;
        if (IsLive)
        {
            _set(fraction);
        }
    }

    private void EndDrag()
    {
        if (!_isDragging)
        {
            return;
        }
        _isDragging = false;
        _dragEnded?.Invoke();
    }

    private double Fraction(PointerRoutedEventArgs e)
    {
        var width = _bar.ActualWidth;
        return width > 0 ? Math.Clamp(e.GetCurrentPoint(_bar).Position.X / width, 0, 1) : 0;
    }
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

    /// <summary>The blurred cover's strength for the surface's theme.</summary>
    public static double BackdropOpacity(bool dark) => dark ? FlashTokens.Media.BackdropOpacityDark : FlashTokens.Media.BackdropOpacityLight;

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
        light.A = (byte)Math.Round(byte.MaxValue * (dark ? FlashTokens.Media.ScrimTopDark : FlashTokens.Media.ScrimTopLight));
        var heavy = window;
        heavy.A = (byte)Math.Round(byte.MaxValue * (dark ? FlashTokens.Media.ScrimBottomDark : FlashTokens.Media.ScrimBottomLight));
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

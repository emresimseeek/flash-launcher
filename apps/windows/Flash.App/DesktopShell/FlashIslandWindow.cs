using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Dictation;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;

namespace Flash.App.DesktopShell;

/// <summary>
/// The island: a dark floating pill at the top center that shows one live activity (dictation, a timer, the
/// playing track) or rests as a small Flash pill. It is a tool window that never activates on show, so the app in
/// front keeps the keyboard; only a click on one of its buttons reaches it. Every look value is a design token.
/// </summary>
internal sealed partial class FlashIslandWindow : Window
{
    private readonly Border _card;
    private readonly Grid _compact;
    private readonly Grid _expanded;
    private readonly ContentControl _mark;
    private readonly SymbolIcon _timerIcon;
    private readonly Border _art;
    private readonly StackPanel _wave;
    private readonly Border[] _waveBars;
    private readonly StackPanel _equalizer;
    private readonly Storyboard _equalizerMotion = new();
    private readonly TextBlock _primary;
    private readonly TextBlock _secondary;
    private readonly TextBlock _detail;
    private readonly StackPanel _timerControls;
    private readonly StackPanel _mediaControls;
    private readonly Button _pauseResume;
    private readonly Button _playPause;
    private readonly LinearGradientBrush _sheen = new() { StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(0, 1) };
    private readonly LinearGradientBrush _rim = new() { StartPoint = new Windows.Foundation.Point(0, 0), EndPoint = new Windows.Foundation.Point(0, 1) };
    private readonly Border _sheenLayer;
    private bool _forceClose;
    private bool _closed;
    private bool _equalizerRunning;

    /// <summary>Raised when the pointer comes over the island.</summary>
    public event Action? HoverStarted;

    /// <summary>Raised when the pointer leaves the island.</summary>
    public event Action? HoverEnded;

    /// <summary>Raised when the resting pill is clicked (opens the launcher).</summary>
    public event Action? IdleClicked;

    /// <summary>Raised by the timer's Pause/Resume button.</summary>
    public event Action? TimerToggleRequested;

    /// <summary>Raised by the timer's Cancel button.</summary>
    public event Action? TimerCancelRequested;

    /// <summary>Raised by the player's buttons: -1 previous, 0 play/pause, 1 next.</summary>
    public event Action<int>? MediaRequested;

    public FlashIslandWindow(string? appearance)
    {
        Title = "Flash Island";
        _mark = ShellUi.Mark(FlashTokens.StatusItem.IconSize);
        _timerIcon = new SymbolIcon(Symbol.Clock) { Foreground = ShellUi.BrushOf("FlashHudTextBrush"), VerticalAlignment = VerticalAlignment.Center };
        _art = new Border
        {
            Width = FlashTokens.Media.PillHeight,
            Height = FlashTokens.Media.PillHeight,
            CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
            Background = ShellUi.BrushOf("FlashBgElevatedBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(_art, "flash.island.art");

        var count = (int)FlashTokens.Dictation.BarCount;
        _waveBars = new Border[count];
        _wave = Bars(_waveBars, "flash.island.wave", "FlashAccentFillBrush");
        var equalizerBars = new Border[IslandMotion.EqualizerBars];
        _equalizer = Bars(equalizerBars, "flash.island.equalizer", "FlashHudTextBrush");
        PrepareEqualizer(equalizerBars);

        _primary = ShellUi.Label("flash.island.primary", FlashTokens.Font.Size.Body);
        _primary.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Medium);
        _secondary = ShellUi.Label("flash.island.secondary", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        // One row: the compact pill is a single text line tall, so the second line sits beside the first.
        _primary.MaxWidth = FlashTokens.Media.ArtworkSize;
        var lines = new Grid { ColumnSpacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        lines.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        lines.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(_secondary, 1);
        lines.Children.Add(_primary);
        lines.Children.Add(_secondary);

        var lead = new Grid { VerticalAlignment = VerticalAlignment.Center };
        lead.Children.Add(_mark);
        lead.Children.Add(_timerIcon);
        lead.Children.Add(_art);
        lead.Children.Add(_wave);

        _compact = new Grid { ColumnSpacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        _compact.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _compact.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _compact.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(lead, 0);
        Grid.SetColumn(lines, 1);
        Grid.SetColumn(_equalizer, 2);
        _compact.Children.Add(lead);
        _compact.Children.Add(lines);
        _compact.Children.Add(_equalizer);

        _detail = ShellUi.Label("flash.island.detail", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        _pauseResume = ShellUi.IconButton(Symbol.Pause, "Pause or resume the timer", "flash.island.timer.toggle", () => TimerToggleRequested?.Invoke());
        var cancel = ShellUi.IconButton(Symbol.Cancel, "Cancel the timer", "flash.island.timer.cancel", () => TimerCancelRequested?.Invoke());
        _timerControls = Row(_pauseResume, cancel);
        _playPause = ShellUi.IconButton(Symbol.Play, "Play or pause", "flash.island.media.toggle", () => MediaRequested?.Invoke(0));
        _mediaControls = Row(
            ShellUi.IconButton(Symbol.Previous, "Previous track", "flash.island.media.previous", () => MediaRequested?.Invoke(-1)),
            _playPause,
            ShellUi.IconButton(Symbol.Next, "Next track", "flash.island.media.next", () => MediaRequested?.Invoke(1)));
        _expanded = new Grid { ColumnSpacing = FlashTokens.Space.S, Visibility = Visibility.Collapsed };
        _expanded.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _expanded.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(_detail, 0);
        Grid.SetColumn(_timerControls, 1);
        Grid.SetColumn(_mediaControls, 1);
        _expanded.Children.Add(_detail);
        _expanded.Children.Add(_timerControls);
        _expanded.Children.Add(_mediaControls);

        var body = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        body.Children.Add(_compact);
        body.Children.Add(_expanded);

        // The obsidian glass the dock's pill shares: a specular sheen fading down from the top edge under the
        // content, and a rim that catches the light at the top.
        _sheenLayer = new Border { CornerRadius = new CornerRadius(FlashTokens.Radius.Window), Background = _sheen, IsHitTestVisible = false };
        var layers = new Grid();
        layers.Children.Add(_sheenLayer);
        layers.Children.Add(new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            Child = body,
        });
        _card = new Border
        {
            CornerRadius = new CornerRadius(FlashTokens.Radius.Window),
            Background = ShellUi.BrushOf("FlashHudBgBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = layers,
        };
        AutomationProperties.SetAutomationId(_card, "flash.island");
        Content = _card;
        _card.PointerEntered += (_, _) => HoverStarted?.Invoke();
        _card.PointerExited += (_, _) => HoverEnded?.Invoke();
        _card.Tapped += (_, e) =>
        {
            if (_mark.Visibility == Visibility.Visible && e.OriginalSource is not Button)
            {
                IdleClicked?.Invoke();
            }
        };

        WindowGlue.ApplyAppearance(_card, appearance);
        PaintGlass();
        ShellUi.MakeShellWindow(this);
        ShellUi.RoundCorners(this);
        // The island's own rim catches the light at the top; the system's border would draw a second, flat one.
        ShellUi.HideSystemBorder(this);
        ShellUi.RemoveFrame(this);
        AppWindow.Closing += OnClosing;
        Closed += (_, _) => _closed = true;
    }

    /// <summary>The handle of the island's window.</summary>
    public nint Handle => ShellUi.Handle(this);

    /// <summary>Draws <paramref name="view"/>.</summary>
    public void Render(IslandView view)
    {
        if (_closed)
        {
            return;
        }
        _mark.Visibility = Show(view.Activity == IslandActivity.None);
        _timerIcon.Visibility = Show(view.Activity == IslandActivity.Timer);
        _art.Visibility = Show(view.Activity == IslandActivity.Media);
        _wave.Visibility = Show(view.Activity == IslandActivity.Dictation);
        _equalizer.Visibility = Show(view.Activity == IslandActivity.Media);
        SetEqualizer(view.Activity == IslandActivity.Media && !view.IsPaused);
        _primary.Text = view.Primary;
        _secondary.Text = view.Secondary;
        _secondary.Visibility = Show(view.Secondary.Length > 0);
        _expanded.Visibility = Show(view.Expanded);
        _detail.Text = view.Detail;
        _timerControls.Visibility = Show(view.Expanded && view.Activity == IslandActivity.Timer);
        _mediaControls.Visibility = Show(view.Expanded && view.Activity == IslandActivity.Media);
        ((SymbolIcon)_pauseResume.Content).Symbol = view.IsPaused ? Symbol.Play : Symbol.Pause;
        ((SymbolIcon)_playPause.Content).Symbol = view.IsPaused ? Symbol.Play : Symbol.Pause;
        AutomationProperties.SetName(_card, view.Activity == IslandActivity.None ? "Flash Island" : $"Flash Island, {view.Activity}");
    }

    /// <summary>Moves the dictation bars to a live level (0 to 1), or a calm breathing while transcribing.</summary>
    public void SetLevel(double level, bool breathing)
    {
        if (_closed)
        {
            return;
        }
        for (var i = 0; i < _waveBars.Length; i++)
        {
            _waveBars[i].Height = DictationPill.BarHeight(level, i, _waveBars.Length, breathing);
        }
    }

    /// <summary>Shows the cover, or the plain tile when there is none.</summary>
    public void ShowArt(ImageSource? art) =>
        _art.Background = art is not null ? new ImageBrush { ImageSource = art, Stretch = Stretch.UniformToFill } : ShellUi.BrushOf("FlashBgElevatedBrush");

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_closed)
        {
            WindowGlue.ApplyAppearance(_card, appearance);
            PaintGlass();
        }
    }

    /// <summary>Hides the island and stops its motion.</summary>
    public void HideIsland()
    {
        SetEqualizer(false);
        if (!_closed)
        {
            AppWindow.Hide();
        }
    }

    /// <summary>Closes the island for good (the app quits or the switch went off).</summary>
    public void ForceClose()
    {
        _forceClose = true;
        SetEqualizer(false);
        if (!_closed)
        {
            Close();
        }
    }

    private static Visibility Show(bool on) => on ? Visibility.Visible : Visibility.Collapsed;

    private static StackPanel Row(params UIElement[] items)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        foreach (var item in items)
        {
            row.Children.Add(item);
        }
        return row;
    }

    private static StackPanel Bars(Border[] bars, string automationId, string brushKey)
    {
        var panel = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Dictation.BarGap,
            Height = FlashTokens.Dictation.BarMaxHeight,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(panel, automationId);
        for (var i = 0; i < bars.Length; i++)
        {
            bars[i] = new Border
            {
                Width = FlashTokens.Dictation.BarWidth,
                Height = FlashTokens.Dictation.BarMinHeight,
                CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
                Background = ShellUi.BrushOf(brushKey),
                VerticalAlignment = VerticalAlignment.Center,
            };
            panel.Children.Add(bars[i]);
        }
        return panel;
    }

    // The equalizer moves on the compositor (a render transform animation), so a playing track costs no managed tick.
    private void PrepareEqualizer(Border[] bars)
    {
        for (var i = 0; i < bars.Length; i++)
        {
            var bar = bars[i];
            bar.Height = FlashTokens.Dictation.BarMaxHeight;
            var scale = new ScaleTransform();
            bar.RenderTransform = scale;
            bar.RenderTransformOrigin = new Windows.Foundation.Point(0.5, 0.5);
            var swing = new DoubleAnimation
            {
                From = FlashTokens.Dictation.BarMinHeight / FlashTokens.Dictation.BarMaxHeight,
                To = 1.0,
                Duration = new Duration(EqualizerPeriod(i)),
                AutoReverse = true,
                RepeatBehavior = RepeatBehavior.Forever,
                EnableDependentAnimation = false,
            };
            Storyboard.SetTarget(swing, scale);
            Storyboard.SetTargetProperty(swing, nameof(ScaleTransform.ScaleY));
            _equalizerMotion.Children.Add(swing);
        }
    }

    // Each bar swings at its own pace, so the bars never move in step.
    private static TimeSpan EqualizerPeriod(int index) => TimeSpan.FromMilliseconds(IslandMotion.EqualizerBaseMs + (index * IslandMotion.EqualizerStepMs));

    private void SetEqualizer(bool on)
    {
        if (on == _equalizerRunning)
        {
            return;
        }
        _equalizerRunning = on;
        if (on)
        {
            _equalizerMotion.Begin();
        }
        else
        {
            _equalizerMotion.Stop();
        }
    }

    // The sheen is the highlight colour at the dock's specular strength fading to clear as on the pill; the rim runs
    // from the border colour lifted toward the highlight at the top to the plain border. High contrast draws neither,
    // so the system colours alone frame the island.
    private void PaintGlass()
    {
        var contrast = DockPaint.HighContrast();
        _sheenLayer.Visibility = contrast ? Visibility.Collapsed : Visibility.Visible;
        if (contrast)
        {
            _card.BorderBrush = ShellUi.BrushOf("FlashHudBorderBrush");
            return;
        }
        var dark = Flash.Kit.Look.ActiveTheme.Current.IsDark;
        var highlight = TokenColor.For(FlashTokens.Color.Chrome.Highlight, dark);
        var peak = highlight;
        peak.A = (byte)Math.Round(byte.MaxValue * FlashTokens.Dock.SpecularOpacity);
        var clear = peak;
        clear.A = 0;
        SetStops(_sheen, peak, clear);
        var border = TokenColor.For(FlashTokens.Color.Hud.Border, dark);
        SetStops(_rim, Lift(border, highlight, FlashTokens.Dock.SpecularOpacity), border);
        _card.BorderBrush = _rim;
    }

    private static void SetStops(LinearGradientBrush brush, Windows.UI.Color top, Windows.UI.Color bottom)
    {
        if (brush.GradientStops.Count == 0)
        {
            brush.GradientStops.Add(new GradientStop { Offset = 0 });
            brush.GradientStops.Add(new GradientStop { Offset = FlashTokens.Dock.SpecularReach });
        }
        brush.GradientStops[0].Color = top;
        brush.GradientStops[1].Color = bottom;
    }

    private static Windows.UI.Color Lift(Windows.UI.Color from, Windows.UI.Color to, double share)
    {
        var lifted = from;
        lifted.R = (byte)Math.Round(from.R + ((to.R - from.R) * share));
        lifted.G = (byte)Math.Round(from.G + ((to.G - from.G) * share));
        lifted.B = (byte)Math.Round(from.B + ((to.B - from.B) * share));
        return lifted;
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
        }
    }
}

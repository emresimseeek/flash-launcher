using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>Horizontal draggable always-on-top Space Black Matte World Clock &amp; Timezone Scrubber Strip HUD.</summary>
internal sealed partial class WorldClockHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _syncing;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the meeting time scrubber slider moves.</summary>
    public event Action<int>? ScrubOffsetChanged;

    /// <summary>Raised when the user clicks Now to reset the scrubber.</summary>
    public event Action? ResetScrubRequested;

    /// <summary>Raised when the user toggles 12h/24h format.</summary>
    public event Action? Toggle24HourRequested;

    /// <summary>Raised when the user cycles team timezone presets.</summary>
    public event Action? CyclePresetRequested;

    /// <summary>Raised when the user clicks Copy Times.</summary>
    public event Action? CopyTimesRequested;

    /// <summary>Raised when the user clicks Hide or presses Escape.</summary>
    public event Action? HideRequested;

    public WorldClockHudWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(HeaderBar);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        HeaderBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        CitiesGrid.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        CitiesGrid.ColumnSpacing = FlashTokens.Space.S;
        ScrubBar.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        ScrubBar.ColumnSpacing = FlashTokens.Space.S;
        ScrubOffsetText.Width = FlashTokens.Space.Xl * 2;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new WorldClockBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = WorldClockModel.TopCenterBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        FormatButton.Click += (_, _) => Toggle24HourRequested?.Invoke();
        PresetButton.Click += (_, _) => CyclePresetRequested?.Invoke();
        CopyButton.Click += (_, _) => CopyTimesRequested?.Invoke();
        HideButton.Click += (_, _) => HideRequested?.Invoke();
        NowButton.Click += (_, _) => ResetScrubRequested?.Invoke();
        ScrubSlider.ValueChanged += (_, e) =>
        {
            if (!_syncing)
            {
                ScrubOffsetChanged?.Invoke((int)Math.Round(e.NewValue));
            }
        };

        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Renders the evaluated city cards, overlap badge, and scrubber state.</summary>
    public void Render(WorldClockModel model, WorldClockSnapshot snapshot)
    {
        if (_disposed)
        {
            return;
        }
        _syncing = true;
        try
        {
            PresetBadgeText.Text = WorldClockModel.PresetLabel(snapshot.Preset);
            OverlapBadgeText.Text = snapshot.AllInWorkingHours ? "\u25CF All in Working Hours" : "";
            FormatButton.Content = snapshot.Use24Hour ? "24h" : "12h";
            ScrubOffsetText.Text = model.FormatScrubBadge();
            ScrubSlider.Value = snapshot.ScrubOffsetMinutes;

            CitiesGrid.Children.Clear();
            CitiesGrid.ColumnDefinitions.Clear();

            var cardBg = ResolveBrush("FlashBgCardBrush");
            var primaryBrush = ResolveBrush("FlashTextPrimaryBrush");
            var secondaryBrush = ResolveBrush("FlashTextSecondaryBrush");
            var accentBrush = ResolveBrush("FlashAccentTextBrush");

            for (var i = 0; i < snapshot.Cities.Count; i++)
            {
                CitiesGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
                var city = snapshot.Cities[i];

                var stack = new StackPanel { Spacing = FlashTokens.Space.Xs };

                var topLine = new TextBlock
                {
                    Text = city.DayDeltaBadge.Length > 0
                        ? $"{(city.IsWorkingHours ? "\u25CF " : "\u25CB ")}{city.Code}  {city.DayDeltaBadge}"
                        : $"{(city.IsWorkingHours ? "\u25CF " : "\u25CB ")}{city.Code}",
                    Foreground = city.IsWorkingHours ? accentBrush : secondaryBrush,
                };
                var timeLine = new TextBlock
                {
                    Text = city.FormattedTime,
                    Foreground = primaryBrush,
                };
                Typography.SetNumeralAlignment(timeLine, FontNumeralAlignment.Tabular);
                var subLine = new TextBlock
                {
                    Text = $"{city.Name} \u00B7 {city.UtcOffsetLabel}",
                    Foreground = secondaryBrush,
                    TextTrimming = TextTrimming.CharacterEllipsis,
                };

                stack.Children.Add(topLine);
                stack.Children.Add(timeLine);
                stack.Children.Add(subLine);

                var card = new Border
                {
                    Background = cardBg,
                    Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
                    CornerRadius = new CornerRadius(FlashTokens.Space.Xs),
                    Child = stack,
                };
                Grid.SetColumn(card, i);
                CitiesGrid.Children.Add(card);
            }
        }
        finally
        {
            _syncing = false;
        }
    }

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    /// <summary>Permanently closes the strip window during application shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private Brush? ResolveBrush(string key) =>
        Root.Resources.TryGetValue(key, out var local) && local is Brush lb
            ? lb
            : Application.Current.Resources.TryGetValue(key, out var app) && app is Brush ab
                ? ab
                : null;

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            HideRequested?.Invoke();
        }
    }

    private void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
            HideRequested?.Invoke();
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args) => _disposed = true;
}

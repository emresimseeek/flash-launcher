using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.Windows.Storage.Pickers;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>Space Black Matte WinUI 3 HUD for Automatic Solar/Scheduled Day-Night Theme &amp; Wallpaper Switcher.</summary>
internal sealed partial class AutoThemeHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _syncing;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user selects Solar, Fixed, or Off mode.</summary>
    public event Action<AutoThemeScheduleMode>? ModeSelected;

    /// <summary>Raised when the user selects one of the 8 built-in solar cities.</summary>
    public event Action<string>? CitySelected;

    /// <summary>Raised when the user selects or clears a Light or Dark wallpaper file.</summary>
    public event Action<AutoThemeAppearance, string?>? WallpaperSelected;

    /// <summary>Raised when the user clicks Apply Light Now or Apply Dark Now.</summary>
    public event Action<AutoThemeAppearance>? ApplyNowRequested;

    /// <summary>Raised when the user clicks Hide or presses Escape.</summary>
    public event Action? HideRequested;

    public AutoThemeHudWindow(string? appearance)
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
        SolarSummaryPanel.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        SolarSummaryPanel.Spacing = FlashTokens.Space.Xs;
        ModeBar.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        ModeBar.Spacing = FlashTokens.Space.Xs;
        CityRow.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        CityRow.ColumnSpacing = FlashTokens.Space.S;
        WallpaperPanel.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        WallpaperPanel.Spacing = FlashTokens.Space.Xs;
        LightWallRow.ColumnSpacing = FlashTokens.Space.Xs;
        DarkWallRow.ColumnSpacing = FlashTokens.Space.Xs;
        ApplyBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.S);
        ApplyBar.Spacing = FlashTokens.Space.Xs;

        foreach (var city in SolarCalculator.Cities)
        {
            CityPicker.Items.Add(city.Name);
        }

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new AutoThemeBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = AutoThemeModel.TopRightBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        HideButton.Click += (_, _) => HideRequested?.Invoke();
        SolarModeButton.Click += (_, _) => ModeSelected?.Invoke(AutoThemeScheduleMode.Solar);
        FixedModeButton.Click += (_, _) => ModeSelected?.Invoke(AutoThemeScheduleMode.Fixed);
        OffModeButton.Click += (_, _) => ModeSelected?.Invoke(AutoThemeScheduleMode.Manual);
        CityPicker.SelectionChanged += (_, _) =>
        {
            if (!_syncing && CityPicker.SelectedIndex is >= 0 and var idx && idx < SolarCalculator.Cities.Count)
            {
                CitySelected?.Invoke(SolarCalculator.Cities[idx].Id);
            }
        };
        PickLightWallButton.Click += (_, _) => _ = PickWallpaperAsync(AutoThemeAppearance.Light);
        ClearLightWallButton.Click += (_, _) => WallpaperSelected?.Invoke(AutoThemeAppearance.Light, null);
        PickDarkWallButton.Click += (_, _) => _ = PickWallpaperAsync(AutoThemeAppearance.Dark);
        ClearDarkWallButton.Click += (_, _) => WallpaperSelected?.Invoke(AutoThemeAppearance.Dark, null);
        ApplyLightButton.Click += (_, _) => ApplyNowRequested?.Invoke(AutoThemeAppearance.Light);
        ApplyDarkButton.Click += (_, _) => ApplyNowRequested?.Invoke(AutoThemeAppearance.Dark);

        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Renders current day/night status, NOAA sun times, city, and wallpaper indicators.</summary>
    public void Render(AutoThemeModel model, DateTimeOffset utcNow)
    {
        if (_disposed)
        {
            return;
        }
        _syncing = true;
        try
        {
            StatusBadgeText.Text = model.FormatSummary(utcNow);
            var sun = model.TodaySunTimes(utcNow);
            SunTimesText.Text = $"{model.City.Name} \u00B7 Sunrise {AutoThemeModel.FormatClock(sun.Sunrise)} \u00B7 Sunset {AutoThemeModel.FormatClock(sun.Sunset)}";

            if (model.Config.Enabled && model.NextTransition(utcNow) is { } next)
            {
                NextTransitionText.Text = $"Next: {next.Target} at {AutoThemeModel.FormatClock(next.At)}";
            }
            else
            {
                NextTransitionText.Text = "Schedule Off (0 timers active)";
            }

            var cityIdx = 0;
            for (var i = 0; i < SolarCalculator.Cities.Count; i++)
            {
                if (string.Equals(SolarCalculator.Cities[i].Id, model.Config.CityId, StringComparison.OrdinalIgnoreCase))
                {
                    cityIdx = i;
                    break;
                }
            }
            CityPicker.SelectedIndex = cityIdx;

            LightWallStatus.Text = string.IsNullOrWhiteSpace(model.Config.LightWallpaperPath)
                ? "Light Wallpaper: None"
                : $"Light Wallpaper: {Path.GetFileName(model.Config.LightWallpaperPath)}";
            DarkWallStatus.Text = string.IsNullOrWhiteSpace(model.Config.DarkWallpaperPath)
                ? "Dark Wallpaper: None"
                : $"Dark Wallpaper: {Path.GetFileName(model.Config.DarkWallpaperPath)}";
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

    /// <summary>Permanently closes the HUD window during application shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private async Task PickWallpaperAsync(AutoThemeAppearance target)
    {
        if (_disposed)
        {
            return;
        }
        try
        {
            var picker = new FileOpenPicker(AppWindow.Id);
            picker.FileTypeFilter.Add(".png");
            picker.FileTypeFilter.Add(".jpg");
            picker.FileTypeFilter.Add(".jpeg");
            picker.FileTypeFilter.Add(".bmp");
            picker.FileTypeFilter.Add(".webp");
            var result = await picker.PickSingleFileAsync();
            if (!_disposed && result is not null && !string.IsNullOrWhiteSpace(result.Path))
            {
                WallpaperSelected?.Invoke(target, result.Path);
            }
        }
        catch
        {
            // Picker cancelled or unavailable; never log file paths.
        }
    }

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

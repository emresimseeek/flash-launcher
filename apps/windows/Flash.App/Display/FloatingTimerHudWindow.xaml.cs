using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>Compact draggable always-on-top Space Black Matte floating timer and stopwatch pill HUD.</summary>
internal sealed partial class FloatingTimerHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private double _lastProgress;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user clicks Start/Pause or presses Space.</summary>
    public event Action? PlayPauseRequested;

    /// <summary>Raised when the user requests extending the countdown by seconds.</summary>
    public event Action<int>? ExtendRequested;

    /// <summary>Raised when the user clicks Reset.</summary>
    public event Action? ResetRequested;

    /// <summary>Raised when the user clicks Mode/Lap.</summary>
    public event Action? AuxRequested;

    /// <summary>Raised when the user clicks Hide or presses Escape.</summary>
    public event Action? HideRequested;

    public FloatingTimerHudWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBarArea);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        TitleBarArea.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        TitleBarArea.ColumnSpacing = FlashTokens.Space.Xs;
        ProgressTrack.Height = FlashTokens.Space.Xs;
        ProgressFill.Height = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new FloatingTimerBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = FloatingTimerModel.TopRightBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        PlayPauseButton.Click += (_, _) => PlayPauseRequested?.Invoke();
        Plus1Button.Click += (_, _) => ExtendRequested?.Invoke(60);
        Plus5Button.Click += (_, _) => ExtendRequested?.Invoke(300);
        ResetButton.Click += (_, _) => ResetRequested?.Invoke();
        AuxButton.Click += (_, _) => AuxRequested?.Invoke();
        HideButton.Click += (_, _) => HideRequested?.Invoke();
        ProgressTrack.SizeChanged += (_, _) => UpdateProgressWidth();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Updates the pill readout, controls, and progress bar.</summary>
    public void Render(FloatingTimerModel model)
    {
        if (_disposed)
        {
            return;
        }
        ClockText.Text = model.FormatReadout();
        LabelText.Text = model.Mode == FloatingTimerMode.Countdown
            ? (model.State == FloatingTimerState.Completed ? "Done" : model.Label)
            : (model.Laps.Count > 0 ? $"{model.Laps.Count} laps" : "Stopwatch");
        PlayPauseButton.Content = model.State == FloatingTimerState.Running ? "Pause" : "Start";

        var isCountdown = model.Mode == FloatingTimerMode.Countdown;
        Plus1Button.Visibility = isCountdown ? Visibility.Visible : Visibility.Collapsed;
        Plus5Button.Visibility = isCountdown ? Visibility.Visible : Visibility.Collapsed;
        AuxButton.Content = isCountdown ? "Mode" : (model.State == FloatingTimerState.Running ? "Lap" : "Mode");

        _lastProgress = model.Progress01;
        UpdateProgressWidth();
    }

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    /// <summary>Permanently closes the pill window during app shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private void UpdateProgressWidth()
    {
        var trackWidth = ProgressTrack.ActualWidth;
        if (trackWidth > 0)
        {
            ProgressFill.Width = Math.Clamp(trackWidth * _lastProgress, 0.0, trackWidth);
        }
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            HideRequested?.Invoke();
        }
        else if (e.Key == VirtualKey.Space)
        {
            e.Handled = true;
            PlayPauseRequested?.Invoke();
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

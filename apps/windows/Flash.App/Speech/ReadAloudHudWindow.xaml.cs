using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Speech;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Speech;

/// <summary>Compact draggable always-on-top Space Black Matte control pill for active Read Aloud playback.</summary>
internal sealed partial class ReadAloudHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user requests cycling the speaking rate.</summary>
    public event Action? RateCycleRequested;

    /// <summary>Raised when the user toggles pause/resume.</summary>
    public event Action? PauseToggleRequested;

    /// <summary>Raised when the user stops playback or presses Escape.</summary>
    public event Action? StopRequested;

    public ReadAloudHudWindow(string? appearance)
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

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new ReadAloudBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = ReadAloudModel.TopCenterBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        RateButton.Click += (_, _) => RateCycleRequested?.Invoke();
        PauseButton.Click += (_, _) => PauseToggleRequested?.Invoke();
        StopButton.Click += (_, _) => StopRequested?.Invoke();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Updates the pill status text, rate label, and pause/resume button.</summary>
    public void Render(string statusText, string rateLabel, bool isPaused)
    {
        if (_disposed)
        {
            return;
        }
        StatusText.Text = statusText;
        RateButton.Content = rateLabel;
        PauseButton.Content = isPaused ? "Resume" : "Pause";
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

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            StopRequested?.Invoke();
        }
        else if (e.Key == VirtualKey.Space)
        {
            e.Handled = true;
            PauseToggleRequested?.Invoke();
        }
    }

    private void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
            StopRequested?.Invoke();
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args) => _disposed = true;
}

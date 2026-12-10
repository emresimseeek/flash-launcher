using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>Top-center webcam-aligned, draggable, always-on-top Space Black Matte Teleprompter HUD.</summary>
internal sealed partial class TeleprompterHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private double _lastProgress;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user clicks Play/Pause or presses Space.</summary>
    public event Action? PlayPauseRequested;

    /// <summary>Raised when the user adjusts scroll speed by a delta in px/s.</summary>
    public event Action<double>? SpeedDeltaRequested;

    /// <summary>Raised when the user adjusts font size by a delta.</summary>
    public event Action<double>? FontSizeDeltaRequested;

    /// <summary>Raised when the user clicks Reset.</summary>
    public event Action? ResetRequested;

    /// <summary>Raised when the user clicks Paste Script.</summary>
    public event Action? PasteScriptRequested;

    /// <summary>Raised when the user clicks Hide or presses Escape.</summary>
    public event Action? HideRequested;

    /// <summary>Raised when measured script content or viewport height changes.</summary>
    public event Action<double, double>? LayoutMeasured;

    public TeleprompterHudWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(HeaderBar);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = true;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        HeaderBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        HeaderBar.ColumnSpacing = FlashTokens.Space.Xs;
        ScriptTextBlock.Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.L, FlashTokens.Space.M, FlashTokens.Space.L);
        FocusGuideLine.Height = FlashTokens.Space.Xs;
        FocusGuideLine.Margin = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xl, FlashTokens.Space.M, 0);
        ProgressTrack.Height = FlashTokens.Space.Xs;
        ProgressFill.Height = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new TeleprompterBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = TeleprompterModel.ComputeTopCenterBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        PlayPauseButton.Click += (_, _) => PlayPauseRequested?.Invoke();
        SlowerButton.Click += (_, _) => SpeedDeltaRequested?.Invoke(-TeleprompterMetrics.SpeedStepPxPerSec);
        FasterButton.Click += (_, _) => SpeedDeltaRequested?.Invoke(TeleprompterMetrics.SpeedStepPxPerSec);
        FontSmallerButton.Click += (_, _) => FontSizeDeltaRequested?.Invoke(-TeleprompterMetrics.FontSizeStep);
        FontLargerButton.Click += (_, _) => FontSizeDeltaRequested?.Invoke(TeleprompterMetrics.FontSizeStep);
        ResetButton.Click += (_, _) => ResetRequested?.Invoke();
        PasteButton.Click += (_, _) => PasteScriptRequested?.Invoke();
        HideButton.Click += (_, _) => HideRequested?.Invoke();

        ScriptTextBlock.SizeChanged += (_, _) => ReportLayout();
        ScriptScroller.SizeChanged += (_, _) => ReportLayout();
        ProgressTrack.SizeChanged += (_, _) => UpdateProgressWidth();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Updates script text, font size, scroll offset, controls, and progress bar.</summary>
    public void Render(TeleprompterModel model)
    {
        if (_disposed)
        {
            return;
        }
        if (!string.Equals(ScriptTextBlock.Text, model.ScriptText, StringComparison.Ordinal))
        {
            ScriptTextBlock.Text = model.ScriptText;
        }
        if (Math.Abs(ScriptTextBlock.FontSize - model.FontSize) > 0.01)
        {
            ScriptTextBlock.FontSize = model.FontSize;
        }
        PlayPauseButton.Content = model.IsPlaying ? "Pause" : "Play";
        MetaText.Text = $"{TeleprompterModel.FormatRemaining(model.EstimatedRemainingSeconds)} \u00B7 {(int)Math.Round(model.SpeedPxPerSec)} px/s";

        _ = ScriptScroller.ChangeView(null, model.ScrollOffsetPx, null, disableAnimation: true);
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

    /// <summary>Permanently closes the HUD window during application shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private void ReportLayout()
    {
        if (!_disposed)
        {
            LayoutMeasured?.Invoke(ScriptTextBlock.ActualHeight, ScriptScroller.ViewportHeight);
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

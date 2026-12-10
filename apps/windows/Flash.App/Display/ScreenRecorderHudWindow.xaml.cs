using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;
using WinRT.Interop;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for the Quick Animated GIF Screen Recorder.
/// </summary>
public sealed partial class ScreenRecorderHudWindow : Window
{
    private readonly Action<ScreenRecorderRegion> _onSetRegion;
    private readonly Action<int> _onSetFps;
    private readonly Action<int> _onSetDuration;
    private readonly Action _onToggleCountdown;
    private readonly Action _onToggleRecording;
    private readonly Action _onRevealGif;
    private readonly Action _onCopyPath;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the GIF Screen Recorder HUD window.</summary>
    public ScreenRecorderHudWindow(
        Action<ScreenRecorderRegion> onSetRegion,
        Action<int> onSetFps,
        Action<int> onSetDuration,
        Action onToggleCountdown,
        Action onToggleRecording,
        Action onRevealGif,
        Action onCopyPath,
        Action onHide)
    {
        _onSetRegion = onSetRegion;
        _onSetFps = onSetFps;
        _onSetDuration = onSetDuration;
        _onToggleCountdown = onToggleCountdown;
        _onToggleRecording = onToggleRecording;
        _onRevealGif = onRevealGif;
        _onCopyPath = onCopyPath;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Native HWND of this HUD window so ActiveWindow capture excludes it.</summary>
    public nint Hwnd => WindowNative.GetWindowHandle(this);

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="ScreenRecorderModel"/> state to the HUD.</summary>
    public void Render(ScreenRecorderModel model)
    {
        HeaderStatusText.Text = model.FormatSummary();

        var busy = model.State is ScreenRecorderState.Countdown
            or ScreenRecorderState.Recording
            or ScreenRecorderState.Encoding;

        RegionActiveButton.IsEnabled = !busy;
        RegionPrimaryButton.IsEnabled = !busy;
        Region960Button.IsEnabled = !busy;
        Region640Button.IsEnabled = !busy;
        Fps5Button.IsEnabled = !busy;
        Fps10Button.IsEnabled = !busy;
        Fps15Button.IsEnabled = !busy;
        Dur15Button.IsEnabled = !busy;
        Dur30Button.IsEnabled = !busy;
        Dur60Button.IsEnabled = !busy;
        CountdownButton.IsEnabled = !busy;

        CountdownButton.Content = model.UseCountdown ? "3s Countdown: On" : "3s Countdown: Off";

        RecCapsuleText.Text = model.State switch
        {
            ScreenRecorderState.Countdown => string.Format(CultureInfo.InvariantCulture, "Starting in {0}...", model.CountdownRemaining),
            ScreenRecorderState.Recording => string.Format(
                CultureInfo.InvariantCulture,
                "REC {0:00}:{1:00} - {2}/{3} frames",
                model.ElapsedSeconds / 60,
                model.ElapsedSeconds % 60,
                model.CapturedFrameCount,
                ScreenRecorderMetrics.MaxFrames),
            ScreenRecorderState.Encoding => "Encoding GIF89a...",
            _ => string.Format(
                CultureInfo.InvariantCulture,
                "Ready - {0} fps - Max {1}s",
                model.Fps,
                model.MaxDurationSeconds),
        };

        RecordButton.Content = model.State switch
        {
            ScreenRecorderState.Countdown => "Cancel Countdown",
            ScreenRecorderState.Recording => "Stop & Save GIF",
            ScreenRecorderState.Encoding => "Encoding...",
            _ => "Start Recording",
        };
        RecordButton.IsEnabled = model.State != ScreenRecorderState.Encoding;

        var hasSaved = !busy && !string.IsNullOrWhiteSpace(model.LastSavedPath);
        RevealButton.IsEnabled = hasSaved;
        CopyPathButton.IsEnabled = hasSaved;
        FeedbackText.Text = model.StatusMessage ?? string.Empty;

        UpdateOptionVisuals(model);
    }

    /// <summary>Closes the window unconditionally during controller disposal.</summary>
    public void ForceClose()
    {
        _allowClose = true;
        Close();
    }

    private void ConfigureWindowChrome()
    {
        var appWindow = AppWindow;
        if (appWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsResizable = false;
            presenter.IsMinimizable = false;
            presenter.IsMaximizable = false;
            presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false);
        }

        appWindow.IsShownInSwitchers = false;
        appWindow.Resize(new SizeInt32(ScreenRecorderMetrics.WindowWidth, ScreenRecorderMetrics.WindowHeight));
        PositionBottomRight(appWindow);
        ExcludeFromCapture();

        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onHide();
            }
        };
    }

    private unsafe void ExcludeFromCapture()
    {
        var hwnd = Hwnd;
        if (hwnd != nint.Zero)
        {
            _ = PInvoke.SetWindowDisplayAffinity(
                new HWND((void*)hwnd),
                WINDOW_DISPLAY_AFFINITY.WDA_EXCLUDEFROMCAPTURE);
        }
    }

    private static void PositionBottomRight(AppWindow appWindow)
    {
        var display = DisplayArea.GetFromWindowId(appWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var margin = (int)FlashTokens.Space.L;
        var x = work.X + Math.Max(0, work.Width - ScreenRecorderMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - ScreenRecorderMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.S;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        RecCapsule.Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S);
        RecCapsule.CornerRadius = new CornerRadius(FlashTokens.Radius.Row);
        RegionSection.Spacing = FlashTokens.Space.Xs;
        RegionBar.Spacing = FlashTokens.Space.Xs;
        FpsSection.Spacing = FlashTokens.Space.Xs;
        FpsBar.Spacing = FlashTokens.Space.Xs;
        OptionsBar.Spacing = FlashTokens.Space.S;
        ActionBar.Spacing = FlashTokens.Space.S;
    }

    private void WireControls()
    {
        HideButton.Click += (_, _) => _onHide();
        RegionActiveButton.Click += (_, _) => _onSetRegion(ScreenRecorderRegion.ActiveWindow);
        RegionPrimaryButton.Click += (_, _) => _onSetRegion(ScreenRecorderRegion.PrimaryScreen);
        Region960Button.Click += (_, _) => _onSetRegion(ScreenRecorderRegion.Center960x540);
        Region640Button.Click += (_, _) => _onSetRegion(ScreenRecorderRegion.Center640x480);
        Fps5Button.Click += (_, _) => _onSetFps(5);
        Fps10Button.Click += (_, _) => _onSetFps(10);
        Fps15Button.Click += (_, _) => _onSetFps(15);
        Dur15Button.Click += (_, _) => _onSetDuration(15);
        Dur30Button.Click += (_, _) => _onSetDuration(30);
        Dur60Button.Click += (_, _) => _onSetDuration(60);
        CountdownButton.Click += (_, _) => _onToggleCountdown();
        RecordButton.Click += (_, _) => _onToggleRecording();
        RevealButton.Click += (_, _) => _onRevealGif();
        CopyPathButton.Click += (_, _) => _onCopyPath();
        Root.KeyDown += OnRootKeyDown;
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _onHide();
        }
    }

    private void UpdateOptionVisuals(ScreenRecorderModel model)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        RegionActiveButton.Foreground = model.Region == ScreenRecorderRegion.ActiveWindow ? accent : secondary;
        RegionPrimaryButton.Foreground = model.Region == ScreenRecorderRegion.PrimaryScreen ? accent : secondary;
        Region960Button.Foreground = model.Region == ScreenRecorderRegion.Center960x540 ? accent : secondary;
        Region640Button.Foreground = model.Region == ScreenRecorderRegion.Center640x480 ? accent : secondary;
        Fps5Button.Foreground = model.Fps == 5 ? accent : secondary;
        Fps10Button.Foreground = model.Fps == 10 ? accent : secondary;
        Fps15Button.Foreground = model.Fps == 15 ? accent : secondary;
        Dur15Button.Foreground = model.MaxDurationSeconds == 15 ? accent : secondary;
        Dur30Button.Foreground = model.MaxDurationSeconds == 30 ? accent : secondary;
        Dur60Button.Foreground = model.MaxDurationSeconds == 60 ? accent : secondary;
        CountdownButton.Foreground = model.UseCountdown ? accent : secondary;
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}

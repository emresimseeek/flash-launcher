using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.SystemMonitor;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.SystemMonitor;

/// <summary>Compact draggable always-on-top Space Black Matte Mini System Monitor pill window.</summary>
internal sealed partial class TrayMonitorWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user clicks Mode to cycle display formats.</summary>
    public event Action? ModeCycleRequested;

    /// <summary>Raised when the user hides/stops the monitor pill.</summary>
    public event Action? HideRequested;

    public TrayMonitorWindow(string? appearance)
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
        var work = new TrayMonitorBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = TrayMonitorModel.TopRightBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        ModeButton.Click += (_, _) => ModeCycleRequested?.Invoke();
        CloseButton.Click += (_, _) => HideRequested?.Invoke();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Updates the displayed metrics readout.</summary>
    public void Render(string text, bool isHighLoad)
    {
        if (_disposed)
        {
            return;
        }
        MetricsText.Text = isHighLoad ? $"! {text}" : text;
    }

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    /// <summary>Permanently closes the window during app shutdown.</summary>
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

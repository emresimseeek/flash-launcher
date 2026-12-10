using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Audio;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Audio;

/// <summary>Compact draggable always-on-top Space Black Matte LED pill showing microphone mute state.</summary>
internal sealed partial class MicMuteIndicatorWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user clicks the status pill to toggle mute immediately.</summary>
    public event Action? ToggleRequested;

    /// <summary>Raised when the user hides the indicator pill.</summary>
    public event Action? HideRequested;

    public MicMuteIndicatorWindow(string? appearance)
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

        TitleBarArea.Padding = new Thickness(FlashTokens.Space.Xs);
        TitleBarArea.ColumnSpacing = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new MicMuteBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = MicMuteModel.TopCenterBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        StatusButton.Click += (_, _) => ToggleRequested?.Invoke();
        CloseButton.Click += (_, _) => HideRequested?.Invoke();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Updates the LED pill text.</summary>
    public void Render(string label)
    {
        if (!_disposed)
        {
            StatusButton.Content = label;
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

    /// <summary>Permanently closes the window on app shutdown.</summary>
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

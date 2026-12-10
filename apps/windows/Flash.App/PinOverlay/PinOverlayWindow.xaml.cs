using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.PinOverlay;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.PinOverlay;

/// <summary>Always-on-top, resizable floating image overlay window.</summary>
internal sealed partial class PinOverlayWindow : Window
{
    private const VirtualKey OemPlusKey = (VirtualKey)187;
    private const VirtualKey OemMinusKey = (VirtualKey)189;

    private readonly OverlappedPresenter _presenter;
    private bool _disposed;

    /// <summary>Identifier matching the item in <see cref="PinOverlayModel"/>.</summary>
    public Guid OverlayId { get; }

    /// <summary>Path to the displayed image file.</summary>
    public string ImagePath { get; }

    /// <summary>Raised when the user requests a zoom delta.</summary>
    public event Action<Guid, double>? ZoomRequested;

    /// <summary>Raised when the user requests resetting zoom to 100%.</summary>
    public event Action<Guid>? ResetZoomRequested;

    /// <summary>Raised when the user requests an opacity delta.</summary>
    public event Action<Guid, double>? OpacityRequested;

    /// <summary>Raised when the user requests copying the pinned image.</summary>
    public event Action<Guid, string>? CopyRequested;

    /// <summary>Raised once when the window closes.</summary>
    public event Action<Guid>? Gone;

    public PinOverlayWindow(PinOverlayItem item, int slotIndex, string? appearance)
    {
        OverlayId = item.Id;
        ImagePath = item.ImagePath;
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBarArea);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = true;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        TitleBarArea.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        ControlsRow.Spacing = FlashTokens.Space.Xs;
        ImageHost.Padding = new Thickness(FlashTokens.Space.Xs);

        var (area, scale) = WindowGlue.CursorMonitor();
        _presenter.PreferredMinimumWidth = (int)Math.Round(PinOverlayMetrics.MinEdge * scale);
        _presenter.PreferredMinimumHeight = (int)Math.Round(PinOverlayMetrics.MinEdge * scale);

        var work = new OverlayBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = PinOverlayItem.CascadedBounds(item.ScaledWidth * scale, item.ScaledHeight * scale, slotIndex, work);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        LoadImage(item.ImagePath);
        ApplyState(item, resizeWindow: false);

        ZoomOutButton.Click += (_, _) => ZoomRequested?.Invoke(OverlayId, -PinOverlayMetrics.ScaleStep);
        ZoomInButton.Click += (_, _) => ZoomRequested?.Invoke(OverlayId, PinOverlayMetrics.ScaleStep);
        ResetButton.Click += (_, _) => ResetZoomRequested?.Invoke(OverlayId);
        OpacityDownButton.Click += (_, _) => OpacityRequested?.Invoke(OverlayId, -PinOverlayMetrics.OpacityStep);
        OpacityUpButton.Click += (_, _) => OpacityRequested?.Invoke(OverlayId, PinOverlayMetrics.OpacityStep);
        CopyButton.Click += (_, _) => CopyRequested?.Invoke(OverlayId, ImagePath);
        CloseButton.Click += (_, _) => Close();
        Root.KeyDown += OnRootKeyDown;
        Closed += OnWindowClosed;
    }

    /// <summary>Updates HUD badge, opacity, and optionally resizes the window around its center.</summary>
    public void ApplyState(PinOverlayItem item, bool resizeWindow)
    {
        if (_disposed)
        {
            return;
        }
        BadgeText.Text = item.HudBadgeText;
        ImageHost.Opacity = item.Opacity;
        if (!resizeWindow)
        {
            return;
        }
        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new OverlayBounds(area.X, area.Y, area.Width, area.Height);
        var pos = AppWindow.Position;
        var sz = AppWindow.Size;
        var current = new OverlayBounds(pos.X, pos.Y, sz.Width, sz.Height);
        var resized = PinOverlayItem.ResizedBounds(current, item.ScaledWidth * scale, item.ScaledHeight * scale, work);
        AppWindow.MoveAndResize(new RectInt32(resized.X, resized.Y, resized.Width, resized.Height));
    }

    private void LoadImage(string path)
    {
        if (!File.Exists(path))
        {
            return;
        }
        var bitmap = new BitmapImage
        {
            UriSource = new Uri(path, UriKind.Absolute),
        };
        PinnedImage.Source = bitmap;
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        var ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
            .HasFlag(CoreVirtualKeyStates.Down);

        if (e.Key == VirtualKey.Escape || (ctrl && e.Key == VirtualKey.W))
        {
            e.Handled = true;
            Close();
            return;
        }
        if (ctrl && e.Key == VirtualKey.C)
        {
            e.Handled = true;
            CopyRequested?.Invoke(OverlayId, ImagePath);
            return;
        }
        if (ctrl && (e.Key == VirtualKey.Add || e.Key == OemPlusKey))
        {
            e.Handled = true;
            ZoomRequested?.Invoke(OverlayId, PinOverlayMetrics.ScaleStep);
            return;
        }
        if (ctrl && (e.Key == VirtualKey.Subtract || e.Key == OemMinusKey))
        {
            e.Handled = true;
            ZoomRequested?.Invoke(OverlayId, -PinOverlayMetrics.ScaleStep);
            return;
        }
        if (ctrl && (e.Key == VirtualKey.Number0 || e.Key == VirtualKey.NumberPad0))
        {
            e.Handled = true;
            ResetZoomRequested?.Invoke(OverlayId);
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args)
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        PinnedImage.Source = null;
        Gone?.Invoke(OverlayId);
    }
}

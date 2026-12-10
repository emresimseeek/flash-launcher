using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.Graphics.Imaging;
using Windows.System;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for Quick Camera Mirror Pre-Meeting Preview.
/// </summary>
public sealed partial class CameraMirrorHudWindow : Window
{
    private readonly Action _onToggleMirror;
    private readonly Action _onCycleShape;
    private readonly Action _onCycleSize;
    private readonly Action _onToggleRingLight;
    private readonly Action _onOpenPrivacy;
    private readonly Action _onClose;
    private readonly SoftwareBitmapSource _bitmapSource = new();
    private bool _allowClose;
    private bool _updatingFrame;

    /// <summary>Creates the Camera Mirror HUD window.</summary>
    public CameraMirrorHudWindow(
        Action onToggleMirror,
        Action onCycleShape,
        Action onCycleSize,
        Action onToggleRingLight,
        Action onOpenPrivacy,
        Action onClose)
    {
        _onToggleMirror = onToggleMirror;
        _onCycleShape = onCycleShape;
        _onCycleSize = onCycleSize;
        _onToggleRingLight = onToggleRingLight;
        _onOpenPrivacy = onOpenPrivacy;
        _onClose = onClose;

        InitializeComponent();
        PreviewImage.Source = _bitmapSource;
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the latest <see cref="CameraMirrorModel"/> state to the HUD.</summary>
    public void Render(CameraMirrorModel model)
    {
        var (w, h) = CameraMirrorMetrics.PreviewDimensionsFor(model.Size);
        var windowW = w + ((int)FlashTokens.Space.L * 2);
        var windowH = h + CameraMirrorMetrics.ControlsChromeHeight;
        AppWindow.Resize(new SizeInt32(windowW, windowH));

        MirrorTransform.ScaleX = model.IsMirrored ? -1 : 1;

        var cornerRadius = model.Shape == CameraMirrorShape.Circle
            ? Math.Min(w, h) / 2.0
            : FlashTokens.Radius.Row;
        PreviewFrameBorder.CornerRadius = new CornerRadius(cornerRadius);
        RingLightBorder.CornerRadius = new CornerRadius(cornerRadius + FlashTokens.Space.Xs);

        if (model.IsRingLightOn)
        {
            RingLightBorder.BorderThickness = new Thickness(FlashTokens.Space.S);
            RingLightBorder.BorderBrush = ResolveBrush("FlashAccentTextBrush");
        }
        else
        {
            RingLightBorder.BorderThickness = new Thickness(0);
            RingLightBorder.BorderBrush = null;
        }

        ShapeButton.Content = model.Shape == CameraMirrorShape.Circle ? "Rect" : "Circle";
        UpdateButtonVisuals(model);

        if (model.State == CameraMirrorState.Running)
        {
            PreviewImage.Visibility = Visibility.Visible;
            StatusOverlay.Visibility = Visibility.Collapsed;
            OpenPrivacyButton.Visibility = Visibility.Collapsed;
        }
        else
        {
            PreviewImage.Visibility = Visibility.Collapsed;
            StatusOverlay.Visibility = Visibility.Visible;
            StatusMessageText.Text = model.State switch
            {
                CameraMirrorState.PermissionRequired => "Camera access is disabled in Windows Privacy settings.",
                CameraMirrorState.NoCamera => "No camera detected on this device.",
                CameraMirrorState.Error => "Unable to start camera preview.",
                _ => "Starting camera...",
            };
            OpenPrivacyButton.Visibility = model.State == CameraMirrorState.PermissionRequired
                ? Visibility.Visible
                : Visibility.Collapsed;
        }
    }

    /// <summary>Updates the live preview surface on the UI thread and disposes <paramref name="bitmap"/>.</summary>
    public async Task PresentFrameAsync(SoftwareBitmap bitmap)
    {
        if (_allowClose || _updatingFrame)
        {
            bitmap.Dispose();
            return;
        }

        _updatingFrame = true;
        try
        {
            await _bitmapSource.SetBitmapAsync(bitmap);
        }
        catch
        {
            // Ignore frame presentation races during close.
        }
        finally
        {
            bitmap.Dispose();
            _updatingFrame = false;
        }
    }

    /// <summary>Closes the window unconditionally during controller disposal.</summary>
    public void ForceClose()
    {
        _allowClose = true;
        _bitmapSource.Dispose();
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
        var (w, h) = CameraMirrorMetrics.PreviewDimensionsFor(CameraMirrorSize.Medium);
        appWindow.Resize(new SizeInt32(w + ((int)FlashTokens.Space.L * 2), h + CameraMirrorMetrics.ControlsChromeHeight));
        PositionTopCenter(appWindow);

        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onClose();
            }
        };
    }

    private static void PositionTopCenter(AppWindow appWindow)
    {
        var display = DisplayArea.GetFromWindowId(appWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var margin = (int)FlashTokens.Space.L;
        var x = work.X + Math.Max(0, (work.Width - appWindow.Size.Width) / 2);
        var y = work.Y + margin;
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.M);
        Root.RowSpacing = FlashTokens.Space.S;
        ControlsBar.Spacing = FlashTokens.Space.Xs;
        StatusOverlay.Spacing = FlashTokens.Space.S;
        StatusOverlay.Padding = new Thickness(FlashTokens.Space.M);
    }

    private void WireControls()
    {
        MirrorButton.Click += (_, _) => _onToggleMirror();
        ShapeButton.Click += (_, _) => _onCycleShape();
        SizeButton.Click += (_, _) => _onCycleSize();
        RingLightButton.Click += (_, _) => _onToggleRingLight();
        OpenPrivacyButton.Click += (_, _) => _onOpenPrivacy();
        CloseButton.Click += (_, _) => _onClose();
        Root.KeyDown += OnRootKeyDown;
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _onClose();
        }
    }

    private void UpdateButtonVisuals(CameraMirrorModel model)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        MirrorButton.Foreground = model.IsMirrored ? accent : secondary;
        RingLightButton.Foreground = model.IsRingLightOn ? accent : secondary;
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}

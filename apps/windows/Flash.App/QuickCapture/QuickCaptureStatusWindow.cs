using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;

namespace Flash.App.QuickCapture;

/// <summary>The floating pill that says what a capture did, shown without taking the keyboard.</summary>
internal sealed partial class QuickCaptureStatusWindow : Window
{
    // Kept, never read back and cast: under NativeAOT the window's own presenter did not cast.
    private readonly OverlappedPresenter _presenter;
    private readonly QuickCaptureBrushes _brushes = new();
    private readonly SymbolIcon _icon;
    private readonly TextBlock _line;
    private readonly Grid _root;
    private bool _isClosed;

    public QuickCaptureStatusWindow()
    {
        Title = "Quick Capture Status";
        _icon = new SymbolIcon { Foreground = _brushes.HudText, VerticalAlignment = VerticalAlignment.Center };
        _line = new TextBlock
        {
            FontSize = FlashTokens.Font.Size.Body,
            Foreground = _brushes.HudText,
            VerticalAlignment = VerticalAlignment.Center,
            // Only for a line wider than the whole monitor; any other line gets a pill as wide as it is.
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        AutomationProperties.SetLiveSetting(_line, AutomationLiveSetting.Polite);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        row.Children.Add(_icon);
        row.Children.Add(_line);
        _root = new Grid
        {
            Background = _brushes.HudBg,
            BorderBrush = _brushes.HudBorder,
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.RichUi.HudPaddingH, 0, FlashTokens.RichUi.HudPaddingH, 0),
        };
        _root.Children.Add(row);
        Content = _root;
        WindowGlue.ApplyAppearance(_root, null);

        _presenter = OverlappedPresenter.Create();
        _presenter.SetBorderAndTitleBar(hasBorder: false, hasTitleBar: false);
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);
        AppWindow.IsShownInSwitchers = false;
        RoundCorners();
        Closed += (_, _) => _isClosed = true;
    }

    /// <summary>Shows the model's line near the top of the monitor under the pointer.</summary>
    public void Present(QuickCaptureStatusModel model)
    {
        if (_isClosed)
        {
            return;
        }
        _line.Text = model.Line;
        _icon.Symbol = model.Kind switch
        {
            QuickCaptureStatusKind.Success => Symbol.Accept,
            QuickCaptureStatusKind.Progress => Symbol.Sync,
            _ => Symbol.Cancel,
        };
        _root.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        var (area, scale) = WindowGlue.CursorMonitor();
        var bounds = QuickCaptureStatusModel.Bounds(new PixelRect(area.X, area.Y, area.Width, area.Height), scale, _root.DesiredSize.Width);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));
        // The capture closed over another app, which keeps the keyboard.
        AppWindow.Show(activateWindow: false);
        if (FrameworkElementAutomationPeer.FromElement(_line) is { } peer)
        {
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }
    }

    /// <summary>Hides the pill.</summary>
    public void Conceal()
    {
        if (!_isClosed)
        {
            AppWindow.Hide();
        }
    }

    /// <summary>Closes the window for good on shutdown.</summary>
    public void ForceClose()
    {
        if (!_isClosed)
        {
            Close();
        }
    }

    // A top-level window cannot take a XAML corner radius, so Windows rounds its frame, as for the launcher.
    private unsafe void RoundCorners()
    {
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(this));
        var round = DWM_WINDOW_CORNER_PREFERENCE.DWMWCP_ROUND;
        _ = PInvoke.DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE.DWMWA_WINDOW_CORNER_PREFERENCE, &round, sizeof(DWM_WINDOW_CORNER_PREFERENCE));
    }
}

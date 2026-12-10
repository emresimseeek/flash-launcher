using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Flash.Kit.Launcher;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;

namespace Flash.App.Display;

/// <summary>The floating HUD that confirms a colour the loupe copied: a swatch and the copied text.</summary>
internal sealed partial class CopiedColorHudWindow : Window
{
    // Kept, never read back and cast: under NativeAOT the window's own presenter did not cast.
    private readonly OverlappedPresenter _presenter;
    private bool _closed;

    public CopiedColorHudWindow(string? appearance)
    {
        InitializeComponent();
        WindowGlue.ApplyAppearance(Root, appearance);
        Root.Padding = new Thickness(
            FlashTokens.RichUi.HudPaddingH,
            FlashTokens.RichUi.HudPaddingV,
            FlashTokens.RichUi.HudPaddingH,
            FlashTokens.RichUi.HudPaddingV);
        Root.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        Swatch.CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius);
        Swatch.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);

        _presenter = OverlappedPresenter.Create();
        _presenter.SetBorderAndTitleBar(false, false);
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);
        AppWindow.IsShownInSwitchers = false;
        RoundCorners();
        Closed += (_, _) => _closed = true;
    }

    /// <summary>Shows the model's swatch and line near the top of the monitor under the cursor, without taking focus.</summary>
    public void Present(CopiedColorHudModel model)
    {
        if (_closed)
        {
            return;
        }
        var color = model.Color;
        Swatch.Background = TokenColor.Brush((uint)((color.R << 16) | (color.G << 8) | color.B));
        LineText.Text = model.Line;
        var (area, scale) = WindowGlue.CursorMonitor();
        var bounds = CopiedColorHudModel.Bounds(new PixelRect(area.X, area.Y, area.Width, area.Height), scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));
        // The pick happened over another app, which keeps the keyboard.
        AppWindow.Show(activateWindow: false);
        // The window never takes focus, so a screen reader hears the line only through its live region.
        if (FrameworkElementAutomationPeer.FromElement(LineText) is { } peer)
        {
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }
    }

    /// <summary>Hides the HUD.</summary>
    public void Conceal()
    {
        if (!_closed)
        {
            AppWindow.Hide();
        }
    }

    /// <summary>Closes the window for good on shutdown.</summary>
    public void ForceClose()
    {
        if (!_closed)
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

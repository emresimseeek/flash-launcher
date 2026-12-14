using System.Runtime.InteropServices;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.DesktopShell;

/// <summary>The pieces the island and the bar are built from; every look value is a design token.</summary>
internal static partial class ShellUi
{
    private const int GwlExStyle = -20;

    /// <summary>A theme brush by its token key.</summary>
    public static Brush? BrushOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;

    /// <summary>A one-line label in the HUD text colour.</summary>
    public static TextBlock Label(string automationId, double size, string brushKey = "FlashHudTextBrush")
    {
        var text = new TextBlock
        {
            FontSize = size,
            Foreground = BrushOf(brushKey),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 1,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(text, automationId);
        return text;
    }

    /// <summary>A compact icon button from the Symbol enum.</summary>
    public static Button IconButton(Symbol symbol, string name, string automationId, Action clicked)
    {
        var button = new Button
        {
            Style = Application.Current.Resources.TryGetValue("SettingsSecondaryButton", out var s) ? s as Style : null,
            Content = new SymbolIcon(symbol),
            Width = FlashTokens.Media.SmallButtonSize,
            Height = FlashTokens.Media.SmallButtonSize,
            Padding = new Thickness(0),
            BorderThickness = new Thickness(SettingsLayout.Border),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(button, name);
        AutomationProperties.SetAutomationId(button, automationId);
        button.Click += (_, _) => clicked();
        return button;
    }

    /// <summary>A flat chip button holding <paramref name="content"/>.</summary>
    public static Button ChipButton(UIElement content, string name, string automationId, Action clicked)
    {
        var button = new Button
        {
            Style = Application.Current.Resources.TryGetValue("SettingsSecondaryButton", out var s) ? s as Style : null,
            Content = content,
            Height = FlashTokens.Media.PillHeight,
            Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, 0),
            BorderThickness = new Thickness(0),
            Background = BrushOf("FlashHudBgBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetName(button, name);
        AutomationProperties.SetAutomationId(button, automationId);
        button.Click += (_, _) => clicked();
        return button;
    }

    /// <summary>The Flash bolt, drawn from the generated mark.</summary>
    public static ContentControl Mark(double size, string brushKey = "FlashHudTextBrush") => new()
    {
        Template = Application.Current.Resources.TryGetValue("FlashMarkTemplate", out var t) ? t as ControlTemplate : null,
        Foreground = BrushOf(brushKey),
        Width = size,
        Height = size,
        IsTabStop = false,
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>An icon and a label side by side.</summary>
    public static StackPanel IconText(Symbol symbol, TextBlock label)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        row.Children.Add(new SymbolIcon(symbol) { Foreground = BrushOf("FlashHudTextBrush") });
        row.Children.Add(label);
        return row;
    }

    /// <summary>Makes a borderless, always-on-top tool window that never takes the activation on show and stays out
    /// of Alt+Tab and the taskbar (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, the presenter's topmost flag).</summary>
    public static void MakeShellWindow(Window window)
    {
        var presenter = OverlappedPresenter.Create();
        presenter.IsAlwaysOnTop = true;
        presenter.IsResizable = false;
        presenter.IsMaximizable = false;
        presenter.IsMinimizable = false;
        presenter.SetBorderAndTitleBar(hasBorder: false, hasTitleBar: false);
        window.AppWindow.SetPresenter(presenter);
        window.AppWindow.IsShownInSwitchers = false;
        var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(window);
        var style = GetWindowLongPtrW(hwnd, GwlExStyle);
        _ = SetWindowLongPtrW(hwnd, GwlExStyle, style | (nint)(uint)(WINDOW_EX_STYLE.WS_EX_NOACTIVATE | WINDOW_EX_STYLE.WS_EX_TOOLWINDOW));
        _ = PInvoke.SetWindowPos(new HWND(hwnd), HWND.Null, 0, 0, 0, 0,
            SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOZORDER
            | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_FRAMECHANGED);
    }

    /// <summary>Asks Windows to round the frame (a top-level window cannot take a XAML corner radius).</summary>
    public static unsafe void RoundCorners(Window window)
    {
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        var round = DWM_WINDOW_CORNER_PREFERENCE.DWMWCP_ROUND;
        _ = PInvoke.DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE.DWMWA_WINDOW_CORNER_PREFERENCE, &round, sizeof(DWM_WINDOW_CORNER_PREFERENCE));
    }

    /// <summary>Turns off the system's 1 px window border (DWMWA_BORDER_COLOR set to DWMWA_COLOR_NONE), so a window
    /// that draws its own rim shows only that.</summary>
    public static unsafe void HideSystemBorder(Window window)
    {
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        uint none = PInvoke.DWMWA_COLOR_NONE;
        _ = PInvoke.DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE.DWMWA_BORDER_COLOR, &none, sizeof(uint));
    }

    /// <summary>Removes the frame the presenter keeps: without border and title bar it still leaves WS_DLGFRAME on
    /// the window, a 3 px frame DWM draws light grey around the content (the launcher's frame fix, LauncherWindow.Frame).
    /// A subclass answers WM_NCCALCSIZE with the whole window as the client.</summary>
    public static unsafe void RemoveFrame(Window window)
    {
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        if (!PInvoke.SetWindowSubclass(hwnd, &WholeWindowIsClient, FrameSubclassId, 0))
        {
            Flash.Kit.Support.AppLog.Warn("shell window frame subclass not installed");
            return;
        }
        _ = PInvoke.SetWindowPos(hwnd, HWND.Null, 0, 0, 0, 0,
            SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOZORDER | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_FRAMECHANGED);
    }

    private const nuint FrameSubclassId = 0x464C;

    // Returning 0 for a sizing pass leaves the proposed window rectangle as the client rectangle.
    [UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static LRESULT WholeWindowIsClient(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam, nuint id, nuint data) =>
        msg == PInvoke.WM_NCCALCSIZE && wParam.Value != 0 ? new LRESULT(0) : PInvoke.DefSubclassProc(hwnd, msg, wParam, lParam);

    /// <summary>Moves and sizes the window to a physical-pixel rectangle.</summary>
    public static void Place(Window window, ShellRect bounds) =>
        window.AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

    /// <summary>The window's handle.</summary>
    public static nint Handle(Window window) => WinRT.Interop.WindowNative.GetWindowHandle(window);

    [LibraryImport("user32.dll", EntryPoint = "GetWindowLongPtrW", SetLastError = true)]
    private static partial nint GetWindowLongPtrW(nint hWnd, int nIndex);

    [LibraryImport("user32.dll", EntryPoint = "SetWindowLongPtrW", SetLastError = true)]
    private static partial nint SetWindowLongPtrW(nint hWnd, int nIndex, nint dwNewLong);
}

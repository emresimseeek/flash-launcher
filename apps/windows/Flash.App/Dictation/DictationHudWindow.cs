using System.Runtime.InteropServices;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Dictation;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Dictation;

/// <summary>
/// The floating waveform pill shown while dictating: borderless, always on top, and never activated, so the
/// cursor stays in the app the text goes to. It is shown with <c>AppWindow.Show(false)</c> and carries
/// <c>WS_EX_NOACTIVATE</c> (and <c>WS_EX_TOOLWINDOW</c>, so it has no taskbar button); clicking Stop or Cancel
/// does not take the foreground either. Every look value comes from the design tokens and the settings styles.
/// </summary>
internal sealed partial class DictationHudWindow : Window
{
    private const int GwlExStyle = -20;

    private readonly Grid _root;
    private readonly Border _card;
    private readonly TextBlock _status;
    private readonly TextBlock _style;
    private readonly ProgressBar _level;
    private bool _forceClose;
    private bool _closed;

    /// <summary>Raised when the user asks to stop and insert.</summary>
    public event Action? StopRequested;

    /// <summary>Raised when the user asks to drop the recording.</summary>
    public event Action? CancelRequested;

    public DictationHudWindow(string? appearance)
    {
        Title = "Dictation";
        _style = SettingsUi.Text("", "SettingsNote", "flash.dictation.style");
        _style.VerticalAlignment = VerticalAlignment.Center;
        _status = SettingsUi.Text("Listening…", automationId: "flash.dictation.status");
        _status.VerticalAlignment = VerticalAlignment.Center;
        _level = new ProgressBar { Minimum = 0, Maximum = 100, VerticalAlignment = VerticalAlignment.Center };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(_level, "flash.dictation.level");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_level, "Input level");
        var stop = SettingsUi.Button("Stop", () => StopRequested?.Invoke(), primary: true, automationId: "flash.dictation.stop");
        var cancel = SettingsUi.Button("Cancel", () => CancelRequested?.Invoke(), automationId: "flash.dictation.cancel");

        _root = new Grid
        {
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            ColumnSpacing = FlashTokens.Space.S,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetAutomationId(_root, "flash.dictation");
        foreach (var width in new[] { GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            _root.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        var column = 0;
        foreach (var part in new FrameworkElement[] { _style, _status, _level, stop, cancel })
        {
            Grid.SetColumn(part, column++);
            _root.Children.Add(part);
        }
        _card = SettingsUi.Card(_root);
        Content = _card;
        _root.KeyDown += OnKeyDown;

        WindowGlue.ApplyAppearance(_card, appearance);
        var presenter = OverlappedPresenter.Create();
        presenter.IsAlwaysOnTop = true;
        presenter.IsResizable = false;
        presenter.IsMaximizable = false;
        presenter.IsMinimizable = false;
        presenter.SetBorderAndTitleBar(hasBorder: false, hasTitleBar: false);
        AppWindow.SetPresenter(presenter);
        AppWindow.IsShownInSwitchers = false;
        Place();
        NoActivate();

        AppWindow.Closing += OnClosing;
        Closed += (_, _) => _closed = true;
    }

    /// <summary>Shows the pill for a style without activating it, placed on the monitor under the cursor.</summary>
    public void ShowFor(string style)
    {
        if (_closed)
        {
            return;
        }
        _style.Text = DictationPill.StyleBadge(style);
        _status.Text = "Listening…";
        _level.Value = 0;
        Place();
        AppWindow.Show(activateWindow: false);
    }

    /// <summary>Moves the level bar (0 to 1).</summary>
    public void SetLevel(double level)
    {
        if (!_closed)
        {
            _level.Value = Math.Clamp(level, 0, 1) * _level.Maximum;
        }
    }

    /// <summary>Hides the pill.</summary>
    public void HidePill()
    {
        if (!_closed)
        {
            AppWindow.Hide();
        }
    }

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_closed)
        {
            WindowGlue.ApplyAppearance(_card, appearance);
        }
    }

    /// <summary>Closes the pill for good (the app quits).</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_closed)
        {
            Close();
        }
    }

    private void Place()
    {
        var (area, scale) = WindowGlue.CursorMonitor();
        var (x, y, w, h) = DictationPill.Bounds((area.X, area.Y, area.Width, area.Height), scale);
        AppWindow.MoveAndResize(new RectInt32(x, y, w, h));
    }

    // WS_EX_NOACTIVATE keeps a click from making the pill the foreground window; the style is cached until
    // SetWindowPos with SWP_FRAMECHANGED, which the call below sends without moving or activating anything.
    private void NoActivate()
    {
        var hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        var style = GetWindowLongPtrW(hwnd, GwlExStyle);
        _ = SetWindowLongPtrW(hwnd, GwlExStyle, style | (nint)(uint)(WINDOW_EX_STYLE.WS_EX_NOACTIVATE | WINDOW_EX_STYLE.WS_EX_TOOLWINDOW));
        _ = PInvoke.SetWindowPos(new HWND(hwnd), HWND.Null, 0, 0, 0, 0,
            SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOZORDER
            | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_FRAMECHANGED);
    }

    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            CancelRequested?.Invoke();
        }
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
            CancelRequested?.Invoke();
        }
    }

    [LibraryImport("user32.dll", EntryPoint = "GetWindowLongPtrW", SetLastError = true)]
    private static partial nint GetWindowLongPtrW(nint hWnd, int nIndex);

    [LibraryImport("user32.dll", EntryPoint = "SetWindowLongPtrW", SetLastError = true)]
    private static partial nint SetWindowLongPtrW(nint hWnd, int nIndex, nint dwNewLong);
}

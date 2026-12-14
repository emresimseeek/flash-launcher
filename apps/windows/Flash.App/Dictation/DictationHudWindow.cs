using System.Runtime.InteropServices;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Dictation;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Graphics;
using Windows.System;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Dictation;

/// <summary>
/// Floating capsule waveform HUD shown while dictating: borderless, always on top, and never activated, so
/// the cursor stays in the target app. Renders 14 animated capsule waveform bars, a live status dot, compact
/// language &amp; style badges, live partial transcript preview, and minimal Done/Cancel controls. Every look
/// value comes strictly from <see cref="FlashTokens"/> and app theme resources.
/// </summary>
internal sealed partial class DictationHudWindow : Window
{
    private const int GwlExStyle = -20;

    private readonly Grid _root;
    private readonly Border _card;
    private readonly Ellipse _dot;
    private readonly TextBlock _status;
    private readonly TextBlock _language;
    private readonly TextBlock _style;
    private readonly TextBlock _transcript;
    private readonly Border[] _bars;
    private bool _forceClose;
    private bool _closed;

    /// <summary>Raised when the user asks to stop and insert.</summary>
    public event Action? StopRequested;

    /// <summary>Raised when the user asks to drop the recording.</summary>
    public event Action? CancelRequested;

    /// <summary>How many pixels at the top of a monitor's work area the desktop shell holds (the pill goes below).</summary>
    public Func<(int X, int Y, int Width, int Height), double, int> TopInset { get; set; } = (_, _) => 0;

    public DictationHudWindow(string? appearance)
    {
        Title = "Dictation";

        // Left: animated 14-bar capsule waveform.
        var barCount = (int)FlashTokens.Dictation.BarCount;
        _bars = new Border[barCount];
        var waveform = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Dictation.BarGap,
            VerticalAlignment = VerticalAlignment.Center,
            Height = FlashTokens.Dictation.BarMaxHeight,
        };
        AutomationProperties.SetAutomationId(waveform, "flash.dictation.level");
        AutomationProperties.SetName(waveform, "Input audio level");
        for (var i = 0; i < barCount; i++)
        {
            var bar = new Border
            {
                Width = FlashTokens.Dictation.BarWidth,
                Height = FlashTokens.Dictation.BarMinHeight,
                CornerRadius = new CornerRadius(FlashTokens.Radius.Control),
                Background = BrushOf("FlashAccentFillBrush"),
                VerticalAlignment = VerticalAlignment.Center,
            };
            _bars[i] = bar;
            waveform.Children.Add(bar);
        }

        // Center: top status/language/style micro-row + bottom live partial transcript line.
        _dot = new Ellipse
        {
            Width = FlashTokens.Dictation.StatusDotSize,
            Height = FlashTokens.Dictation.StatusDotSize,
            Fill = BrushOf("FlashAccentFillBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        _status = SettingsUi.Text("Listening", "SettingsBodyMedium", "flash.dictation.status");
        _status.FontSize = FlashTokens.Font.Size.Keycap;
        _status.VerticalAlignment = VerticalAlignment.Center;

        _language = new TextBlock
        {
            Text = DictationValues.LanguageBadge("auto"),
            FontSize = FlashTokens.Font.Size.Keycap,
            Foreground = BrushOf("FlashTextSecondaryBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(_language, "flash.dictation.language");
        var langChip = PillBadge(_language, "FlashBadgeNeutralBgBrush");

        _style = new TextBlock
        {
            Text = "",
            FontSize = FlashTokens.Font.Size.Keycap,
            Foreground = BrushOf("FlashBadgeAccentFgBrush"),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(_style, "flash.dictation.style");
        var styleChip = PillBadge(_style, "FlashBadgeAccentBgBrush");

        var topMeta = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        topMeta.Children.Add(_dot);
        topMeta.Children.Add(_status);
        topMeta.Children.Add(langChip);
        topMeta.Children.Add(styleChip);

        _transcript = new TextBlock
        {
            Text = "Speak now · Esc to cancel",
            FontSize = FlashTokens.Font.Size.Footer,
            Foreground = BrushOf("FlashTextPrimaryBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 1,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(_transcript, "flash.dictation.transcript");

        var centerStack = new StackPanel
        {
            VerticalAlignment = VerticalAlignment.Center,
            Spacing = FlashTokens.Space.Xs,
        };
        centerStack.Children.Add(topMeta);
        centerStack.Children.Add(_transcript);

        // Right: compact Done & Cancel controls.
        var stop = SettingsUi.Button("Done", () => StopRequested?.Invoke(), primary: true, automationId: "flash.dictation.stop");
        var cancel = SettingsUi.Button("Esc", () => CancelRequested?.Invoke(), automationId: "flash.dictation.cancel");
        var controls = SettingsUi.Buttons(stop, cancel);
        controls.VerticalAlignment = VerticalAlignment.Center;

        _root = new Grid
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            ColumnSpacing = FlashTokens.Space.M,
        };
        AutomationProperties.SetAutomationId(_root, "flash.dictation");
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(waveform, 0);
        Grid.SetColumn(centerStack, 1);
        Grid.SetColumn(controls, 2);
        _root.Children.Add(waveform);
        _root.Children.Add(centerStack);
        _root.Children.Add(controls);

        _card = new Border
        {
            CornerRadius = new CornerRadius(FlashTokens.Dictation.PillCornerRadius),
            Background = BrushOf("FlashBgElevatedBrush"),
            BorderBrush = BrushOf("FlashStrokeOverlayBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = _root,
        };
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

    /// <summary>Shows the pill for a style and language without activating it, placed on the monitor under the cursor.</summary>
    public void ShowFor(string style, string language = "auto")
    {
        if (_closed)
        {
            return;
        }
        _style.Text = DictationPill.StyleBadge(style);
        _language.Text = DictationValues.LanguageBadge(language);
        _status.Text = "Listening";
        _dot.Fill = BrushOf("FlashAccentFillBrush");
        _transcript.Text = "Speak now · Esc to cancel";
        _transcript.Foreground = BrushOf("FlashTextSecondaryBrush");
        UpdateWaveform(0, breathing: false);
        Place();
        AppWindow.Show(activateWindow: false);
    }

    /// <summary>Updates the animated waveform bars from live audio level (<c>0..1</c>).</summary>
    public void SetLevel(double level)
    {
        if (!_closed)
        {
            UpdateWaveform(level, breathing: false);
        }
    }

    /// <summary>Updates the live partial transcript line inside the pill (never logged).</summary>
    public void SetPartialTranscript(string text)
    {
        if (_closed)
        {
            return;
        }
        var trimmed = (text ?? "").Trim();
        if (trimmed.Length == 0)
        {
            _transcript.Text = "Speak now · Esc to cancel";
            _transcript.Foreground = BrushOf("FlashTextSecondaryBrush");
        }
        else
        {
            _transcript.Text = trimmed;
            _transcript.Foreground = BrushOf("FlashTextPrimaryBrush");
        }
    }

    /// <summary>Switches the pill into its calm transcribing state while finalizing text.</summary>
    public void SetFinishing()
    {
        if (_closed)
        {
            return;
        }
        _status.Text = "Transcribing…";
        _dot.Fill = BrushOf("FlashStatusWarningBrush");
        UpdateWaveform(0, breathing: true);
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

    private void UpdateWaveform(double level, bool breathing)
    {
        for (var i = 0; i < _bars.Length; i++)
        {
            _bars[i].Height = DictationPill.BarHeight(level, i, _bars.Length, breathing);
        }
    }

    private static Border PillBadge(TextBlock label, string bgKey) => new()
    {
        Background = BrushOf(bgKey),
        CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
        Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
        VerticalAlignment = VerticalAlignment.Center,
        Child = label,
    };

    private static Brush? BrushOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;

    private void Place()
    {
        var (area, scale) = WindowGlue.CursorMonitor();
        var (x, y, w, h) = DictationPill.CapsuleBounds((area.X, area.Y, area.Width, area.Height), scale, TopInset((area.X, area.Y, area.Width, area.Height), scale));
        AppWindow.MoveAndResize(new RectInt32(x, y, w, h));
    }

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

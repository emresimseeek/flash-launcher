using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.DesktopShell;

/// <summary>What a click on the bar asks the app for.</summary>
internal enum TopBarRequest
{
    /// <summary>Open the launcher (the bolt).</summary>
    Launcher,

    /// <summary>Open Settings (the bolt's menu).</summary>
    Settings,

    /// <summary>Turn the bar off (the bolt's menu).</summary>
    HideBar,

    /// <summary>Quit Flash (the bolt's menu).</summary>
    Quit,

    /// <summary>Show the front app's menu items.</summary>
    MenuItems,

    /// <summary>Open Now Playing (the media chip).</summary>
    NowPlaying,

    /// <summary>Open Flash AI.</summary>
    Ai,

    /// <summary>Open the per-app audio mixer.</summary>
    AudioMixer,

    /// <summary>Pause or resume the timer.</summary>
    TimerToggle,

    /// <summary>Open the calendar (the clock).</summary>
    Calendar,
}

/// <summary>
/// The thin bar across the top of a monitor: the Flash bolt, the app in front and its menu items on the left; the
/// playing track in the middle unless the island shows it; the AI button, audio, timer, system load and the clock
/// on the right. A tool window that never activates on show; only its buttons take a click. Every look value is a
/// design token.
/// </summary>
internal sealed partial class TopBarWindow : Window
{
    private readonly Grid _root;
    private readonly TextBlock _app;
    private readonly Button _menuItems;
    private readonly Button _media;
    private readonly TextBlock _mediaText;
    private readonly Button _ai;
    private readonly Button _audio;
    private readonly SymbolIcon _audioIcon;
    private readonly TextBlock _audioText;
    private readonly Button _timer;
    private readonly TextBlock _timerText;
    private readonly TextBlock _stats;
    private readonly Button _clock;
    private readonly TextBlock _clockText;
    private readonly TextBlock _dateText;
    private bool _forceClose;
    private bool _closed;

    /// <summary>Raised for every click the app must answer.</summary>
    public event Action<TopBarRequest>? Requested;

    public TopBarWindow(string? appearance)
    {
        Title = "Flash Top Bar";
        var bolt = ShellUi.ChipButton(ShellUi.Mark(FlashTokens.StatusItem.IconSize), "Open Flash", "flash.topbar.bolt", () => Raise(TopBarRequest.Launcher));
        bolt.ContextFlyout = BoltMenu();
        _app = ShellUi.Label("flash.topbar.app", FlashTokens.Font.Size.Footer);
        _app.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Bold);
        _menuItems = ShellUi.ChipButton(new SymbolIcon(Symbol.List) { Foreground = ShellUi.BrushOf("FlashHudTextBrush") },
            "Show menu items", "flash.topbar.menu-items", () => Raise(TopBarRequest.MenuItems));
        var left = Zone(HorizontalAlignment.Left, bolt, _app, _menuItems);

        _mediaText = ShellUi.Label("flash.topbar.media.text", FlashTokens.Font.Size.Footer);
        _mediaText.MaxWidth = FlashTokens.Media.MenuWidth;
        _media = ShellUi.ChipButton(ShellUi.IconText(Symbol.Play, _mediaText), "Now playing", "flash.topbar.media", () => Raise(TopBarRequest.NowPlaying));
        var center = Zone(HorizontalAlignment.Center, _media);

        _ai = ShellUi.ChipButton(new SymbolIcon(Symbol.Message) { Foreground = ShellUi.BrushOf("FlashHudTextBrush") },
            "Ask Flash AI", "flash.topbar.ai", () => Raise(TopBarRequest.Ai));
        _audioText = ShellUi.Label("flash.topbar.audio.text", FlashTokens.Font.Size.Footer);
        var audioRow = ShellUi.IconText(Symbol.Volume, _audioText);
        _audioIcon = (SymbolIcon)audioRow.Children[0];
        _audio = ShellUi.ChipButton(audioRow, "Audio mixer", "flash.topbar.audio", () => Raise(TopBarRequest.AudioMixer));
        _timerText = ShellUi.Label("flash.topbar.timer.text", FlashTokens.Font.Size.Footer);
        _timer = ShellUi.ChipButton(ShellUi.IconText(Symbol.Clock, _timerText), "Pause or resume the timer", "flash.topbar.timer", () => Raise(TopBarRequest.TimerToggle));
        _stats = ShellUi.Label("flash.topbar.stats", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        _clockText = ShellUi.Label("flash.topbar.clock.time", FlashTokens.Font.Size.Footer);
        _clockText.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Medium);
        _dateText = ShellUi.Label("flash.topbar.clock.date", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        var clockRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        clockRow.Children.Add(_dateText);
        clockRow.Children.Add(_clockText);
        _clock = ShellUi.ChipButton(clockRow, "Open calendar", "flash.topbar.clock", () => Raise(TopBarRequest.Calendar));
        var right = Zone(HorizontalAlignment.Right, _ai, _audio, _timer, _stats, _clock);

        _root = new Grid
        {
            Background = ShellUi.BrushOf("FlashHudBgBrush"),
            BorderBrush = ShellUi.BrushOf("FlashHudBorderBrush"),
            BorderThickness = new Thickness(0, 0, 0, SettingsLayout.Border),
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.S, 0),
            ColumnSpacing = FlashTokens.Space.S,
        };
        AutomationProperties.SetAutomationId(_root, "flash.topbar");
        AutomationProperties.SetName(_root, "Flash Top Bar");
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(left, 0);
        Grid.SetColumn(center, 1);
        Grid.SetColumn(right, 2);
        _root.Children.Add(left);
        _root.Children.Add(center);
        _root.Children.Add(right);
        Content = _root;

        WindowGlue.ApplyAppearance(_root, appearance);
        ShellUi.MakeShellWindow(this);
        AppWindow.Closing += OnClosing;
        Closed += (_, _) => _closed = true;
    }

    /// <summary>The handle of the bar's window.</summary>
    public nint Handle => ShellUi.Handle(this);

    /// <summary>Whether the window is closed for good.</summary>
    public bool IsClosed => _closed;

    /// <summary>Draws <paramref name="view"/>.</summary>
    public void Render(TopBarView view)
    {
        if (_closed)
        {
            return;
        }
        _app.Text = view.AppName;
        _menuItems.Visibility = Show(view.ShowMenuItems);
        _media.Visibility = Show(view.ShowMedia);
        _mediaText.Text = view.MediaText;
        _ai.Visibility = Show(view.ShowAi);
        _audio.Visibility = Show(view.ShowAudio);
        _audioIcon.Symbol = view.Audio.IsMuted ? Symbol.Mute : Symbol.Volume;
        _audioText.Text = view.Audio.Text;
        _timer.Visibility = Show(view.ShowTimer);
        _timerText.Text = view.TimerText;
        _stats.Visibility = Show(view.ShowStats && view.StatsText.Length > 0);
        _stats.Text = view.StatsText;
        _clock.Visibility = Show(view.ShowClock);
        _clockText.Text = view.ClockText;
        _dateText.Text = view.DateText;
    }

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_closed)
        {
            WindowGlue.ApplyAppearance(_root, appearance);
        }
    }

    /// <summary>Closes the bar for good.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_closed)
        {
            Close();
        }
    }

    private void Raise(TopBarRequest request) => Requested?.Invoke(request);

    private MenuFlyout BoltMenu()
    {
        var menu = new MenuFlyout();
        menu.Items.Add(Item("Settings", "flash.topbar.menu.settings", TopBarRequest.Settings));
        menu.Items.Add(Item("Hide Top Bar", "flash.topbar.menu.hide", TopBarRequest.HideBar));
        menu.Items.Add(new MenuFlyoutSeparator());
        menu.Items.Add(Item("Quit Flash", "flash.topbar.menu.quit", TopBarRequest.Quit));
        return menu;
    }

    private MenuFlyoutItem Item(string text, string automationId, TopBarRequest request)
    {
        var item = new MenuFlyoutItem { Text = text };
        AutomationProperties.SetAutomationId(item, automationId);
        item.Click += (_, _) => Raise(request);
        return item;
    }

    private static StackPanel Zone(HorizontalAlignment alignment, params UIElement[] items)
    {
        var zone = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            HorizontalAlignment = alignment,
            VerticalAlignment = VerticalAlignment.Center,
        };
        foreach (var item in items)
        {
            zone.Children.Add(item);
        }
        return zone;
    }

    private static Visibility Show(bool on) => on ? Visibility.Visible : Visibility.Collapsed;

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
        }
    }
}

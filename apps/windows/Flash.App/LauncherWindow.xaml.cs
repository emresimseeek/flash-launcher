using Flash.App.Launcher;
using Flash.App.Platform;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Support;
using Microsoft.UI.Input;
using Microsoft.UI.System;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.System;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.HiDpi;
using Windows.Win32.UI.WindowsAndMessaging;
using CoreVirtualKeyStates = Windows.UI.Core.CoreVirtualKeyStates;

namespace Flash.App;

/// <summary>
/// The launcher panel: one window created at start and never destroyed. It stays shown but cloaked,
/// so XAML keeps it laid out and painted; a show only places it, uncloaks it and takes the focus.
/// </summary>
public sealed partial class LauncherWindow : Window, IPanelHost
{
    private readonly HWND _hwnd;
    private readonly OverlappedPresenter _presenter;
    private readonly AcrylicBackdrop _backdrop = new();
    private readonly TimingProbe _timing;
    private readonly IForegroundStrategy _foreground;
    private readonly HighContrastSource _highContrast;
    private readonly RootSurface _surface;
    private LauncherController? _controller;
    private SearchSession? _session;
    private PluginPageModel? _pluginPage;
    private Action<FlashAction>? _onPluginAction;
    private PluginPageNavigator? _pageNavigator;
    private readonly PluginPageHost _pluginHost = new();
    private readonly PluginGridHost _gridHost = new();
    private readonly PluginHeroBanner _heroBanner = new();
    private MetricAnnouncer? _metricAnnouncer;
    private readonly PluginRichUiHost _richUiHost = new();
    private PluginToastModel? _pluginToast;
    private StoreMarketplaceModel? _store;
    private Func<ulong, ulong, uint, string>? _itemKeyOf;
    private readonly StoreSurfaceHost _storeHost = new();
    private readonly MultilineSurfaceHost _multiline = new();
    private readonly OneLineEcho _queryEcho = new();
    private readonly ComboCharacters _characters = new();
    private bool _multilineUp;
    private int _multilineEntries = -1;
    private AppModel? _model;
    private Func<string, string?> _iconFor = _ => null;
    private readonly IconMemory<BitmapImage> _iconImages = new(IconMemoryCapacity);
    private readonly BulkObservableList<DisplayLine> _items = new();
    private readonly ShownBlock _shown = new();
    private long _textStamp;
    private bool _echo;
    private ShowStamp? _stamp;

    // The row template's parts, by position: the fill code finds each one by its index.
    private const int RowParts = 12;

    // Decoded row icons kept in memory: a few screens of rows.
    private const int IconMemoryCapacity = 256;

    // The list's non-row lines, as items beside the block row numbers (which are never negative).
    private const int PinnedHeaderItem = -1;
    private const int SuggestedHeaderItem = -2;
    private const int HintItem = -3;
    private const int PluginSectionHeaderBase = -100;
    private System.Drawing.Point _placedAt;
    private PanelContent _content = new PanelContent.SearchOnly();
    private LauncherWindowSize _windowSize = LauncherWindowSize.Default;
    private WindowPreset _windowPreset = WindowPreset.Default;
    private double _seenScale;
    private int _foregroundDenied;

    /// <summary>Builds the panel, sized for the search row, cloaked.</summary>
    internal LauncherWindow(TimingProbe timing, IForegroundStrategy foreground)
    {
        _timing = timing;
        _foreground = foreground;
        InitializeComponent();
        Results.ItemsSource = _items;
        PluginSurface.Child = _pluginHost.Root;
        PluginFilterSlot.Child = _richUiHost.FilterBarRoot;
        PluginSplitSlot.Child = _richUiHost.SplitDetailRoot;
        PluginEmptySlot.Child = _richUiHost.EmptyViewRoot;
        PluginToastSlot.Child = _richUiHost.ToastBannerRoot;
        _richUiHost.FilterSelected += value => _session?.ApplyPluginFilter(value);
        _richUiHost.LoadMoreRequested += cursor => _session?.LoadNextPluginPage(cursor);
        MarkToField.Width = LauncherLayout.SearchMarkToField;
        LabelToKeycap.Width = LauncherLayout.KeycapGap;
        ListBottom.Height = LauncherLayout.ListBottomPadding;
        Primary.Padding = new Thickness(LauncherLayout.FooterButtonPadding, 0, LauncherLayout.FooterButtonPadding, 0);
        Keycap.Padding = new Thickness(LauncherLayout.KeycapPadding, 0, LauncherLayout.KeycapPadding, 0);
        Keycap.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        SeparatorGapLeft.Width = LauncherLayout.FooterSeparatorGap;
        SeparatorGapRight.Width = LauncherLayout.FooterSeparatorGap;
        ActionsButton.Padding = new Thickness(LauncherLayout.FooterButtonPadding, 0, LauncherLayout.FooterButtonPadding, 0);
        ActionsToKeycap.Width = LauncherLayout.KeycapGap;
        KeycapToKeycap.Width = LauncherLayout.KeycapGap;
        AlternateGap.Width = LauncherLayout.FooterAlternateGap;
        AlternateToKeycap.Width = LauncherLayout.KeycapGap;
        HintToKeycap.Width = LauncherLayout.KeycapGap;
        foreach (var cap in new[] { ActionsCtrlCap, ActionsKCap, HintTabCap })
        {
            cap.Padding = new Thickness(LauncherLayout.KeycapPadding, 0, LauncherLayout.KeycapPadding, 0);
            cap.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        }
        ActionsButton.Click += (_, _) => ToggleActions?.Invoke();
        _hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(this));

        // The presenter is created and kept, never read back and cast: under NativeAOT the window's own
        // presenter did not cast to OverlappedPresenter, so none of these settings had been applied.
        _presenter = OverlappedPresenter.Create();
        _presenter.SetBorderAndTitleBar(false, false);
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);
        RemoveFrame();
        AppWindow.IsShownInSwitchers = false;
        AppWindow.Closing += (_, e) =>
        {
            // The window is pre-created and kept: a close request only hides it.
            e.Cancel = true;
            _controller?.Hide(HideReason.Close);
        };
        Activated += OnActivated;
        _rootPlaceholder = Query.PlaceholderText;
        _rootHeader = Header.Text;
        Query.PreviewKeyDown += OnQueryKeyDown;
        Query.TextChanged += (_, _) =>
        {
            // The field also raises this when its text did not change; only a real change searches. Under the
            // multiline surface the surface's field leads, and this one only mirrors it; a text written from the
            // session is not the user's either.
            // The echo is taken first, so one armed while the surface was up cannot swallow later typing.
            var echo = _queryEcho.IsEcho(Query.Text);
            if (_session is null || _multilineUp || echo || Query.Text == _session.Text)
            {
                return;
            }
            _textStamp = TimingProbe.Now();
            _session.TextChanged(Query.Text);
            ShowSearchHint();
        };
        Query.BeforeTextChanging += OnBeforeTextChanging;
        Query.TextCompositionStarted += (_, _) =>
        {
            _session?.CompositionStarted();
            _timing.Line("composition started");
        };
        // Only the field on screen hands its text over: a composition that ended in a field the surface switch hid
        // still ends, with the session's own text.
        Query.TextCompositionEnded += (_, _) =>
        {
            _session?.CompositionEnded(_multilineUp ? _session.Text : Query.Text);
            _timing.Line("composition ended");
        };
        _multiline.TextEdited += text =>
        {
            if (_session is null || !_multilineUp || text == _session.Text)
            {
                return;
            }
            _textStamp = TimingProbe.Now();
            _session.TextChanged(text);
        };
        _multiline.FilterSelected += value => _session?.ApplyPluginFilter(value);
        // On the surface, not the field: Esc, Enter and the launcher's shortcuts work wherever the focus went on it.
        _multiline.Root.PreviewKeyDown += OnMultilineKeyDown;
        _multiline.HoldsEdits = () => ActionsOpen?.Invoke() == true || _session is { Composing: true };
        _multiline.Editor.BeforeTextChanging += OnBeforeTextChanging;
        _multiline.Editor.TextCompositionStarted += (_, _) =>
        {
            _session?.CompositionStarted();
            _timing.Line("composition started");
        };
        _multiline.Editor.TextCompositionEnded += (_, _) =>
        {
            _session?.CompositionEnded(_multilineUp ? MultilineQuery.Normalize(_multiline.Editor.Text) : _session.Text);
            _timing.Line("composition ended");
        };
        Results.ContainerContentChanging += OnContainerContentChanging;
        Results.ItemClick += (_, e) =>
        {
            if (e.ClickedItem is int row && row >= 0)
            {
                _session?.Select(row);
            }
        };
        Results.DoubleTapped += (_, _) =>
        {
            if (RowAt(Results.SelectedIndex) is var row and >= 0)
            {
                _session?.ActivateRow(row);
            }
        };
        Results.SelectionChanged += (_, _) =>
        {
            // The session drives the selection; only a change that did not come from it is passed back.
            if (!_echo && RowAt(Results.SelectedIndex) is var row and >= 0)
            {
                _session?.Select(row);
            }
        };
        Primary.Click += (_, _) => _session?.Activate();
        Panel.ActualThemeChanged += (_, _) =>
        {
            _backdrop.ApplyTheme(Panel.ActualTheme);
            _timing.Line($"theme now={(Panel.ActualTheme == ElementTheme.Dark ? "dark" : "light")}");
        };
        Panel.Loaded += (_, _) =>
        {
            _seenScale = Panel.XamlRoot.RasterizationScale;
            Panel.XamlRoot.Changed += OnXamlRootChanged;
        };

        // Kept in a field: ThemeSettings stops raising Changed once nothing references it.
        _highContrast = new HighContrastSource(ThemeSettings.CreateForWindowId(AppWindow.Id), DispatcherQueue);
        _surface = new RootSurface(_highContrast, show => WindowSurface.Visibility = show ? Visibility.Visible : Visibility.Collapsed);
        _gridHost.AttachContrast(_highContrast);
        PluginHeroSlot.Padding = new Thickness(FlashTokens.Launcher.ContentInset, 0, FlashTokens.Launcher.ContentInset, 0);
        _backdrop.ActiveChanged += (_, _) => _surface.SetBackdropActive(_backdrop.IsActive);

        SetWindowAttributes();
        Panel.RequestedTheme = ElementTheme.Dark;
        SystemBackdrop = _backdrop;
        _surface.SetBackdropActive(_backdrop.IsActive);
        _backdrop.ApplyTheme(Panel.ActualTheme);
        Place(new PanelContent.SearchOnly());
        Cloak(true);
        _ = PInvoke.ShowWindow(_hwnd, SHOW_WINDOW_CMD.SW_SHOWNA);
    }

    /// <summary>The window handle.</summary>
    internal HWND Handle => _hwnd;

    /// <summary>The window's shape as the kept presenter reports it back, for the timing file.</summary>
    internal string ShapeLine()
    {
        static int Bit(bool on) => on ? 1 : 0;
        return $"window switchers={Bit(AppWindow.IsShownInSwitchers)} resizable={Bit(_presenter.IsResizable)} maximizable={Bit(_presenter.IsMaximizable)} minimizable={Bit(_presenter.IsMinimizable)} topmost={Bit(_presenter.IsAlwaysOnTop)} kind={AppWindow.Presenter.Kind} theme={(Application.Current.RequestedTheme == ApplicationTheme.Dark ? "dark" : "light")} hc={Bit(_highContrast.HighContrast)} size={AppWindow.Size.Width}x{AppWindow.Size.Height} client={AppWindow.ClientSize.Width}x{AppWindow.ClientSize.Height}";
    }

    /// <summary>Whether the acrylic is drawn.</summary>
    internal bool BackdropActive => _backdrop.IsActive;

    /// <summary>The foreground strategy's name, for the ready line.</summary>
    internal string ForegroundStrategy => _foreground.Name;

    /// <summary>Detaches the acrylic on quit, which disposes its controller on this thread.</summary>
    internal void ReleaseBackdrop() => SystemBackdrop = null;

    /// <summary>Connects the controller that decides show and hide.</summary>
    internal void Attach(LauncherController controller) => _controller = controller;

    /// <summary>Connects the in-app Plugin Store marketplace model.</summary>
    internal void AttachStore(StoreMarketplaceModel store, Func<ulong, ulong, uint, string> itemKeyOf)
    {
        _store = store;
        _itemKeyOf = itemKeyOf;
        store.Changed += () => DispatcherQueue.TryEnqueue(Render);
    }

    /// <summary>Connects the plugin image resolver the grid uses for its cells.</summary>
    internal void AttachGridImages(GridImages images) => _gridHost.AttachImages(images);

    /// <summary>Connects the pacing of live plugin values, which this window's own live region speaks.</summary>
    internal void AttachMetricAnnouncer(MetricAnnouncer announcer)
    {
        _metricAnnouncer = announcer;
        _gridHost.AttachAnnouncer(announcer);
        _heroBanner.AttachAnnouncer(announcer);
        announcer.Announce += text =>
        {
            MetricLiveRegion.Text = text;
            if (FrameworkElementAutomationPeer.FromElement(MetricLiveRegion) is { } peer)
            {
                peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
            }
        };
    }

    /// <summary>The core finished fetching a plugin image; a grid cell showing it redraws.</summary>
    internal void PluginImageReady(string plugin, string imageRef) => _gridHost.ImageReady(plugin, imageRef);

    /// <summary>Connects the non-blocking plugin toast and HUD model.</summary>
    internal void AttachToast(PluginToastModel toast)
    {
        _pluginToast = toast;
        toast.Changed += () => DispatcherQueue.TryEnqueue(() => _richUiHost.RenderToast(_pluginToast?.ActiveToast));
    }

    /// <summary>Connects the search flow, the status line and the icon files.</summary>
    internal void Attach(SearchSession session, AppModel model, Func<string, string?> iconFor)
    {
        _session = session;
        _model = model;
        _iconFor = iconFor;
        session.Changed += Render;
    }

    private readonly string _rootPlaceholder;
    private int _scopeEntries;
    private readonly string _rootHeader;

    /// <summary>The clipboard scope's line when it has no rows.</summary>
    internal Func<string> ScopeEmptyLine { get; set; } = () => Flash.Kit.Clipboard.ClipboardScope.EmptyLine;

    /// <summary>The status line may have changed (a hotkey or app-list problem): redraw if it matters.</summary>
    internal void StatusChanged() => Render();

    /// <summary>Runs after every reset of the content, so the next home can be built before the next show.</summary>
    internal Action? AfterReset { get; set; }

    private bool _keepingHome;

    /// <summary>The handler's own stamp for the timing line, set by the hotkey path before it shows.</summary>
    internal long HandlerStamp { get; set; }

    /// <inheritdoc />
    public void ShowPanel(ShowSource source)
    {
        RememberFront();
        // With a prefetched home this builds nothing: the rows were laid out while the panel was hidden.
        _session?.BeforeShow();
        Place(ContentNow());
        Render();
        _backdrop.SetInputActive(true);
        if (_timing.IsOn)
        {
            _stamp = new ShowStamp(HandlerStamp == 0 ? TimingProbe.Now() : HandlerStamp);
            CompositionTarget.Rendering += OnFirstRendering;
            CompositionTarget.Rendered += OnFirstRendered;
        }
        Cloak(false);
        if (_stamp is { } s)
        {
            s.Shown = TimingProbe.Now();
            s.VBlank = NextVBlank(s.Shown);
        }
        if (!_foreground.BringToFront(_hwnd))
        {
            // Counted only: whether Windows grants the foreground is what the focus steps measure.
            _foregroundDenied++;
            AppLog.Warn($"foreground denied count={_foregroundDenied}");
            _timing.Line($"foreground denied count={_foregroundDenied}");
        }
        if (_stamp is { } front)
        {
            front.Front = TimingProbe.Now();
        }
        _ = _multilineUp ? _multiline.FocusEditor() : Query.Focus(FocusState.Programmatic);
        if (_stamp is { } focus)
        {
            focus.Focus = TimingProbe.Now();
        }
    }

    /// <inheritdoc />
    public void HidePanel(HideReason reason)
    {
        // The reason's number only: a real-app step tells a click's action from a lost foreground.
        _timing.Line($"hide reason={(int)reason}");
        // The actions panel goes first, so it never outlives the launcher on screen.
        BeforeHide?.Invoke();
        // A value still queued for the pacing window would be spoken over whatever has focus next.
        _metricAnnouncer?.Reset();
        // The panel stays alive while cloaked, so a countdown on it would keep ticking unseen.
        _gridHost.Pause();
        Cloak(true);
        // SW_HIDE lets Windows choose the next foreground window; shown again while cloaked so XAML
        // keeps rendering it and the next show has no stale frame.
        _ = PInvoke.ShowWindow(_hwnd, SHOW_WINDOW_CMD.SW_HIDE);
        _ = PInvoke.ShowWindow(_hwnd, SHOW_WINDOW_CMD.SW_SHOWNA);
    }

    /// <inheritdoc />
    public void ResetContent()
    {
        // Only a home is kept on screen until the next one: after a search the list and the window
        // change anyway, and that path keeps its two turns, whose collections keep the heap flat.
        _keepingHome = _session?.View == SessionView.Home;
        try
        {
            _pluginPage?.CloseAll();
            _session?.Clear();
            Query.Text = "";
        }
        finally
        {
            _keepingHome = false;
        }
        // A hidden panel starts over, so nothing typed before can be undone into it; and the field's
        // undo buffer would otherwise keep every query of the process.
        Query.ClearUndoRedoHistory();
        _multiline.Reset();
        AfterReset?.Invoke();
    }

    private void OnActivated(object sender, WindowActivatedEventArgs args)
    {
        var active = args.WindowActivationState != WindowActivationState.Deactivated;
        if (active && _stamp is { Activated: 0 } shown)
        {
            shown.Activated = TimingProbe.Now();
        }
        _backdrop.SetInputActive(active);
        if (!active)
        {
            _controller?.Hide(HideReason.Deactivated);
        }
    }

    /// <summary>The panel's root, whose theme follows the appearance setting.</summary>
    internal FrameworkElement PanelElement => Panel;

    /// <summary>The popup that hosts the actions panel.</summary>
    internal Microsoft.UI.Xaml.Controls.Primitives.Popup ActionsHost => ActionsPopup;

    /// <summary>Runs before every hide (the actions panel hides with the launcher).</summary>
    internal Action? BeforeHide { get; set; }

    /// <summary>Attaches the pushed plugin page model and action callback to the launcher window.</summary>
    /// <param name="page">The pushed page stack's model.</param>
    /// <param name="navigator">Closes the top document page for Esc and Backspace; the page below may be a list the session searches.</param>
    /// <param name="performAction">Runs an action picked on a document page.</param>
    internal void AttachPluginPage(PluginPageModel page, PluginPageNavigator navigator, Action<FlashAction> performAction)
    {
        _pluginPage = page;
        _pageNavigator = navigator;
        _onPluginAction = performAction;
        page.Changed += Render;
    }

    /// <summary>The window's frame in physical pixels.</summary>
    internal PixelRect Frame => new(AppWindow.Position.X, AppWindow.Position.Y, AppWindow.Size.Width, AppWindow.Size.Height);

    /// <summary>The scale of the monitor the panel is on.</summary>
    internal double Scale => TargetScale();

    /// <summary>Whether the actions panel is open over the launcher.</summary>
    internal Func<bool>? ActionsOpen { get; set; }

    /// <summary>Ctrl+K or the footer button: opens or closes the actions panel.</summary>
    internal Action? ToggleActions { get; set; }

    /// <summary>A key for the open actions panel; true when it took the key.</summary>
    internal Func<Flash.Kit.Actions.PanelKeyName, bool>? ActionsKey { get; set; }

    /// <summary>Text typed while the actions panel is open: it filters the panel, never the query.</summary>
    internal Action<string>? ActionsText { get; set; }

    /// <summary>Ctrl+, : the settings window.</summary>
    internal Action? OpenSettings { get; set; }

    /// <summary>A shortcut of the selected row's action list; true when an entry took it.</summary>
    internal Func<Shortcut, bool>? RowShortcut { get; set; }

    // The key as the field rules see it: the modifiers held, AltGr, and the field's state.
    private FieldKeyPress PressOf(KeyRoutedEventArgs e, bool control, bool alt, bool shift, TextBox field, bool multiline) => new(
        (int)e.Key,
        control,
        alt,
        Down(VirtualKey.RightMenu),
        control && alt && TypesCharacter(e, shift),
        field.Text.Length > 0,
        multiline,
        _session is not { Composing: false });

    private static bool Down(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    // The layout is asked only for Ctrl+Alt, the one combination AltGr arrives as.
    private bool TypesCharacter(KeyRoutedEventArgs e, bool shift)
    {
        if (KeyCodes.CodeFor((uint)e.Key, e.KeyStatus.ScanCode) is not { } code)
        {
            return false;
        }
        var modifiers = HotKeyModifiers.Control | HotKeyModifiers.Alt | (shift ? HotKeyModifiers.Shift : HotKeyModifiers.None);
        return _characters.TypesCharacter(new Combo(modifiers, code));
    }

    // While the actions panel is open the field's text never changes: the characters it would insert
    // (shifted, AltGr, dead-key and input-method text alike) go to the panel's filter instead.
    // VK_OEM_COMMA: the comma key on every layout's base row, which VirtualKey does not name.
    private const int CommaKey = 0xBC;

    private void OnBeforeTextChanging(TextBox sender, TextBoxBeforeTextChangingEventArgs e)
    {
        if (ActionsOpen?.Invoke() != true)
        {
            return;
        }
        var old = sender.Text;
        var now = e.NewText;
        e.Cancel = true;
        if (now.Length <= old.Length)
        {
            return;
        }
        var prefix = 0;
        while (prefix < old.Length && old[prefix] == now[prefix])
        {
            prefix++;
        }
        var suffix = 0;
        while (suffix < old.Length - prefix && old[old.Length - 1 - suffix] == now[now.Length - 1 - suffix])
        {
            suffix++;
        }
        ActionsText?.Invoke(now.Substring(prefix, now.Length - prefix - suffix));
    }

    // The keys both fields share: the actions panel, the settings, the selected row's shortcuts, and the open
    // actions panel's own keys. True when one of them took the key.
    private bool PanelKeys(KeyRoutedEventArgs e, bool control, TextBox field, bool multiline)
    {
        var alt = Down(VirtualKey.Menu);
        var shift = Down(VirtualKey.Shift);
        var press = PressOf(e, control, alt, shift, field, multiline);
        // AltGr arrives with Ctrl held: the character it types is the user's, not the actions panel's or the settings'.
        control = control && !FieldShortcuts.IsAltGr(press);
        if (control && e.Key == VirtualKey.K)
        {
            e.Handled = true;
            ToggleActions?.Invoke();
            return true;
        }
        if (control && (int)e.Key == CommaKey)
        {
            e.Handled = true;
            OpenSettings?.Invoke();
            return true;
        }
        if (FieldShortcuts.MayReachRow(press)
            && RowActionText.FromKey((int)e.Key, press.Control, shift, alt) is { } pressed
            && RowShortcut?.Invoke(pressed) == true)
        {
            e.Handled = true;
            _timing.Line("key name=row-shortcut");
            return true;
        }
        if (ActionsOpen?.Invoke() == true)
        {
            var panelKey = e.Key switch
            {
                VirtualKey.Up => Flash.Kit.Actions.PanelKeyName.Up,
                VirtualKey.Down => Flash.Kit.Actions.PanelKeyName.Down,
                VirtualKey.Enter => Flash.Kit.Actions.PanelKeyName.Enter,
                VirtualKey.Escape => Flash.Kit.Actions.PanelKeyName.Escape,
                VirtualKey.Back => Flash.Kit.Actions.PanelKeyName.Backspace,
                _ => Flash.Kit.Actions.PanelKeyName.Other,
            };
            if (panelKey != Flash.Kit.Actions.PanelKeyName.Other && ActionsKey?.Invoke(panelKey) == true)
            {
                e.Handled = true;
                return true;
            }
        }
        return false;
    }

    // The multiline field keeps its own editing keys (arrows, Tab, Backspace, Shift+Enter's new line); Enter runs
    // the first row, and Esc clears the text before it leaves the scope, as in the search field. The surface sees
    // every key first, wherever its focus is; an open drop-down keeps its own keys (Esc closes it, Enter chooses).
    private void OnMultilineKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_multiline.PickerOpen)
        {
            return;
        }
        var control = Down(VirtualKey.Control);
        if (PanelKeys(e, control, _multiline.Editor, multiline: true) || _session is not { } session)
        {
            return;
        }
        var key = e.Key switch
        {
            VirtualKey.Enter => MultilineKeyName.Enter,
            VirtualKey.Escape => MultilineKeyName.Escape,
            _ => MultilineKeyName.Other,
        };
        if (key == MultilineKeyName.Other)
        {
            return;
        }
        var shift = Down(VirtualKey.Shift);
        var alt = Down(VirtualKey.Menu);
        var name = key == MultilineKeyName.Enter ? "enter" : "esc";
        var action = MultilineKeys.Decide(key, shift, control, alt, session.Composing);
        switch (action)
        {
            case MultilineKeyAction.Submit:
            case MultilineKeyAction.SubmitAlternate:
                e.Handled = true;
                _timing.Line($"key name={name}");
                // The first row is the result; a block still on its way is waited for, as in the list.
                session.Select(0);
                session.Activate(action == MultilineKeyAction.SubmitAlternate ? Pick.Alternate : Pick.Primary);
                break;
            case MultilineKeyAction.Escape:
                e.Handled = true;
                _timing.Line($"key name={name}");
                if (_multiline.Editor.Text.Length > 0)
                {
                    _multiline.Editor.Text = "";
                    _ = _multiline.FocusEditor();
                }
                else
                {
                    _ = session.Escape();
                }
                break;
            default:
                _timing.Line(session.Composing ? $"key name={name} to=ime" : $"key name={name} to=field");
                break;
        }
    }

    private void OnQueryKeyDown(object sender, KeyRoutedEventArgs e)
    {
        var control = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);
        if (PanelKeys(e, control, Query, multiline: false) || MediaKey(e, control))
        {
            return;
        }
        if (_session is { } session && !session.Composing && Query.Text.Length == 0)
        {
            // Tab on the empty root query opens the clipboard history; Backspace on the empty field leaves it,
            // closing a document drawn over the scope first so a list page under it keeps its scope.
            var backspace = e.Key == VirtualKey.Back
                && (_pageNavigator?.BackspaceOnEmpty() ?? session.BackspaceOnEmpty());
            if ((e.Key == VirtualKey.Tab && session.Tab()) || backspace)
            {
                e.Handled = true;
                _timing.Line($"key name={(e.Key == VirtualKey.Tab ? "tab" : "backspace")}");
                return;
            }
        }
        if (GridArrow(e.Key, control))
        {
            e.Handled = true;
            return;
        }
        var name = e.Key switch
        {
            VirtualKey.Escape => "esc",
            VirtualKey.Enter => "enter",
            VirtualKey.Up => "up",
            VirtualKey.Down => "down",
            _ => null,
        };
        // During a composition Enter commits it and Esc cancels it in the input method; taken here they
        // would open a row or hide the panel instead.
        if (name is null)
        {
            return;
        }
        if (_session?.Composing == true)
        {
            _timing.Line($"key name={name} to=ime");
            return;
        }
        e.Handled = true;
        _timing.Line($"key name={name}");
        switch (e.Key)
        {
            case VirtualKey.Escape:
                if (_pluginPage is { IsOpen: true })
                {
                    _ = _pageNavigator?.Escape();
                    break;
                }
                if (_store is { IsDetailOpen: true } openStore && _session is { Scope: SearchScope.Store or SearchScope.StoreSource })
                {
                    _ = openStore.Escape();
                    break;
                }
                // In a non-root scope Esc first clears the text, then goes back to the root.
                if (_session is { InScope: true } inScope)
                {
                    if (Query.Text.Length > 0)
                    {
                        Query.Text = "";
                    }
                    else
                    {
                        _ = inScope.Escape();
                    }
                    break;
                }
                _controller?.Hide(HideReason.Escape);
                break;
            case VirtualKey.Up:
                _session?.MoveUp();
                Announce();
                break;
            case VirtualKey.Down:
                _session?.MoveDown();
                Announce();
                break;
            default:
                // Ctrl as Windows saw it when this Enter arrived, not as it is by the time this runs.
                var ctrl = InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(CoreVirtualKeyStates.Down);
                _session?.Activate(ctrl ? Pick.Alternate : Pick.Primary);
                break;
        }
    }

    // Left and Right step through a plugin grid only when the caret could not move that way (empty field,
    // caret at that end, nothing selected); with a modifier, a composition, the actions panel or a pushed
    // page they stay the field's, so text editing never changes. The field keeps focus either way.
    private bool GridArrow(VirtualKey key, bool control)
    {
        if ((key != VirtualKey.Left && key != VirtualKey.Right)
            || _session is not { Grid: not null, Composing: false } session
            || control
            || InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift).HasFlag(CoreVirtualKeyStates.Down)
            || InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Menu).HasFlag(CoreVirtualKeyStates.Down)
            || ActionsOpen?.Invoke() == true
            || _pluginPage is { IsOpen: true })
        {
            return false;
        }
        var move = key == VirtualKey.Left ? GridMove.Left : GridMove.Right;
        if (!GridKeys.MovesCell(move, Query.Text.Length, Query.SelectionStart, Query.SelectionLength))
        {
            return false;
        }
        _ = move == GridMove.Left ? session.MoveLeft() : session.MoveRight();
        _timing.Line($"key name={(move == GridMove.Left ? "left" : "right")}");
        Announce();
        return true;
    }

    // The monitor is chosen once per show, under the cursor; a later scale change keeps it.
    private void Place(PanelContent content)
    {
        _ = PInvoke.GetCursorPos(out var cursor);
        _placedAt = cursor;
        _content = content;
        Apply();
    }

    /// <summary>Updates the user <c>[ui] window_size</c> multiplier and resizes the panel when changed.</summary>
    internal void SetWindowSize(LauncherWindowSize size)
    {
        if (_windowSize == size)
        {
            return;
        }
        _windowSize = size;
        Apply();
    }

    private void Apply()
    {
        _windowPreset = _session?.ActiveWindowPreset ?? WindowPreset.Default;
        var area = DisplayArea.GetFromPoint(new PointInt32(_placedAt.X, _placedAt.Y), DisplayAreaFallback.Nearest).WorkArea;
        var frame = PanelFrame.ComputeResponsive(
            new MonitorArea(new PixelRect(area.X, area.Y, area.Width, area.Height), TargetScale()),
            _content,
            _windowSize,
            _windowPreset);
        AppWindow.MoveAndResize(new RectInt32(frame.X, frame.Y, frame.Width, frame.Height));
    }

    // Without border and title bar the presenter still keeps WS_DLGFRAME on the window, and puts it
    // back when it moves the window: a 3 px frame around the client that DWM draws light grey, so the
    // panel showed a border the design does not have and its content was 6 px short both ways. A
    // subclass answers WM_NCCALCSIZE with the whole window as the client, so no frame is left to draw.
    private unsafe void RemoveFrame()
    {
        if (!PInvoke.SetWindowSubclass(_hwnd, &WholeWindowIsClient, FrameSubclassId, 0))
        {
            AppLog.Warn("window frame subclass not installed");
            return;
        }
        // The new client size applies once the frame is recalculated.
        _ = PInvoke.SetWindowPos(_hwnd, HWND.Null, 0, 0, 0, 0,
            SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOZORDER | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_FRAMECHANGED);
    }

    private const nuint FrameSubclassId = 1;

    // Returning 0 for a sizing pass leaves the proposed window rectangle as the client rectangle.
    [System.Runtime.InteropServices.UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static LRESULT WholeWindowIsClient(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam, nuint id, nuint data) =>
        msg == PInvoke.WM_NCCALCSIZE && wParam.Value != 0 ? new LRESULT(0) : PInvoke.DefSubclassProc(hwnd, msg, wParam, lParam);

    // The scale of the monitor the panel goes to. XamlRoot's scale is that of the monitor the window is
    // on now, which is another one when the cursor moved to a monitor of a different scale.
    private unsafe double TargetScale()
    {
        // A one-pixel rectangle at the cursor: the monitor holding it, or the nearest, as DisplayArea picks.
        var at = new RECT { left = _placedAt.X, top = _placedAt.Y, right = _placedAt.X + 1, bottom = _placedAt.Y + 1 };
        var monitor = PInvoke.MonitorFromRect(&at, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        if (PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0)
        {
            return dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI;
        }
        return PInvoke.GetDpiForWindow(_hwnd) / (double)PInvoke.USER_DEFAULT_SCREEN_DPI;
    }

    /// <summary>The largest scale of any monitor now attached, so icons are drawn big enough for all.</summary>
    internal static unsafe double LargestScale()
    {
        // The display list is walked with the Win32 enumeration: the projected DisplayArea list did not
        // cast under NativeAOT (InvalidCastException at start-up).
        var largest = 1.0;
        _ = PInvoke.EnumDisplayMonitors(HDC.Null, null, &OnMonitor, (LPARAM)(nint)(&largest));
        return largest;
    }

    [System.Runtime.InteropServices.UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvStdcall)])]
    private static unsafe BOOL OnMonitor(HMONITOR monitor, HDC dc, RECT* bounds, LPARAM state)
    {
        var largest = (double*)(nint)state.Value;
        if (PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded && dpi != 0)
        {
            *largest = Math.Max(*largest, dpi / (double)PInvoke.USER_DEFAULT_SCREEN_DPI);
        }
        return true;
    }

    private void OnXamlRootChanged(XamlRoot sender, XamlRootChangedEventArgs args)
    {
        // Only a scale change re-sizes: the frame's own move raises Changed too.
        if (sender.RasterizationScale == _seenScale)
        {
            return;
        }
        _seenScale = sender.RasterizationScale;
        Apply();
    }

    private unsafe void SetWindowAttributes()
    {
        // No border drawn by Windows: the colour constant suppresses it, so no colour that is not a token
        // appears around the panel.
        uint none = PInvoke.DWMWA_COLOR_NONE;
        _ = PInvoke.DwmSetWindowAttribute(_hwnd, DWMWINDOWATTRIBUTE.DWMWA_BORDER_COLOR, &none, sizeof(uint));
        var round = DWM_WINDOW_CORNER_PREFERENCE.DWMWCP_ROUND;
        _ = PInvoke.DwmSetWindowAttribute(_hwnd, DWMWINDOWATTRIBUTE.DWMWA_WINDOW_CORNER_PREFERENCE, &round, sizeof(DWM_WINDOW_CORNER_PREFERENCE));
    }

    private unsafe void Cloak(bool cloaked)
    {
        BOOL value = cloaked;
        var hr = PInvoke.DwmSetWindowAttribute(_hwnd, DWMWINDOWATTRIBUTE.DWMWA_CLOAK, &value, (uint)sizeof(BOOL));
        if (hr.Failed)
        {
            AppLog.Warn($"cloak hr=0x{hr.Value:X8}");
        }
    }

    /// <summary>The display refresh rate the compositor reports, 0 when unknown.</summary>
    internal static unsafe double RefreshRate()
    {
        var info = new DWM_TIMING_INFO { cbSize = (uint)sizeof(DWM_TIMING_INFO) };
        if (PInvoke.DwmGetCompositionTimingInfo(HWND.Null, &info).Failed || info.rateRefresh.uiDenominator == 0)
        {
            return 0;
        }
        return (double)info.rateRefresh.uiNumerator / info.rateRefresh.uiDenominator;
    }

    // The next vertical blank at or after the uncloak, from the global composition timing.
    private static unsafe long NextVBlank(long after)
    {
        var info = new DWM_TIMING_INFO { cbSize = (uint)sizeof(DWM_TIMING_INFO) };
        if (PInvoke.DwmGetCompositionTimingInfo(HWND.Null, &info).Failed || info.qpcRefreshPeriod == 0)
        {
            return 0;
        }
        var vblank = (long)info.qpcVBlank;
        var period = (long)info.qpcRefreshPeriod;
        while (vblank < after)
        {
            vblank += period;
        }
        return vblank;
    }

    private void OnFirstRendering(object? sender, object e)
    {
        // A subscribed handler makes XAML render every frame, so it is removed in its first call.
        CompositionTarget.Rendering -= OnFirstRendering;
        if (_stamp is { } s)
        {
            s.Rendering = TimingProbe.Now();
            Finish(s);
        }
    }

    private void OnFirstRendered(object? sender, RenderedEventArgs e)
    {
        CompositionTarget.Rendered -= OnFirstRendered;
        if (_stamp is { } s)
        {
            s.Rendered = TimingProbe.Now();
            Finish(s);
        }
    }

    private void Finish(ShowStamp s)
    {
        if (s.Rendering == 0 || s.Rendered == 0)
        {
            return;
        }
        _stamp = null;
        _timing.Line($"show t_handler={s.Handler} t_shown={s.Shown} t_frame={s.Rendered} src=rendered t_rendering={s.Rendering} t_rendered={s.Rendered} t_vblank={s.VBlank} t_front={s.Front} t_focus={s.Focus} t_activated={s.Activated}");
        _timing.Line($"show-work ns={(s.Shown - s.Handler) * 1_000_000_000 / TimingProbe.Frequency}");
        if (_timing.IsOn)
        {
            // Tells managed-heap growth apart from native growth when the private bytes rise over many shows.
            _timing.Line($"mem heap={GC.GetTotalMemory(false)} committed={GC.GetGCMemoryInfo().TotalCommittedBytes} gen0={GC.CollectionCount(0)} gen1={GC.CollectionCount(1)} gen2={GC.CollectionCount(2)}");
        }
    }

    // ThemeSettings raises Changed on a thread its page does not name; the panel state is the UI thread's.
    private sealed class HighContrastSource : IHighContrastSettings
    {
        private readonly ThemeSettings _settings;

        public HighContrastSource(ThemeSettings settings, Microsoft.UI.Dispatching.DispatcherQueue queue)
        {
            _settings = settings;
            _settings.Changed += (_, _) => _ = queue.TryEnqueue(() => Changed?.Invoke(this, EventArgs.Empty));
        }

        public bool HighContrast => _settings.HighContrast;

        public event EventHandler? Changed;
    }

    // Stamped on the first frame after the refill, not when the block arrives: typing-to-rows is what
    // the user sees, and the list's layout and paint are part of that cost.
    private sealed class RowsStamp(ulong queryNo, long text)
    {
        public EventHandler<RenderedEventArgs> Handler(TimingProbe timing)
        {
            EventHandler<RenderedEventArgs>? handler = null;
            handler = (_, _) =>
            {
                CompositionTarget.Rendered -= handler;
                timing.Line($"rows query_no={queryNo} t_text={text} t_frame={TimingProbe.Now()}");
            };
            return handler;
        }
    }

    private sealed class ShowStamp(long handler)
    {
        public long Handler { get; } = handler;
        public long Shown { get; set; }
        public long Rendering { get; set; }
        public long Rendered { get; set; }
        public long VBlank { get; set; }
        public long Front { get; set; }
        public long Focus { get; set; }
        public long Activated { get; set; }
    }
}

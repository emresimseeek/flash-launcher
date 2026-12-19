using Flash.App.Look;
using Flash.Kit.Icons;
using Flash.Kit.Settings;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Flash.App.Settings;

/// <summary>
/// The settings window, created on first open and kept until Flash quits: closing it hides it and drops
/// its page and every page model, and the next open shows the same window again, because WinUI keeps
/// part of every destroyed window's memory. Its floating sidebar is built from the page registry, one
/// item per entry under its group's label, so the window never names a page; each page's view and model
/// come from its entry. The detail header steps back and forward through the pages shown, as the Mac's
/// does. A sheet opens over the page, one at a time in the whole app.
/// </summary>
internal sealed partial class SettingsWindow : Window
{
    private readonly SettingsModel _model;
    private readonly SheetGate _sheets;
    private readonly SettingsPageHost _host;
    private readonly List<(SettingsPageEntry Entry, ListViewItem Item)> _items = [];
    private readonly SettingsHistory _history = new();
    private readonly Func<string, Symbol?> _symbolOf;
    private readonly Microsoft.UI.System.ThemeSettings _contrast;
    private bool _currentPageAvailableWithoutCore;
    private bool _building;
    private bool _quitting;

    private bool IsPageHostEnabled => !_host.CoreMissing || _currentPageAvailableWithoutCore;

    private string InitialPageId =>
        _host.CoreMissing
            ? (_model.Entries.FirstOrDefault(e => e.AvailableWithoutCore)?.Id ?? _model.Initial.Id)
            : _model.Initial.Id;
    private bool _isCenteredPage = true;

    /// <summary>Raised when the window was destroyed, which only quitting does; the owner drops it.</summary>
    public event Action? Gone;

    /// <summary>Raised on deactivation, a page change or close: a recording in progress is cancelled.</summary>
    public event Action? CancelRecording;

    /// <summary>Raised on each activation: the login state is read again.</summary>
    public event Action? Reactivated;

    public SettingsWindow(SettingsModel model, SheetGate sheets, bool coreMissing, Func<string, Symbol?> symbolOf, IAnnouncerHost announcer)
    {
        _model = model;
        _sheets = sheets;
        InitializeComponent();
        _host = new SettingsPageHost(sheets, coreMissing, OpenSheet, CloseSheet, announcer.Announce, id => ShowPage(id));
        _ = WindowGlue.Apply(this, TitleBarArea, SettingsLayout.Width, SettingsLayout.Height, resizable: true);
        SystemBackdrop = NewMica();
        _contrast = Microsoft.UI.System.ThemeSettings.CreateForWindowId(AppWindow.Id);
        _contrast.Changed += OnContrastChanged;
        ApplyGlass();
        LayOutChrome();
        Sheet.Padding = new Thickness(SettingsLayout.SheetPadding);
        Sheet.BorderThickness = new Thickness(SettingsLayout.Border);
        CoreLine.Text = SettingErrors.NoCoreText;
        CoreLine.Visibility = coreMissing ? Visibility.Visible : Visibility.Collapsed;
        CoreLine.Margin = new Thickness(SettingsLayout.PageInset, 0, SettingsLayout.PageInset, SettingsLayout.HeadingGap);
        Root.Loaded += (_, _) =>
        {
            FitTitleBar();
            // The card veil is kept by XAML root, which exists only once the window's content is loaded.
            ApplyGlass();
        };
        DetailHeader.SizeChanged += (_, _) => FitTitleBar();
        _symbolOf = symbolOf;
        BuildSidebar(symbolOf);
        WireSidebarSearch();
        Pages.SelectionChanged += (_, _) =>
        {
            if (!_building && EntryOf(Pages.SelectedItem) is { } entry)
            {
                Show(entry);
            }
        };
        _history.Changed += UpdateNavigation;
        BackButton.Click += (_, _) => GoBack();
        ForwardButton.Click += (_, _) => GoForward();
        WireAccountCard();
        Root.KeyDown += OnKeyDown;
        Activated += (_, e) =>
        {
            if (e.WindowActivationState == WindowActivationState.Deactivated)
            {
                CancelRecording?.Invoke();
            }
            else
            {
                Reactivated?.Invoke();
            }
        };
        // The close button, Alt+F4 and WM_CLOSE hide the window as Ctrl+W does; only quitting lets it go.
        AppWindow.Closing += (_, e) =>
        {
            if (!_quitting)
            {
                e.Cancel = true;
                HideWindow();
            }
        };
        Closed += (_, _) =>
        {
            _contrast.Changed -= OnContrastChanged;
            CancelRecording?.Invoke();
            CloseSheet();
            _model.Close();
            PageHost.Content = null;
            Gone?.Invoke();
        };
        ShowPage(InitialPageId);
    }

    /// <summary>Whether the window is on screen; false while it is hidden between opens.</summary>
    public bool IsShown => AppWindow.IsVisible;

    /// <summary>Hides the window: a recording is cancelled, a sheet closed, and the page and every page
    /// model are dropped, so a hidden window holds no page state and reads nothing.</summary>
    public void HideWindow()
    {
        if (!AppWindow.IsVisible)
        {
            return;
        }
        CancelRecording?.Invoke();
        CloseSheet();
        _model.Close();
        PageHost.Content = null;
        if (SidebarSearch.Text.Length > 0)
        {
            SidebarSearch.Text = "";
        }
        // A reopen starts where the last page was, with no steps behind or ahead of it.
        _history.Reset();
        AppWindow.Hide();
        // The Mica controller keeps its composition surfaces while the window is only hidden; a reopen makes a new one.
        SystemBackdrop = null;
        // Dropped XAML page RCWs are small on the managed heap (~30 KB) so the GC does not notice the
        // native WinUI visual-tree memory they pin; trigger a non-blocking collection after hiding.
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Forced, blocking: false);
    }

    /// <summary>Shows the hidden window again, at <paramref name="target"/> or else at the last page, built
    /// fresh as a first open builds it. The caller activates it.</summary>
    public void ShowAgain(SettingsTarget? target)
    {
        if (target is null || !OpenAt(target))
        {
            ShowPage(InitialPageId);
        }
        SystemBackdrop ??= NewMica();
        AppWindow.Show();
        // A window closed from its taskbar button while minimized would come back minimized.
        if (AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
        {
            presenter.Restore(true);
        }
        // The element that had the keyboard focus went with the dropped page, and Ctrl+W is read from the
        // window's root: the selected sidebar item takes it. A target's page places its own focus.
        if (target is null && Pages.SelectedItem is ListViewItem selected)
        {
            _ = selected.Focus(FocusState.Programmatic);
        }
    }

    /// <summary>Sets the Mica veils and the card veil from the active theme's glass tokens; opaque in high contrast,
    /// where the system colours must win, and when the theme asks for a solid surface.</summary>
    public void ApplyGlass()
    {
        var theme = Flash.Kit.Look.ActiveTheme.Current;
        var veil = _contrast.HighContrast ? 1.0 : theme.Glass.MicaVeil;
        Veil.Opacity = veil;
        SidebarFill.Opacity = veil;
        SettingsUi.ApplyCardVeil(Root.XamlRoot, _contrast.HighContrast ? 1.0 : theme.CardVeil, PageHost);
    }

    // Mica Alt tints more strongly from the wallpaper, which suits a window whose content sits on one canvas.
    private static Microsoft.UI.Xaml.Media.MicaBackdrop NewMica() =>
        new() { Kind = Microsoft.UI.Composition.SystemBackdrops.MicaKind.BaseAlt };

    // ThemeSettings raises Changed off the UI thread.
    private void OnContrastChanged(Microsoft.UI.System.ThemeSettings sender, object args) =>
        _ = DispatcherQueue.TryEnqueue(ApplyGlass);

    /// <summary>Destroys the window for quitting; the close is not turned into a hide.</summary>
    public void CloseForQuit()
    {
        _quitting = true;
        Close();
    }

    /// <summary>The window root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => Root;

    /// <summary>The element announcements are raised from: a grid has no automation peer, the page list has one.</summary>
    public UIElement AnnouncerElement => Pages;

    /// <summary>A core settings section changed.</summary>
    public void OnSettingsChanged(string section) => _model.OnSettingsChanged(section);

    /// <summary>The Flash account changed: the account page reads it again, and the card follows while shown.</summary>
    public void OnAccountChanged()
    {
        _model.OnSettingsChanged(Flash.Kit.Settings.Pages.AccountPageModel.Section);
        if (AppWindow.IsVisible)
        {
            RefreshAccountCard();
        }
    }

    /// <summary>Shows a page at an item, for a row action that edits the item here. The page's model is
    /// told first, so the page opens the item's editor when it is built. False for a page the registry
    /// does not hold.</summary>
    public bool OpenAt(SettingsTarget target)
    {
        if (SidebarSearch.Text.Length > 0 && _items.FindIndex(i => i.Entry.Id == target.PageId) < 0)
        {
            SidebarSearch.Text = "";
        }
        var index = _items.FindIndex(i => i.Entry.Id == target.PageId);
        if (index < 0)
        {
            return false;
        }
        var item = _items[index].Item;
        // An open sheet may hold edits not saved yet; the window comes forward and keeps them.
        if (SheetLayer.Visibility == Visibility.Visible)
        {
            return true;
        }
        if (_model.Select(target.PageId) is ISettingsTargetPage page)
        {
            page.Focus(target);
        }
        if (ReferenceEquals(Pages.SelectedItem, item))
        {
            Show(_items[index].Entry);
        }
        else
        {
            Pages.SelectedItem = item;
        }
        return true;
    }

    // A page whose item is already selected raises no SelectionChanged, which a reopen meets: its
    // selection outlived the page it showed. An unknown id shows the first page.
    private void ShowPage(string id)
    {
        if (SidebarSearch.Text.Length > 0
            && _items.FindIndex(i => i.Entry.Id == id) < 0
            && _model.Entries.Any(e => e.Id == id && e.InSidebar))
        {
            SidebarSearch.Text = "";
        }
        var index = _items.FindIndex(i => i.Entry.Id == id);
        if (index < 0 && _model.Entries.FirstOrDefault(e => e.Id == id && !e.InSidebar) is { } offList)
        {
            // A page without a sidebar line (the account page): the list holds no selection while it shows, so
            // picking the page that was selected before raises a change again.
            _building = true;
            Pages.SelectedItem = null;
            _building = false;
            Show(offList);
            return;
        }
        index = Math.Max(0, index);
        var item = _items[index].Item;
        if (ReferenceEquals(Pages.SelectedItem, item))
        {
            Show(_items[index].Entry);
        }
        else
        {
            Pages.SelectedItem = item;
        }
    }

    // The caption buttons are drawn over the header's right end: its last column keeps their width free,
    // so the title never runs under them. On wide panes where the page's cards centre within ContentMaxWidth,
    // the header aligns its left rail with the cards directly below it.
    private void FitTitleBar()
    {
        var scale = Root.XamlRoot?.RasterizationScale ?? 1;
        CaptionColumn.Width = new GridLength(AppWindow.TitleBar.RightInset / scale);
        var leftInset = SettingsLayout.PageInset;
        if (_isCenteredPage && DetailHeader.ActualWidth > SettingsLayout.ContentMaxWidth + SettingsLayout.PageInset + SettingsLayout.PageInset)
        {
            leftInset = Math.Floor((DetailHeader.ActualWidth - SettingsLayout.ContentMaxWidth) / 2);
        }
        NavCapsule.Margin = new Thickness(leftInset, 0, SettingsLayout.HeaderGap, 0);
        CoreLine.Margin = new Thickness(leftInset, 0, leftInset, SettingsLayout.HeadingGap);
    }

    private void Show(SettingsPageEntry entry)
    {
        CancelRecording?.Invoke();
        CloseSheet();
        var model = _model.Select(entry.Id);
        _currentPageAvailableWithoutCore = entry.AvailableWithoutCore;
        PageHost.IsEnabled = IsPageHostEnabled;
        model.Reload();
        _history.Visit(entry.Id);
        PageTitle.Text = entry.Title;
        IconBadge.Paint(HeroBadge, BadgeTones.ForSettingsPage(entry.Id), _symbolOf(entry.SymbolName) ?? Symbol.Setting);
        RefreshAccountCard();
        PageNote.Text = entry.Description ?? "";
        PageNote.Visibility = entry.Description is null ? Visibility.Collapsed : Visibility.Visible;
        if (entry.CreateView(_host, model) is FrameworkElement view)
        {
            AutomationProperties.SetAutomationId(view, "flash.settings.page." + entry.Id);
            view.Margin = new Thickness(SettingsLayout.PageInset, SettingsLayout.PageTop, SettingsLayout.PageInset, SettingsLayout.PageInset);
            // Disabled sets the content's height to the viewport's; every other page keeps scrolling as a whole.
            var isSelfScrolling = entry.IsSelfScrolling;
            _isCenteredPage = !isSelfScrolling || (view is UserControl { Content: FrameworkElement inner } && !double.IsInfinity(inner.MaxWidth));
            FitTitleBar();
            // The cards keep a readable width and centre in a wide pane while filling the full column up to
            // ContentMaxWidth, so every non-self-scrolling page shares identical left/right margins; the
            // Plugins page's two columns take the whole pane.
            view.MaxWidth = isSelfScrolling ? double.PositiveInfinity : SettingsLayout.ContentMaxWidth;
            view.HorizontalAlignment = HorizontalAlignment.Stretch;
            PageHost.VerticalScrollBarVisibility = isSelfScrolling ? ScrollBarVisibility.Disabled : ScrollBarVisibility.Auto;
            PageHost.VerticalScrollMode = isSelfScrolling ? ScrollMode.Disabled : ScrollMode.Enabled;
            PageHost.Content = view;
            _ = PageHost.ChangeView(null, 0, null, disableAnimation: true);
        }
    }

    private bool OpenSheet(object content)
    {
        if (content is not UIElement element || !_sheets.TryOpen())
        {
            return false;
        }
        Sheet.Child = element;
        SheetLayer.Visibility = Visibility.Visible;
        // Disabled, not only unhittable, so the keyboard cannot reach the page behind the sheet either.
        PageHost.IsEnabled = false;
        Pages.IsEnabled = false;
        SidebarSearch.IsEnabled = false;
        AccountCard.IsEnabled = false;
        NavCapsule.IsHitTestVisible = false;
        return true;
    }

    private void CloseSheet()
    {
        if (SheetLayer.Visibility != Visibility.Visible)
        {
            return;
        }
        Sheet.Child = null;
        SheetLayer.Visibility = Visibility.Collapsed;
        PageHost.IsEnabled = IsPageHostEnabled;
        Pages.IsEnabled = true;
        SidebarSearch.IsEnabled = true;
        AccountCard.IsEnabled = true;
        NavCapsule.IsHitTestVisible = true;
        _sheets.Close();
    }

    private void OnKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e)
    {
        var ctrl = Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        if (ctrl && e.Key == VirtualKey.W)
        {
            e.Handled = true;
            HideWindow();
        }
        else if (e.Key == VirtualKey.Escape && SheetLayer.Visibility == Visibility.Visible)
        {
            e.Handled = true;
            CloseSheet();
        }
        else if (e.Key is VirtualKey.Left or VirtualKey.Right && SheetLayer.Visibility != Visibility.Visible
            && Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Menu).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down))
        {
            // Alt+Left and Alt+Right step through the pages shown, as a browser's history does.
            e.Handled = true;
            if (e.Key == VirtualKey.Left)
            {
                GoBack();
            }
            else
            {
                GoForward();
            }
        }
    }
}

/// <summary>Speaks a status through the window's automation peer.</summary>
internal interface IAnnouncerHost
{
    void Announce(string text);
}

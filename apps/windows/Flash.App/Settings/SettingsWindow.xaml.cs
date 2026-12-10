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
/// part of every destroyed window's memory. Its sidebar is built from the page registry, one item per
/// entry, so the window never names a page; each page's view and model come from its entry. A sheet
/// opens over the page, one at a time in the whole app.
/// </summary>
internal sealed partial class SettingsWindow : Window
{
    private readonly SettingsModel _model;
    private readonly SheetGate _sheets;
    private readonly SettingsPageHost _host;
    private readonly List<(SettingsPageEntry Entry, ListViewItem Item)> _items = [];
    private bool _building;
    private bool _quitting;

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
        _host = new SettingsPageHost(sheets, coreMissing, OpenSheet, CloseSheet, announcer.Announce);
        _ = WindowGlue.Apply(this, TitleBarArea, SettingsLayout.Width, SettingsLayout.Height, resizable: true);
        TitleText.Margin = new Thickness(Flash.Design.FlashTokens.Space.L, 0, 0, 0);
        Pages.Padding = new Thickness(SettingsLayout.SidebarPadding);
        Sheet.Padding = new Thickness(SettingsLayout.SheetPadding);
        Sheet.BorderThickness = new Thickness(SettingsLayout.Border);
        CoreLine.Text = SettingErrors.NoCoreText;
        CoreLine.Visibility = coreMissing ? Visibility.Visible : Visibility.Collapsed;
        CoreLine.Margin = new Thickness(SettingsLayout.PageInset, 0, SettingsLayout.PageInset, 0);
        // Without the core every control of every page is disabled; the line above them says why.
        PageHost.IsEnabled = !coreMissing;
        Root.Loaded += (_, _) => FitTitleBar();
        BuildSidebar(symbolOf);
        Pages.SelectionChanged += (_, _) =>
        {
            if (!_building && Pages.SelectedIndex >= 0 && Pages.SelectedIndex < _items.Count)
            {
                Show(_items[Pages.SelectedIndex].Entry);
            }
        };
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
            CancelRecording?.Invoke();
            CloseSheet();
            _model.Close();
            PageHost.Content = null;
            Gone?.Invoke();
        };
        ShowPage(_model.Initial.Id);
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
        AppWindow.Hide();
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
            ShowPage(_model.Initial.Id);
        }
        AppWindow.Show();
        // A window closed from its taskbar button while minimized would come back minimized.
        if (AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
        {
            presenter.Restore(true);
        }
        // The element that had the keyboard focus went with the dropped page, and Ctrl+W is read from the
        // window's root: the selected sidebar item takes it. A target's page places its own focus.
        if (target is null && Pages.SelectedIndex >= 0 && Pages.SelectedIndex < _items.Count)
        {
            _ = _items[Pages.SelectedIndex].Item.Focus(FocusState.Programmatic);
        }
    }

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

    /// <summary>Shows a page at an item, for a row action that edits the item here. The page's model is
    /// told first, so the page opens the item's editor when it is built. False for a page the registry
    /// does not hold.</summary>
    public bool OpenAt(SettingsTarget target)
    {
        var index = _items.FindIndex(i => i.Entry.Id == target.PageId);
        if (index < 0)
        {
            return false;
        }
        // An open sheet may hold edits not saved yet; the window comes forward and keeps them.
        if (SheetLayer.Visibility == Visibility.Visible)
        {
            return true;
        }
        if (_model.Select(target.PageId) is ISettingsTargetPage page)
        {
            page.Focus(target);
        }
        if (Pages.SelectedIndex == index)
        {
            Show(_items[index].Entry);
        }
        else
        {
            Pages.SelectedIndex = index;
        }
        return true;
    }

    // A page whose index is already selected raises no SelectionChanged, which a reopen meets: its
    // selection outlived the page it showed.
    private void ShowPage(string id)
    {
        var index = Math.Max(0, _items.FindIndex(i => i.Entry.Id == id));
        if (Pages.SelectedIndex == index)
        {
            Show(_items[index].Entry);
        }
        else
        {
            Pages.SelectedIndex = index;
        }
    }

    // The caption buttons are drawn over the content's top edge: the page starts below them.
    private void FitTitleBar()
    {
        var scale = Root.XamlRoot?.RasterizationScale ?? 1;
        var height = AppWindow.TitleBar.Height / scale;
        TitleBarArea.Height = height;
        ContentArea.Padding = new Thickness(0, height, 0, 0);
    }

    private void BuildSidebar(Func<string, Symbol?> symbolOf)
    {
        _building = true;
        foreach (var entry in _model.Entries)
        {
            var glyph = new SymbolIcon { Symbol = symbolOf(entry.SymbolName) ?? Symbol.Setting, Style = Flash.App.Settings.SettingsUi.StyleOf("SettingsTileGlyph") };
            var tile = new Border
            {
                Style = Flash.App.Settings.SettingsUi.StyleOf("SettingsTile"),
                Child = new Viewbox { Width = Flash.Design.FlashTokens.Font.Size.Keycap, Height = Flash.Design.FlashTokens.Font.Size.Keycap, Child = glyph },
            };
            AutomationProperties.SetAccessibilityView(tile, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
            var title = new TextBlock
            {
                Text = entry.Title,
                Style = Flash.App.Settings.SettingsUi.StyleOf("SettingsRowText"),
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(SettingsLayout.SidebarPadding, 0, 0, 0),
            };
            var content = new StackPanel { Orientation = Orientation.Horizontal, Padding = new Thickness(SettingsLayout.SidebarPadding, 0, SettingsLayout.SidebarPadding, 0) };
            content.Children.Add(tile);
            content.Children.Add(title);
            var item = new ListViewItem { Content = content };
            AutomationProperties.SetAutomationId(item, "flash.settings.sidebar." + entry.Id);
            AutomationProperties.SetName(item, entry.Title);
            Pages.Items.Add(item);
            _items.Add((entry, item));
        }
        _building = false;
    }

    private void Show(SettingsPageEntry entry)
    {
        CancelRecording?.Invoke();
        CloseSheet();
        var model = _model.Select(entry.Id);
        model.Reload();
        if (entry.CreateView(_host, model) is FrameworkElement view)
        {
            AutomationProperties.SetAutomationId(view, "flash.settings.page." + entry.Id);
            view.Margin = new Thickness(SettingsLayout.PageInset, 0, SettingsLayout.PageInset, SettingsLayout.PageInset);
            // Disabled sets the content's height to the viewport's; every other page keeps scrolling as a whole.
            var isSelfScrolling = entry.IsSelfScrolling;
            PageHost.VerticalScrollBarVisibility = isSelfScrolling ? ScrollBarVisibility.Disabled : ScrollBarVisibility.Auto;
            PageHost.VerticalScrollMode = isSelfScrolling ? ScrollMode.Disabled : ScrollMode.Enabled;
            PageHost.Content = view;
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
        PageHost.IsEnabled = !_host.CoreMissing;
        Pages.IsEnabled = true;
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
    }
}

/// <summary>Speaks a status through the window's automation peer.</summary>
internal interface IAnnouncerHost
{
    void Announce(string text);
}

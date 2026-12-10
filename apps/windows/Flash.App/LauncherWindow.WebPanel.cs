using Flash.App.Launcher;
using Flash.Core;
using Flash.Kit.WebPanel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

/// <summary>
/// The Mini Browser in the launcher, as on the Mac: the page replaces the rows at the browser size, its chrome
/// sits under the search row, the footer offers Open in Browser and the core's actions, and the keys are
/// Ctrl+L, Ctrl+[ and Ctrl+] (or Alt+Left and Alt+Right), Ctrl+R, Ctrl+plus, Ctrl+minus and Ctrl+0, Ctrl+Enter,
/// Ctrl+Shift+C, Ctrl+K and Esc, from the search field, the chrome or the page.
/// </summary>
public sealed partial class LauncherWindow
{
    private static readonly string[] _webAlternateCaps = ["Ctrl", "Enter"];
    private readonly WebPanelView _webView = new();
    private WebPanelController? _web;
    private MenuFlyout? _webActions;
    private TextBlock? _webHint;

    /// <summary>The panel's chrome, for the app's web view host.</summary>
    internal Border WebSlot => _webView.Slot;

    /// <summary>Connects the Mini Browser.</summary>
    internal void AttachWebPanel(WebPanelController panel)
    {
        _web = panel;
        panel.StateChanged += () =>
        {
            if (!panel.HasPresentation)
            {
                _webView.EndAddressEdit();
            }
            Render();
        };
        _webView.ActionRequested += panel.Perform;
        _webView.AddressSubmitted += text =>
        {
            _ = panel.Navigate(text);
            _ = FocusPageOrField();
        };
        _webView.AddressCancelled += () => _ = FocusPageOrField();
        _webView.Root.PreviewKeyDown += OnWebSurfaceKeyDown;
        panel.PageKey += OnPageKey;
    }

    // Keys pressed inside the page never reach this window: the WinUI web view keeps them in its own window and
    // forwards none. This handler sees only the chrome's address field; the page's launcher keys arrive as
    // messages from its key script instead (OnPageKey).
    private void OnWebSurfaceKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (_webView.IsEditingAddress && e.OriginalSource is TextBox)
        {
            return;
        }
        _ = WebKey(e, Down(VirtualKey.Control));
    }

    // The search field's keys while the page draws; true then, whatever the key. The page replaced the list, so no
    // key here may act on the list hidden under it: only the panel's own keys and Settings run, as on the Mac.
    private bool WebPanelQueryKey(KeyRoutedEventArgs e, bool control)
    {
        if (!WebPanelNow())
        {
            return false;
        }
        if (!WebKey(e, control) && WebPanelKeys.ReachesLauncher((int)e.Key, control))
        {
            _ = PanelKeys(e, control, Query, multiline: false);
        }
        return true;
    }

    // The same keys as from the search field, pressed while the page had them.
    private void OnPageKey(WebPageKey key)
    {
        if (_web is not { } web)
        {
            return;
        }
        _timing.Line("key name=web to=page");
        _ = key switch
        {
            WebPageKey.Escape => EscapeWeb(web),
            WebPageKey.OpenInBrowser => RunWeb(web, RowActionKind.OpenInBrowser),
            WebPageKey.Actions => ToggleWebActions(web),
            WebPageKey.Address => BeginWebAddress(web),
            WebPageKey.Reload => RunWeb(web, RowActionKind.WebReload),
            WebPageKey.Back => RunWeb(web, RowActionKind.WebBack),
            WebPageKey.Forward => RunWeb(web, RowActionKind.WebForward),
            WebPageKey.ZoomIn => Ran(web.ZoomIn),
            WebPageKey.ZoomOut => Ran(web.ZoomOut),
            WebPageKey.ZoomReset => Ran(web.ZoomReset),
            WebPageKey.CopyUrl => RunWeb(web, RowActionKind.CopyUrl),
            WebPageKey.Settings => Ran(() => OpenSettings?.Invoke()),
            _ => false,
        };
    }

    // The page takes the keys while it shows, as the Mac panel's web view becomes first responder; the search
    // field has them otherwise.
    private bool FocusPageOrField() =>
        _web is { IsShown: true } && _webActions is not { IsOpen: true } && !_webView.IsEditingAddress
            ? _webView.FocusPage()
            : Query.Focus(FocusState.Programmatic);

    // The page is up, or shows why it went away or was refused.
    private bool WebPanelNow() => _web is { HasPresentation: true };

    // Kept for the next show while it may be; the hide frees it otherwise.
    private void HideWebPanel()
    {
        _webActions?.Hide();
        _webView.EndAddressEdit();
        if (_web is { IsShown: true } shown)
        {
            shown.OnHide();
        }
        else if (_web is { HasPresentation: true } gone)
        {
            gone.Free();
        }
    }

    private void ShowWebPanel() => _ = _web?.OnShow();

    private bool RenderWebPanel()
    {
        if (!WebPanelNow() || _web is not { } web)
        {
            if (_webHint is not null)
            {
                _webHint.Visibility = Visibility.Collapsed;
            }
            Query.IsReadOnly = false;
            return false;
        }
        // The page replaces whatever the scope drew, the PDF studio too, which keeps its document for later.
        UnhostPdfStudio(isLeavingScope: false);
        // Nothing typed may search the list hidden under the page.
        Query.IsReadOnly = true;
        _richUiHost.Clear();
        _heroBanner.Clear();
        SetHeroSlot(null);
        _gridHost.Reset();
        _pluginHost.Clear();
        if (!ReferenceEquals(PluginSurface.Child, _webView.Root))
        {
            PluginSurface.Child = _webView.Root;
        }
        _webView.Render(web);
        PluginSurface.Height = double.NaN;
        PluginSurface.VerticalAlignment = VerticalAlignment.Stretch;
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
        SearchHint.Visibility = Visibility.Collapsed;
        ShowWebFooter(web);
        Reframe(ContentNow());
        if (web.IsShown && _webActions is not { IsOpen: true } && !_webView.IsEditingAddress)
        {
            _ = _webView.FocusPage();
        }
        return true;
    }

    // Open in Browser is Ctrl+Enter; a refused page keeps it so its address can still open outside.
    private void ShowWebFooter(WebPanelController web)
    {
        Primary.Visibility = Visibility.Collapsed;
        var canOpen = web.CurrentUrl.Length > 0 && (web.IsShown || web.StatusMessage == WebPanelController.StatusWords.Refused);
        Alternate.Visibility = canOpen ? Visibility.Visible : Visibility.Collapsed;
        AlternateGap.Visibility = Visibility.Collapsed;
        AlternateLabel.Text = "Open in Browser";
        var hint = WebHint();
        hint.Text = web.KeyHint;
        hint.Visibility = hint.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        AutomationProperties.SetName(Alternate, "Open in Browser, Ctrl+Enter");
        if (!_alternateCaps.SequenceEqual(_webAlternateCaps))
        {
            _alternateCaps = _webAlternateCaps;
            AlternateCaps.Children.Clear();
            AlternateCaps.Children.Add(Flash.App.Settings.SettingsUi.Keycaps(_webAlternateCaps));
        }
    }

    // The Mac footer's leading line: the page's keys after the mark, clipped before the footer's buttons.
    private TextBlock WebHint()
    {
        if (_webHint is { } hint)
        {
            return hint;
        }
        hint = new TextBlock
        {
            FontSize = Flash.Design.FlashTokens.Font.Size.Footer,
            Foreground = Application.Current.Resources.TryGetValue("FlashTextSecondaryBrush", out var brush) ? brush as Microsoft.UI.Xaml.Media.Brush : null,
            TextTrimming = TextTrimming.CharacterEllipsis,
            TextWrapping = TextWrapping.NoWrap,
            VerticalAlignment = VerticalAlignment.Center,
            Margin = new Thickness(Flash.Design.FlashTokens.Space.S, 0, Flash.Design.FlashTokens.Space.M, 0),
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(hint, "flash.footer.leading");
        Grid.SetColumn(hint, 2);
        Footer.Children.Add(hint);
        _webHint = hint;
        return hint;
    }

    // The panel's keys from the search field or the chrome; the address field and the actions menu keep their own.
    private bool WebKey(KeyRoutedEventArgs e, bool control)
    {
        if (_web is not { } web || !WebPanelNow() || _session is { Composing: true })
        {
            return false;
        }
        var shift = Down(VirtualKey.Shift);
        var alt = Down(VirtualKey.Menu);
        var done = e.Key switch
        {
            VirtualKey.Escape when !control => EscapeWeb(web),
            VirtualKey.Enter when control => RunWeb(web, RowActionKind.OpenInBrowser),
            VirtualKey.K when control => ToggleWebActions(web),
            _ when !web.IsShown => false,
            VirtualKey.L when control => BeginWebAddress(web),
            VirtualKey.R when control => RunWeb(web, RowActionKind.WebReload),
            (VirtualKey)0xDB when control && !shift => RunWeb(web, RowActionKind.WebBack),
            (VirtualKey)0xDD when control && !shift => RunWeb(web, RowActionKind.WebForward),
            // The actions menu's own shortcuts on Windows, which the core names for these actions.
            VirtualKey.Left when alt && !control && !shift => RunWeb(web, RowActionKind.WebBack),
            VirtualKey.Right when alt && !control && !shift => RunWeb(web, RowActionKind.WebForward),
            VirtualKey.C when control && shift && !alt => RunWeb(web, RowActionKind.CopyUrl),
            (VirtualKey)0xBB or VirtualKey.Add when control => Ran(web.ZoomIn),
            (VirtualKey)0xBD or VirtualKey.Subtract when control => Ran(web.ZoomOut),
            VirtualKey.Number0 or VirtualKey.NumberPad0 when control => Ran(web.ZoomReset),
            _ => false,
        };
        if (done)
        {
            e.Handled = true;
            _timing.Line("key name=web");
        }
        return done;
    }

    private static bool Ran(Action step)
    {
        step();
        return true;
    }

    private static bool RunWeb(WebPanelController web, RowActionKind kind)
    {
        web.Perform(kind);
        return true;
    }

    private bool BeginWebAddress(WebPanelController web)
    {
        _webActions?.Hide();
        _webView.BeginAddressEdit(web.CurrentUrl);
        return true;
    }

    // Esc steps back one level: the actions menu, then the address field, then the page itself.
    private bool EscapeWeb(WebPanelController web)
    {
        if (_webActions is { IsOpen: true } open)
        {
            open.Hide();
            return true;
        }
        if (_webView.IsEditingAddress)
        {
            _webView.EndAddressEdit();
            _ = FocusPageOrField();
            return true;
        }
        web.Close();
        _ = Query.Focus(FocusState.Programmatic);
        return true;
    }

    // The core's actions for the page, in its order, under the footer's Actions button.
    private bool ToggleWebActions(WebPanelController web)
    {
        if (_webActions is { IsOpen: true } open)
        {
            open.Hide();
            return true;
        }
        if (!web.IsShown)
        {
            return true;
        }
        var menu = new MenuFlyout();
        foreach (var action in web.Actions())
        {
            var item = new MenuFlyoutItem { Text = action.Title };
            if (action.Shortcut is { } shortcut)
            {
                item.KeyboardAcceleratorTextOverride = string.Join("+", Flash.Kit.Actions.RowActionText.Keycaps(shortcut));
            }
            var kind = action.Kind;
            item.Click += (_, _) => web.Perform(kind);
            menu.Items.Add(item);
        }
        menu.Closed += (_, _) => _ = FocusPageOrField();
        _webActions = menu;
        menu.ShowAt(ActionsButton, new FlyoutShowOptions { Placement = FlyoutPlacementMode.TopEdgeAlignedRight });
        return true;
    }
}

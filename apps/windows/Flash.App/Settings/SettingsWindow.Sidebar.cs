using Flash.App.Look;
using Flash.Kit.Icons;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Settings;

/// <summary>The floating sidebar's lines and the detail header's back and forward capsule.</summary>
internal sealed partial class SettingsWindow
{
    // Offsets a Thickness carries, which XAML cannot take from a token.
    private void LayOutChrome()
    {
        var border = new Thickness(SettingsLayout.Border);
        Sidebar.Margin = new Thickness(SettingsLayout.SidebarInset, SettingsLayout.SidebarInset, 0, SettingsLayout.SidebarInset);
        SidebarFill.Margin = Sidebar.Margin;
        SidebarFill.Width = Sidebar.Width;
        Sidebar.BorderThickness = border;
        SidebarBody.Padding = new Thickness(SettingsLayout.SidebarPanePadding, 0, SettingsLayout.SidebarPanePadding, SettingsLayout.SidebarPanePadding);
        Brand.Height = SettingsLayout.BrandHeight;
        Brand.Spacing = SettingsLayout.BrandGap;
        Brand.Padding = new Thickness(SettingsLayout.ColumnGap, 0, SettingsLayout.ColumnGap, 0);
        SidebarSearchBox.Margin = new Thickness(0, 0, 0, SettingsLayout.AccountGap);
        SidebarSearch.BorderThickness = border;
        SidebarSearch.Padding = new Thickness(
            SettingsLayout.ColumnGap + Flash.Design.FlashTokens.Settings.SidebarGlyphSize + SettingsLayout.ControlGap,
            SettingsLayout.KeycapPadding,
            SettingsLayout.FieldPadding,
            SettingsLayout.KeycapPadding);
        SidebarSearchGlyph.Margin = new Thickness(SettingsLayout.ColumnGap, 0, 0, 0);
        AccountCard.BorderThickness = border;
        AccountCard.Padding = new Thickness(SettingsLayout.ColumnGap, 0, SettingsLayout.ColumnGap, 0);
        AccountCard.Margin = new Thickness(0, 0, 0, SettingsLayout.AccountGap);
        AccountText.Margin = new Thickness(SettingsLayout.BrandGap, 0, 0, 0);
        AvatarDisc.StrokeThickness = SettingsLayout.Border;
        Pages.Padding = new Thickness(0, 0, 0, SettingsLayout.SidebarPadding);
        SidebarEmpty.Margin = new Thickness(SettingsLayout.ColumnGap, SettingsLayout.PageTop, SettingsLayout.ColumnGap, 0);
        NavCapsule.BorderThickness = border;
        NavCapsule.Margin = new Thickness(SettingsLayout.PageInset, 0, SettingsLayout.HeaderGap, 0);
        BackButton.BorderThickness = border;
        ForwardButton.BorderThickness = border;
        HeroBadge.Margin = new Thickness(SettingsLayout.ControlGap, 0, 0, 0);
        HeaderText.Margin = new Thickness(Flash.Design.FlashTokens.Settings.HeroBadgeGap, 0, SettingsLayout.ControlGap, 0);
    }

    private void WireSidebarSearch()
    {
        SidebarSearch.TextChanged += (_, _) => RebuildSidebar(SidebarSearch.Text);
        SidebarSearch.KeyDown += (_, e) =>
        {
            if (e.Key == Windows.System.VirtualKey.Escape && SidebarSearch.Text.Length > 0)
            {
                e.Handled = true;
                SidebarSearch.Text = "";
            }
            else if (e.Key == Windows.System.VirtualKey.Enter && _items.Count > 0)
            {
                e.Handled = true;
                ShowPage(_items[0].Entry.Id);
            }
            else if (e.Key == Windows.System.VirtualKey.Down && _items.Count > 0)
            {
                e.Handled = true;
                _ = _items[0].Item.Focus(FocusState.Keyboard);
            }
        };
    }

    private void BuildSidebar(Func<string, Symbol?> symbolOf) => RebuildSidebar("", symbolOf);

    private void RebuildSidebar(string query, Func<string, Symbol?>? symbolOf = null)
    {
        var resolveSymbol = symbolOf ?? _symbolOf;
        var activeId = _model.Selected?.Id;
        _building = true;
        Pages.Items.Clear();
        _items.Clear();
        foreach (var slot in SettingsSidebarLayout.Filter(_model.Entries, query))
        {
            if (slot.Entry is { } entry)
            {
                var item = PageItem(entry, resolveSymbol);
                Pages.Items.Add(item);
                _items.Add((entry, item));
            }
            else
            {
                Pages.Items.Add(GroupItem(slot.Group));
            }
        }
        SidebarEmpty.Visibility = _items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        if (activeId is not null && _items.Find(i => i.Entry.Id == activeId) is { Item: { } current })
        {
            Pages.SelectedItem = current;
        }
        _building = false;
    }

    // A page's row as the Windows 11 Settings navigation lays it out, with the page's coloured icon badge in place
    // of the plain glyph, and the accent pill at the left edge when selected.
    private static ListViewItem PageItem(SettingsPageEntry entry, Func<string, Symbol?> symbolOf)
    {
        var tile = IconBadge.Create(Flash.Design.FlashTokens.Settings.SidebarIconSize, Flash.Design.FlashTokens.Radius.BadgeSmall,
            Flash.Design.FlashTokens.Settings.SidebarBadgeGlyph);
        IconBadge.Paint(tile, BadgeTones.ForSettingsPage(entry.Id), symbolOf(entry.SymbolName) ?? Symbol.Setting);
        var title = new TextBlock
        {
            Text = entry.Title,
            Style = SettingsUi.StyleOf("SettingsRowText"),
            VerticalAlignment = VerticalAlignment.Center,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        var content = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = SettingsLayout.ColumnGap,
            Padding = new Thickness(SettingsLayout.ColumnGap, 0, SettingsLayout.ColumnGap, 0),
        };
        content.Children.Add(tile);
        content.Children.Add(title);
        var item = new ListViewItem
        {
            Style = SettingsUi.StyleOf("SettingsNavItem"),
            Content = content,
            // The keyboard focus ring's width.
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        // Only show the focus ring on genuine keyboard navigation, never on pointer click or programmatic focus.
        item.GotFocus += (_, _) => _ = VisualStateManager.GoToState(item, item.FocusState == FocusState.Keyboard ? "KeyboardFocused" : "NoKeyboardFocus", false);
        item.LostFocus += (_, _) => _ = VisualStateManager.GoToState(item, "NoKeyboardFocus", false);
        AutomationProperties.SetAutomationId(item, "flash.settings.sidebar." + entry.Id);
        AutomationProperties.SetName(item, entry.Title);
        return item;
    }

    // A group's label: disabled, so it is never selected or focused, and raw to UI Automation, so the list's
    // items stay the pages alone.
    private static ListViewItem GroupItem(string group)
    {
        var label = new TextBlock
        {
            Text = group.ToUpperInvariant(),
            Style = SettingsUi.StyleOf("SettingsSidebarGroup"),
            Margin = new Thickness(SettingsLayout.ColumnGap, 0, SettingsLayout.ColumnGap, SettingsLayout.KeycapGap),
        };
        var item = new ListViewItem { Style = SettingsUi.StyleOf("SettingsSidebarHeaderItem"), Content = label, IsEnabled = false };
        AutomationProperties.SetAccessibilityView(item, AccessibilityView.Raw);
        return item;
    }

    // The card opens the account page. Drawing it reads the core's in-memory account snapshot only: no network
    // and no secret-store read, signed in or not.
    private void WireAccountCard()
    {
        if (_model.Entries.FirstOrDefault(e => e.HoldsAccount) is { } page)
        {
            AccountCard.Click += (_, _) => ShowPage(page.Id);
        }
        else
        {
            AccountCard.Visibility = Visibility.Collapsed;
        }
    }

    private void RefreshAccountCard()
    {
        if (AccountCard.Visibility != Visibility.Visible)
        {
            return;
        }
        var summary = _model.AccountSummary();
        AccountName.Text = summary.Title;
        AccountCaption.Text = summary.Caption;
        AvatarInitial.Text = summary.Initial ?? "";
        AvatarInitial.Visibility = summary.Initial is null ? Visibility.Collapsed : Visibility.Visible;
        AvatarGlyph.Visibility = summary.Initial is null ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(AccountCard, $"{summary.Title}, {summary.Caption}");
    }

    private SettingsPageEntry? EntryOf(object? item)
    {
        foreach (var (entry, row) in _items)
        {
            if (ReferenceEquals(row, item))
            {
                return entry;
            }
        }
        return null;
    }

    private void GoBack()
    {
        if (SheetLayer.Visibility != Visibility.Visible && _history.Back() is { } id)
        {
            ShowPage(id);
        }
    }

    private void GoForward()
    {
        if (SheetLayer.Visibility != Visibility.Visible && _history.Forward() is { } id)
        {
            ShowPage(id);
        }
    }

    private void UpdateNavigation()
    {
        BackButton.IsEnabled = _history.CanGoBack;
        ForwardButton.IsEnabled = _history.CanGoForward;
    }
}

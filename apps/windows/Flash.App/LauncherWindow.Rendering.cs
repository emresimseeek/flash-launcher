using Flash.App.Launcher;
using Flash.App.Look;
using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Win32;

namespace Flash.App;

public sealed partial class LauncherWindow
{
    // Held strongly by panel: a weak table keyed on a XAML wrapper loses it when the wrapper is collected,
    // and the chips would be rebuilt. The list's containers are few; the map is forgotten when it empties.
    private readonly Dictionary<StackPanel, BadgeChipRow> _chipRows = new();
    private readonly string _userHome = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
    private int _suppressedCalcRow = -1;
    private SearchScope _footerScope = SearchScope.Root;
    private string _footerPlugin = "";

    // A list index to its block row: the home's headers and hint have none.
    private int RowAt(int index)
    {
        if (index < 0 || index >= _items.Count)
        {
            return -1;
        }
        return _items[index].RowIndex;
    }

    private int ListIndexOf(int row)
    {
        if (_session is { IsHome: true } s)
        {
            return HomeLayout.ListIndexOf(s.HomeItems, row);
        }
        if (_session is { InPluginScope: true } ps && (ps.PluginItems.Count > 0 || ps.PluginHeroRow >= 0))
        {
            return PluginRichUiState.ListIndexOf(ps.PluginItems, row);
        }
        if (_suppressedCalcRow >= 0)
        {
            return row == _suppressedCalcRow ? -1 : row > _suppressedCalcRow ? row - 1 : row;
        }
        return row;
    }

    // What the panel will show now, which fixes its height.
    private PanelContent ContentNow()
    {
        if (_session is null)
        {
            return new PanelContent.SearchOnly();
        }
        if (_pluginPage is { IsOpen: true } || (_store is not null && _session.Scope == SearchScope.Store) || MultilineNow() || MediaControllerNow() || _session.InEmojiScope || WebPanelNow() || ConnectNow() || InlineAiNow())
        {
            return new PanelContent.Rows((int)FlashTokens.Launcher.MaxVisibleRows);
        }
        var view = _session.View;
        var empty = _session.Text.Trim().Length == 0;
        if (view == SessionView.Home)
        {
            var home = HomeLayout.Content(_session.HomeItems);
            return home with { Status = _model?.Current is not null };
        }
        if (view == SessionView.Rows)
        {
            // A dashboard's cards are taller than rows, so it takes the full panel like a page does; a
            // banner over a list or agenda takes its row slots above the rows it leaves.
            return _session.InPluginScope && _session.LayoutInfo.Kind == BlockLayoutKind.Dashboard
                ? new PanelContent.Rows((int)FlashTokens.Launcher.MaxVisibleRows)
                : new PanelContent.Rows(PluginHero.PanelRows(_session.Block!.Count, HasBanner()));
        }
        if (view is SessionView.NoResults or SessionView.ScopeEmpty || (empty && !_session.InClipboardScope && _model?.Current is not null))
        {
            return new PanelContent.Message();
        }
        if (view == SessionView.SearchOnly && WidgetsShownNow())
        {
            return new PanelContent.Rows(2);
        }
        return new PanelContent.SearchOnly();
    }

    private void Render()
    {
        // A hide that leaves the home is followed by the home prefetch in a later turn: drawing the empty
        // state in between shrank the hidden window, emptied the list, then grew and refilled both again,
        // and the next show paid for that churn with a late first frame. The show itself still renders.
        if (_session is null || (_keepingHome && _session.PrefetchHome && AfterReset is not null))
        {
            return;
        }
        var view = _session.View;
        var empty = _session.Text.Trim().Length == 0;
        var home = view == SessionView.Home;
        var scope = _session.InScope;
        if (_session.ScopeEntries != _scopeEntries)
        {
            _scopeEntries = _session.ScopeEntries;
            // Entering a scope or popping back from an instant scope keeps the search box synced to the session text.
            if (Query.Text != _session.Text)
            {
                ShowQueryText(_session.Text);
            }
            if (_session.Scope == SearchScope.Store)
            {
                _store?.Enter();
            }
        }
        UpdateScopeChrome();
        Header.Text = _session.InClipboardScope
            ? Flash.Kit.Clipboard.ClipboardScope.Header
            : _session.InPluginScope
                ? (_session.PluginTitle.Length > 0 ? _session.PluginTitle : _session.PluginId)
                : _session.InScope
                    ? ScopeIdentity.For(_session.Scope, _session.PluginTitle, _session.PluginId).Title
                    : _rootHeader;
        // The part carries the header's id and is what a screen reader names, so it follows the text.
        AutomationProperties.SetName(HeaderPart, Header.Text);
        // ScopeBackButton in the search bar provides a single consistent back affordance across all scopes.
        HeaderBack.Visibility = Visibility.Collapsed;
        var multiline = MultilineNow();
        var multilineAppeared = SetMultilineUp(multiline);

        if (RenderWebPanel())
        {
            HideWidgetStrip();
            return;
        }

        if (RenderInlineAi())
        {
            HideWidgetStrip();
            return;
        }

        if (_pluginPage is { IsOpen: true } openPage)
        {
            HideWidgetStrip();
            // The list's banner, footer and split pane stay alive under a surface that hides the list.
            _richUiHost.Clear();
            PluginSurface.Child = _pluginHost.Root;
            _pluginHost.RenderPage(
                openPage,
                pick =>
                {
                    if (openPage.ActivateAction(pick) is { } action)
                    {
                        _onPluginAction?.Invoke(action);
                    }
                },
                () => _ = _pageNavigator?.Escape());
            PluginSurface.Height = double.NaN;
            PluginSurface.VerticalAlignment = VerticalAlignment.Stretch;
            ListArea.Visibility = Visibility.Collapsed;
            PluginSurface.Visibility = Visibility.Visible;
            DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
            ShowSearchHint();
            ShowFooterWords(openPage.Actions);
            Reframe(ContentNow());
            return;
        }

        if (_store is not null && _session.Scope == SearchScope.Store)
        {
            _richUiHost.Clear();
            if (_session.Block is { } storeBlock && _shown.NeedsRefill(storeBlock))
            {
                _store.UpdateFromBlock(storeBlock, _session.Text, row =>
                    _itemKeyOf?.Invoke(storeBlock.QueryNo, storeBlock.BlockNo, (uint)row) ?? "");
            }
            PluginSurface.Child = _storeHost.Root;
            _storeHost.Render(_store, (idx, pick) =>
            {
                _session.Select(idx);
                _session.Activate(pick);
            });
            PluginSurface.Height = double.NaN;
            PluginSurface.VerticalAlignment = VerticalAlignment.Stretch;
            ListArea.Visibility = Visibility.Collapsed;
            PluginSurface.Visibility = Visibility.Visible;
            DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
            ShowSearchHint();
            ShowFooterWords(_session.SelectedActions());
            Reframe(ContentNow());
            return;
        }
        if (_store is { IsDetailOpen: true } && _session.Scope != SearchScope.Store)
        {
            _store.Reset();
        }
        if (RenderEmoji())
        {
            return;
        }

        if (RenderConnect())
        {
            return;
        }

        if (RenderMediaController())
        {
            return;
        }

        if (RenderPdfStudio())
        {
            return;
        }
        if (multiline)
        {
            RenderMultiline(multilineAppeared);
            return;
        }

        var usePluginLayout = view == SessionView.Rows
            && _session.InPluginScope
            && _session.LayoutInfo.Kind is BlockLayoutKind.Grid or BlockLayoutKind.Dashboard or BlockLayoutKind.Agenda;
        void PickRow(int idx)
        {
            _session.Select(idx);
            _session.Activate(Pick.Primary);
        }
        if (usePluginLayout)
        {
            HideWidgetStrip();
            _richUiHost.Clear();
            // The banner has one parent at a time: the agenda takes it from the list's slot.
            PluginHeroSlot.Child = null;
            PluginHeroSlot.Visibility = Visibility.Collapsed;
            if (_session.LayoutInfo.Kind is BlockLayoutKind.Grid or BlockLayoutKind.Dashboard)
            {
                _heroBanner.Clear();
                PluginSurface.Child = _gridHost.Root;
                _gridHost.Show(_session, PickRow);
            }
            else
            {
                _gridHost.Reset();
                PluginSurface.Child = _pluginHost.Root;
                _pluginHost.RenderBlockLayout(_session, _heroBanner, PickRow);
            }
            PluginSurface.Height = double.NaN;
            PluginSurface.VerticalAlignment = VerticalAlignment.Stretch;
            ListArea.Visibility = Visibility.Collapsed;
            PluginSurface.Visibility = Visibility.Visible;
            DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
            ShowSearchHint();
            ShowFooterWords(_session.SelectedActions());
            Reframe(ContentNow());
            return;
        }

        PluginSurface.Visibility = Visibility.Collapsed;
        _pluginHost.Clear();
        _gridHost.Reset();
        var listHero = ListHero() && _heroBanner.Show(_session, PickRow);
        if (!listHero)
        {
            _heroBanner.Clear();
        }
        var calcRow = CalcHeroRow(listHero);
        var wantSuppressedCalc = calcRow >= 0 && CalcHero.SuppressesRow(_session, calcRow) ? calcRow : -1;
        SetHeroSlot(listHero ? _heroBanner.Root : calcRow >= 0 ? _calcHero.Root : null);
        if (calcRow >= 0 && !_session.InScope)
        {
            Header.Text = "Calculator";
            AutomationProperties.SetName(HeaderPart, Header.Text);
        }

        EnsureSurfaces();
        var hasCustomEmpty = view == SessionView.ScopeEmpty
            && _session.InPluginScope
            && _session.RichUi.EmptyState is not null;
        var hasScopeEmpty = view == SessionView.ScopeEmpty && !hasCustomEmpty;
        if (hasScopeEmpty)
        {
            _scopeEmpty.Show(ScopeEmptyStates.For(
                _session.Scope,
                ClipboardOffLine?.Invoke(),
                _session.Text,
                _session.PluginTitle,
                _session.PluginId));
        }
        else
        {
            _scopeEmpty.Hide();
        }
        var status = view == SessionView.NoResults ? AppModel.NoResults
            : (view == SessionView.SearchOnly || home) && empty && !scope ? _model?.Current : null;
        var widgetsVisible = UpdateWidgetStrip(empty && !scope && view is SessionView.Home or SessionView.SearchOnly);
        var rows = view == SessionView.Rows || home;
        var any = rows || widgetsVisible || status is not null || hasCustomEmpty || hasScopeEmpty || (_session.InPluginScope && _session.RichUi.ShowsFilter);
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = ListArea.Visibility = any ? Visibility.Visible : Visibility.Collapsed;
        HeaderRow.Visibility = view == SessionView.Rows || hasCustomEmpty || (_session.InPluginScope && _session.RichUi.ShowsFilter)
            ? Visibility.Visible
            : Visibility.Collapsed;
        var showBody = rows || hasCustomEmpty || hasScopeEmpty;
        ListColumns.Visibility = showBody ? Visibility.Visible : Visibility.Collapsed;
        ListBodyRow.Height = showBody ? new GridLength(1, GridUnitType.Star) : GridLength.Auto;
        Results.Visibility = rows ? Visibility.Visible : Visibility.Collapsed;
        StatusRow.Visibility = status is null ? Visibility.Collapsed : Visibility.Visible;
        if (status is not null)
        {
            var danger = status.Tone == StatusTone.Danger;
            Status.Text = danger ? "" : status.Text;
            StatusDanger.Text = danger ? status.Text : "";
            Status.Visibility = danger ? Visibility.Collapsed : Visibility.Visible;
            StatusDanger.Visibility = danger ? Visibility.Visible : Visibility.Collapsed;
        }
        if (rows && _session.Block is { } block)
        {
            if (_shown.NeedsRefill(block) || _suppressedCalcRow != wantSuppressedCalc)
            {
                _suppressedCalcRow = wantSuppressedCalc;
                // One collection for the life of the window, replaced in bulk with a single Reset
                // notification so keystrokes never trigger per-row layout churn or object boxing.
                // With a hero the items leave its row out, even when that leaves none.
                var hasPluginSections = _session.InPluginScope && (_session.PluginItems.Count > 0 || listHero);
                _items.ReplaceAll(home
                    ? _session.HomeItems.Select(item => new DisplayLine(ItemFor(item)))
                    : hasPluginSections
                        ? _session.PluginItems.Select(item => new DisplayLine(PluginItemFor(item)))
                        : Enumerable.Range(0, block.Count)
                            .Where(i => i != wantSuppressedCalc)
                            .Select(i => new DisplayLine(i)));
                Results.Height = double.NaN;
                if (_timing.IsOn)
                {
                    var stamp = new RowsStamp(block.QueryNo, _textStamp);
                    CompositionTarget.Rendered += stamp.Handler(_timing);
                }
            }
            _echo = true;
            // A search link's rows show no armed row until the user moves, clicks or types.
            Results.SelectedIndex = _session.IsUnselected ? -1 : ListIndexOf(_session.Selection);
            _echo = false;
            // With the hero selected no list row is, and there is nothing to bring into view.
            if (Results.SelectedItem is { } selectedItem)
            {
                Results.ScrollIntoView(selectedItem);
            }
        }
        else
        {
            _suppressedCalcRow = -1;
            _shown.Clear();
            _items.ClearAll();
            _chipRows.Clear();
            _digitRows.Clear();
        }
        if (_session.InPluginScope)
        {
            _richUiHost.Apply(_session.RichUi, _session.Block?.Count ?? 0, _session.SplitDetailRuns, _session.PendingPluginFilter);
        }
        else
        {
            _richUiHost.Clear();
        }
        var actions = rows ? _session.SelectedActions() : Array.Empty<RowAction>();
        ApplySurfaces(calcRow, actions);
        ShowSearchHint();
        ShowFooterWords(actions);
        Reframe(ContentNow());
    }

    // Shows the Clipboard [Tab] hint only on an empty root search; hides immediately once the user types.
    private void ShowSearchHint()
    {
        var emptyQuery = string.IsNullOrEmpty(Query.Text) && (_session is null || string.IsNullOrEmpty(_session.Text));
        SearchHint.Visibility = _session is { InScope: false } && !_multilineUp && emptyQuery
            ? Visibility.Visible
            : Visibility.Collapsed;
        ShowKindFilter();
    }

    // Updates the top-left back pill, scope-specific placeholder, and bottom-left scope badge & title.
    private void UpdateScopeChrome()
    {
        var inScope = _session is { InScope: true } || _pluginPage is { IsOpen: true } || InlineAiNow();
        SearchMark.Visibility = inScope ? Visibility.Collapsed : Visibility.Visible;
        ScopeBackButton.Visibility = inScope ? Visibility.Visible : Visibility.Collapsed;
        if (_session is { InScope: true } s)
        {
            var identity = ScopeIdentity.For(s.Scope, s.PluginTitle, s.PluginId);
            Query.PlaceholderText = identity.Placeholder;
            FooterMark.Visibility = Visibility.Collapsed;
            FooterScope.Visibility = Visibility.Visible;
            if (_footerScope != s.Scope || !string.Equals(_footerPlugin, identity.Title, StringComparison.Ordinal))
            {
                _footerScope = s.Scope;
                _footerPlugin = identity.Title;
                FooterScopeTitle.Text = identity.Title;
                IconBadge.Paint(FooterScopeBadge, identity.Tone, SymbolNames.Of(identity.SymbolName) ?? Symbol.Go);
            }
            return;
        }
        Query.PlaceholderText = _rootPlaceholder;
        FooterMark.Visibility = Visibility.Visible;
        FooterScope.Visibility = Visibility.Collapsed;
        _footerScope = SearchScope.Root;
        _footerPlugin = "";
    }

    private void NavigateBackFromScope()
    {
        if (InlineAiNow())
        {
            CloseInlineAi(clearField: true);
        }
        else if (_pluginPage is { IsOpen: true })
        {
            _ = _pageNavigator?.Escape();
        }
        else if (_store is { IsDetailOpen: true })
        {
            _ = _store.Escape();
        }
        else if (_session is { InPluginPageScope: true })
        {
            _ = _session.LeavePluginPage();
        }
        else if (_session is { InScope: true })
        {
            _session.LeaveScope();
        }
        _ = Query.Focus(FocusState.Programmatic);
    }

    private void SetActionsPillActive(bool active)
    {
        if (active)
        {
            SetCtrlHeld(false);
        }
        ActionsButton.Style = SettingsUi.StyleOf(active ? "FooterButtonActiveStyle" : "FooterButtonStyle");
        ActionsLabel.FontWeight = new Windows.UI.Text.FontWeight(
            active ? FlashTokens.Font.Weight.Medium : FlashTokens.Font.Weight.Regular);
    }

    // A plugin list that asks for multiline input is drawn as the multiline surface, unless a pushed document
    // covers it. An empty block keeps it too: the plugin answered, only with no result yet. While an input method
    // composes, the field it composes in stays.
    private bool MultilineNow()
    {
        if (_session is not { } session)
        {
            return false;
        }
        var pageOpen = _pluginPage is { IsOpen: true };
        var wanted = MultilineSurfaceModel.Applies(session.InPluginScope, pageOpen, session.Block is not null, session.LayoutInfo);
        return MultilineSurfaceModel.Shown(wanted, _multilineUp, session.Composing, pageOpen);
    }

    // The one-line field keeps only the first line of a multi-line text. What it shows is remembered, so its change
    // event, raised later, does not search that line in place of the session's whole text.
    private void ShowQueryText(string text)
    {
        Query.Text = text;
        Query.SelectionStart = Query.Text.Length;
        _queryEcho.Wrote(text, Query.Text);
    }

    // The search field gives way to the plugin's name while the surface's own field takes the text, and comes
    // back with that text when the surface goes. True when the surface has just appeared.
    private bool SetMultilineUp(bool up)
    {
        if (up == _multilineUp)
        {
            return false;
        }
        _multilineUp = up;
        Query.Visibility = up ? Visibility.Collapsed : Visibility.Visible;
        SurfaceTitle.Visibility = up ? Visibility.Visible : Visibility.Collapsed;
        if (up)
        {
            return true;
        }
        var hadFocus = _multiline.HasFocusWithin();
        if (_session is { } session && Query.Text != session.Text)
        {
            // The session keeps the whole text: a pushed document or a block that stops asking for the surface
            // leaves the scope as it was, and the surface takes the text back whole when it returns.
            ShowQueryText(session.Text);
        }
        if (hadFocus)
        {
            _ = Query.Focus(FocusState.Programmatic);
        }
        return false;
    }

    private void RenderMultiline(bool appeared)
    {
        var session = _session!;
        _richUiHost.Clear();
        _heroBanner.Clear();
        PluginHeroSlot.Child = null;
        PluginHeroSlot.Visibility = Visibility.Collapsed;
        _gridHost.Reset();
        _pluginHost.Clear();
        SurfaceTitle.Text = session.PluginTitle;
        _multiline.NameFor(session.PluginTitle);
        // The field takes the session's text when it appears and when the scope starts again; otherwise it leads.
        var sync = appeared || _multilineEntries != session.ScopeEntries;
        _multilineEntries = session.ScopeEntries;
        _multiline.Show(MultilineSurfaceModel.From(session.AnsweredText, session.Block, session.RichUi, session.PendingPluginFilter), session.Text, sync);
        // Set only when it changes: setting a border's child again takes the field out of the tree and back, and
        // the field loses the focus with it.
        if (!ReferenceEquals(PluginSurface.Child, _multiline.Root))
        {
            PluginSurface.Child = _multiline.Root;
        }
        PluginSurface.Height = double.NaN;
        PluginSurface.VerticalAlignment = VerticalAlignment.Stretch;
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
        ShowSearchHint();
        ShowFooterWords(session.SelectedActions());
        Reframe(ContentNow());
        if (appeared && !_multiline.FocusEditor())
        {
            // The search field it replaces had the focus and is now collapsed; the new field may not be loaded yet.
            _multiline.FocusSoon();
        }
    }

    private IReadOnlyList<string> _alternateCaps = [];

    // The core's words for Enter and Ctrl+Enter on the selected row; a row it names nothing for shows no
    // primary action, as before its block arrived.
    private void ShowFooterWords(IReadOnlyList<RowAction> actions)
    {
        var words = FooterWords.From(actions, actions.Any(a => a.NamesFrontApp) ? FrontAppName() : null);
        Primary.Visibility = words.Enter is null ? Visibility.Collapsed : Visibility.Visible;
        PrimaryLabel.Text = words.Enter ?? "";
        var alternate = words.Alternate is not null && words.Enter is not null;
        Alternate.Visibility = AlternateGap.Visibility = alternate ? Visibility.Visible : Visibility.Collapsed;
        AlternateLabel.Text = words.Alternate ?? "";
        AutomationProperties.SetName(Alternate, words.Alternate is null ? "" : $"{words.Alternate}, {words.AlternateSpoken}");
        if (!_alternateCaps.SequenceEqual(words.AlternateKeycaps))
        {
            _alternateCaps = words.AlternateKeycaps;
            AlternateCaps.Children.Clear();
            AlternateCaps.Children.Add(Flash.App.Settings.SettingsUi.Keycaps(words.AlternateKeycaps));
        }
    }

    private uint _frontProcess;
    private nint _frontWindow;
    private bool _frontNameRead;
    private string? _frontName;

    /// <summary>The name of an app's process, or null; the app reads it from the catalog.</summary>
    internal Func<uint, string?>? NameOfProcess { get; set; }

    /// <summary>The app that was in front when the launcher showed, by name, or null. Read once per show
    /// and only when an entry may name it, so a show costs no process lookup.</summary>
    internal string? FrontAppName()
    {
        if (!_frontNameRead)
        {
            _frontNameRead = true;
            _frontName = _frontProcess == 0 ? null : NameOfProcess?.Invoke(_frontProcess);
        }
        return _frontName;
    }

    // Only the window's process is kept: its name is read when an entry needs it.
    private unsafe void RememberFront()
    {
        _frontNameRead = false;
        _frontName = null;
        _frontProcess = 0;
        _frontWindow = 0;
        var front = PInvoke.GetForegroundWindow();
        if (front.IsNull)
        {
            return;
        }
        uint process = 0;
        _ = PInvoke.GetWindowThreadProcessId(front, &process);
        _frontProcess = process == (uint)Environment.ProcessId ? 0 : process;
        _frontWindow = _frontProcess == 0 ? 0 : (nint)front.Value;
    }

    private static int ItemFor(HomeItem item) => item.Line switch
    {
        HomeLine.PinnedHeader => PinnedHeaderItem,
        HomeLine.RecentHeader => RecentHeaderItem,
        HomeLine.SuggestedHeader => SuggestedHeaderItem,
        HomeLine.Hint => HintItem,
        _ => item.Row,
    };

    private static int PluginItemFor(PluginListItem item) =>
        item.IsHeader ? PluginSectionHeaderBase - item.SectionIndex : item.Row;

    // A plugin list or agenda with a hero is shown as rows below its banner.
    private bool HasBanner() =>
        _session is { InPluginScope: true, View: SessionView.Rows, PluginHeroRow: >= 0 } s
            && s.LayoutInfo.Kind is BlockLayoutKind.List or BlockLayoutKind.Agenda;

    private bool ListHero() => HasBanner() && _session!.LayoutInfo.Kind == BlockLayoutKind.List;

    // A header or the hint in a row container: not selectable, not hit, its own height and text.
    private void FillLine(Microsoft.UI.Xaml.Controls.Primitives.SelectorItem container, Grid row, int item, int listIndex)
    {
        var pluginSection = item <= PluginSectionHeaderBase;
        var header = pluginSection || item is PinnedHeaderItem or RecentHeaderItem or SuggestedHeaderItem;
        var height = header ? FlashTokens.Launcher.SectionHeaderHeight : FlashTokens.Launcher.RowHeight;
        // A header that is not the first line has the section gap above it.
        var gap = header && listIndex > 0 ? FlashTokens.Launcher.SectionGap : 0;
        container.Margin = new Thickness(FlashTokens.Launcher.RowInset, gap, FlashTokens.Launcher.RowInset, 0);
        container.Height = height;
        container.MinHeight = height;
        container.IsHitTestVisible = false;
        row.Height = height;
        var text = pluginSection
            ? PluginSectionTitle(PluginSectionHeaderBase - item)
            : item switch
            {
                PinnedHeaderItem => HomeLayout.PinnedTitle,
                RecentHeaderItem => HomeLayout.RecentTitle,
                SuggestedHeaderItem => HomeLayout.SuggestedTitle,
                _ => HomeLayout.ColdStartHint,
            };
        AutomationProperties.SetName(container, text);
        row.Children[0].SetValue(FrameworkElement.WidthProperty, LauncherLayout.RowIconLeft);
        row.Children[2].SetValue(FrameworkElement.WidthProperty, LauncherLayout.RowIconToTitle);
        row.Children[1].SetValue(Image.SourceProperty, null);
        row.Children[1].Visibility = header ? Visibility.Collapsed : Visibility.Visible;
        row.Children[3].Visibility = Visibility.Collapsed;
        row.Children[4].Visibility = Visibility.Collapsed;
        row.Children[5].Visibility = Visibility.Collapsed;
        row.Children[6].Visibility = Visibility.Collapsed;
        row.Children[10].Visibility = Visibility.Collapsed;
        row.Children[11].Visibility = Visibility.Collapsed;
        HideDigit(row);
        _ = _digitRows.Remove(row);
        if (row.Children[8] is TextBlock title)
        {
            title.Text = header ? text : "";
            title.Visibility = header ? Visibility.Visible : Visibility.Collapsed;
            AutomationProperties.SetAutomationId(
                title,
                pluginSection
                    ? $"flash.header.plugin.{PluginSectionHeaderBase - item}"
                    : item switch
                    {
                        PinnedHeaderItem => "flash.header.pinned",
                        RecentHeaderItem => "flash.header.recent",
                        _ => "flash.header.suggested",
                    });
        }
        if (row.Children[9] is TextBlock hint)
        {
            hint.Text = header ? "" : text;
            hint.Visibility = header ? Visibility.Collapsed : Visibility.Visible;
        }
    }

    private string PluginSectionTitle(int sectionIndex) =>
        _session is { RichUi.Sections: { } sections } && sectionIndex >= 0 && sectionIndex < sections.Count
            ? sections[sectionIndex].Title
            : "";

    // Only realized rows copy their strings out of the block.
    private void OnContainerContentChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue)
        {
            if (args.ItemContainer?.ContentTemplateRoot is Grid recycled)
            {
                _ = _digitRows.Remove(recycled);
            }
            return;
        }
        if (args.Item is not DisplayLine displayLine || _session?.Block is not { } block || displayLine.RowIndex >= block.Count)
        {
            return;
        }
        var index = displayLine.RowIndex;
        // Pattern checks only: an explicit cast here threw InvalidCastException under NativeAOT.
        if (args.ItemContainer is not { } container)
        {
            return;
        }
        if (index < 0)
        {
            if (container.ContentTemplateRoot is Grid line && line.Children.Count == RowParts)
            {
                FillLine(container, line, index, args.ItemIndex);
            }
            args.Handled = true;
            return;
        }
        var record = block.Record(index);
        container.Margin = new Thickness(FlashTokens.Launcher.RowInset, 0, FlashTokens.Launcher.RowInset, 0);
        container.BorderThickness = new Thickness(0);
        container.Height = FlashTokens.Launcher.RowHeight;
        container.MinHeight = FlashTokens.Launcher.RowHeight;
        container.IsHitTestVisible = true;
        var badges = _session is { InPluginScope: true } ps ? ps.RichUi.BadgesByRow.GetValueOrDefault(index) : null;
        var chips = RowBadges.ChipsOf(badges);
        AutomationProperties.SetName(container, RowBadges.SpokenName(record.Title, chips));
        if (container.ContentTemplateRoot is Grid row && row.Children.Count == RowParts)
        {
            row.Height = FlashTokens.Launcher.RowHeight;
            row.Children[1].Visibility = Visibility.Visible;
            row.Children[3].Visibility = Visibility.Visible;
            row.Children[6].Visibility = Visibility.Visible;
            row.Children[8].Visibility = Visibility.Collapsed;
            row.Children[9].Visibility = Visibility.Collapsed;
            row.Children[0].SetValue(FrameworkElement.WidthProperty, LauncherLayout.RowIconLeft);
            row.Children[2].SetValue(FrameworkElement.WidthProperty, LauncherLayout.RowIconToTitle);
            row.Children[7].SetValue(FrameworkElement.WidthProperty, LauncherLayout.RowKindRight);
            // Set through the property, not a pattern on Image: the template's Image never surfaced as
            // that type under NativeAOT (nothing else constructs one), so the check was always false and
            // no row ever got its icon.
            // A row with an icon file (an app, a clip's thumbnail or source app) draws it; any other draws
            // its symbol in the same box.
            var isFileOrFolder = record.Kind is RecordKinds.File or RecordKinds.Folder;
            var icon = record.Kind == RecordKinds.Quicklink
                ? Icon(FaviconCache.KeyPrefix + record.Subtitle) ?? Icon(record.IconKey)
                : isFileOrFolder
                    ? IconFile(FileIconFor?.Invoke(record.IconKey, record.Kind == RecordKinds.Folder))
                    : Icon(record.IconKey);
            var symbol = icon is null && RowGlyphs.For(record.Kind, record.IconKey) is { } name ? SymbolNames.Of(name) : null;
            row.Children[1].SetValue(Image.SourceProperty, icon);
            row.Children[10].Visibility = symbol is null ? Visibility.Collapsed : Visibility.Visible;
            if (symbol is { } glyph && row.Children[10] is Border badge)
            {
                IconBadge.Paint(badge, BadgeTones.ForRow(record.Kind, record.IconKey), glyph);
            }
            var inFileInspector = _session is { } activeSession
                && Flash.Kit.Files.FilePreviewFormatter.IsFileInspectorScope(activeSession.Scope);
            var suppressKind = chips.Count > 0
                || (!RowAccessory.IsAccessory(record)
                    && ((_session?.InClipboardScope == true && record.Kind == RecordKinds.Clip)
                        || (inFileInspector && isFileOrFolder)));
            var subtitleText = RowSubtitle.Display(record, suppressForNarrowList: _isClipStudioShown, userHome: _userHome);
            var hasSubtitle = subtitleText.Length > 0;
            var rowWidth = Results.ActualWidth > 0
                ? Results.ActualWidth
                : _isStudioShown
                    ? Flash.Kit.Clipboard.ClipStudio.ListWidth(Panel.ActualWidth > 0 ? Panel.ActualWidth : FlashTokens.Launcher.Width)
                    : Panel.ActualWidth > 0 ? Panel.ActualWidth : FlashTokens.Launcher.Width;
            if (row.Children[3] is TextBlock title)
            {
                title.MaxWidth = RowSubtitle.TitleMaxWidth(rowWidth, hasSubtitle, hasKindLabel: !suppressKind);
                // The runs a recycled row already has are reused: a new run per piece on every
                // keystroke left native text objects behind until the next collection.
                var pieces = TitleRuns.Split(record.Title, record.Matches);
                var inlines = title.Inlines;
                while (inlines.Count > pieces.Count)
                {
                    inlines.RemoveAt(inlines.Count - 1);
                }
                for (var i = 0; i < pieces.Count; i++)
                {
                    if (i >= inlines.Count || inlines[i] is not Run piece)
                    {
                        piece = new Run();
                        inlines.Add(piece);
                    }
                    piece.Text = pieces[i].Text;
                    if (pieces[i].Matched)
                    {
                        piece.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Match);
                    }
                    else
                    {
                        piece.ClearValue(TextElement.FontWeightProperty);
                    }
                }
            }
            row.Children[4].Visibility = hasSubtitle ? Visibility.Visible : Visibility.Collapsed;
            if (row.Children[5] is TextBlock subtitle)
            {
                subtitle.Text = subtitleText;
                subtitle.Visibility = hasSubtitle ? Visibility.Visible : Visibility.Collapsed;
                subtitle.Margin = new Thickness(0, 0, FlashTokens.Space.M, 0);
            }
            if (row.Children[6] is TextBlock kind)
            {
                // A plugin row's chips take the kind's column, as a row's accessory replaces its kind on the Mac app.
                // Inside split-pane scopes, suppress the repetitive right-hand kind label so titles and subtitles
                // breathe in the left column.
                kind.Text = suppressKind ? "" : RowAccessory.Label(record);
                kind.Visibility = suppressKind ? Visibility.Collapsed : Visibility.Visible;
                if (!suppressKind && RowAccessory.IsAccessory(record))
                {
                    kind.TextTrimming = TextTrimming.CharacterEllipsis;
                    kind.MaxWidth = RowAccessory.MaxWidth(Results.ActualWidth);
                }
                else
                {
                    kind.ClearValue(FrameworkElement.MaxWidthProperty);
                }
            }
            if (row.Children[11] is StackPanel panel)
            {
                ShowChips(panel, chips);
            }
            _digitRows[row] = index;
            ShowDigit(row, index);
        }
        args.Handled = true;
    }

    // Most rows have no chips: collapsing the panel then is all a keystroke pays, and its chips wait hidden
    // for the next row that has some.
    private void ShowChips(StackPanel panel, IReadOnlyList<BadgeChip> chips)
    {
        if (chips.Count == 0)
        {
            panel.Visibility = Visibility.Collapsed;
            return;
        }
        if (!_chipRows.TryGetValue(panel, out var chipRow))
        {
            chipRow = new BadgeChipRow(panel);
            _chipRows.Add(panel, chipRow);
        }
        chipRow.Show(chips);
    }

    // A file not written yet leaves the slot empty at its token size; the next fill finds it.
    private BitmapImage? Icon(string key) => IconFile(_iconFor(key));

    // Decodes a cached icon PNG file at the row icon size and current display scale.
    private BitmapImage? IconFile(string? path)
    {
        if (string.IsNullOrEmpty(path))
        {
            return null;
        }
        var scale = Panel.XamlRoot?.RasterizationScale ?? 1.0;
        return _iconImages.Get(path, p =>
        {
            var image = new BitmapImage
            {
                DecodePixelWidth = (int)Math.Ceiling(FlashTokens.Launcher.RowIconSize * scale),
                UriSource = new Uri(p),
            };
            image.ImageFailed += (_, _) => _timing.Line("icon-image failed");
            return image;
        });
    }

    /// <summary>Updates realized file/folder rows once background shell icons finish rendering.</summary>
    internal void RefreshVisibleRowIcons()
    {
        if (_session?.Block is not { } block || Results.Visibility != Visibility.Visible)
        {
            return;
        }
        foreach (var (row, rowIndex) in _digitRows)
        {
            if (rowIndex < 0 || rowIndex >= block.Count || row.Children.Count != RowParts)
            {
                continue;
            }
            var record = block.Record(rowIndex);
            if (record.Kind is not (RecordKinds.File or RecordKinds.Folder))
            {
                continue;
            }
            var icon = IconFile(FileIconFor?.Invoke(record.IconKey, record.Kind == RecordKinds.Folder));
            if (icon is not null)
            {
                row.Children[1].SetValue(Image.SourceProperty, icon);
                row.Children[10].Visibility = Visibility.Collapsed;
            }
        }
    }

    /// <summary>An icon file was redrawn under the same name: its decoded copy is stale.</summary>
    internal void ForgetIcon(string path) => _iconImages.Forget(path);

    // The selected title goes to the live region so Narrator reads keyboard moves without focus there.
    private void Announce()
    {
        if (_session?.Block is not { Count: > 0 } block || _session.IsUnselected)
        {
            return;
        }
        LiveRegion.Text = block.Record(_session.Selection).Title;
        if (FrameworkElementAutomationPeer.FromElement(LiveRegion) is { } peer)
        {
            peer.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        }
    }
}

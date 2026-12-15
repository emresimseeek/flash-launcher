using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Plugin M6b (Windows Rich UI parity): CoreFeatures2.PluginRichUi flag,
/// PluginRichUiState parsing, sectioned list layout, split-view detail loading, header filter
/// dropdown and cursor pagination, non-blocking toast and floating HUD timers, and V3 row actions
/// with confirmation dialogs and rich shortcut keys.
/// </summary>
public sealed class PluginRichUiM6bTests
{
    [Fact]
    public void CoreStartEnablesPluginRichUiFlag()
    {
        Assert.True(CoreStart.DefaultFeatures2.HasFlag(CoreFeatures2.PluginRichUi));
    }

    [Fact]
    public void RichUiStateParsesAllLayoutRecordKinds()
    {
        var info = new BlockLayoutInfo(
            BlockLayoutKind.List, 0, 0, 0, false,
            SplitView: true, HasMore: true, HasFilter: true, HasEmptyView: true, DynamicPage: true);
        IReadOnlyList<LayoutRecord> records =
        [
            new(LayoutRecordKind.Section, 0, 0, 2, "Pinned", ""),
            new(LayoutRecordKind.Section, 0, 2, 1, "Other", ""),
            new(LayoutRecordKind.FilterPlaceholder, 0, 0, 0, "Status", ""),
            new(LayoutRecordKind.FilterOption, 0, 1, 0, "Open", "open"),
            new(LayoutRecordKind.FilterOption, 0, 0, 0, "Closed", "closed"),
            new(LayoutRecordKind.EmptyState, 0, 0, 0, "Nothing here\nTry another filter", "check"),
            new(LayoutRecordKind.Badge, 2, 0, 0, "Live", "bolt"),
            new(LayoutRecordKind.RowIcon, 0, 0, 0, "", "code"),
            new(LayoutRecordKind.PaginationCursor, 0, 0, 0, "cursor-2", ""),
        ];

        var state = PluginRichUiState.From(info, records);
        Assert.True(state.Info.SplitView);
        Assert.True(state.Info.HasMore);
        Assert.True(state.Info.HasFilter);
        Assert.True(state.Info.HasEmptyView);
        Assert.True(state.Info.DynamicPage);
        Assert.True(state.HasRichChrome);
        Assert.True(state.ShowsFilter);
        Assert.True(state.ShowsLoadMore);
        Assert.Equal(2, state.Sections.Count);
        Assert.Equal("Pinned", state.Sections[0].Title);
        Assert.Equal("Status", state.FilterPlaceholder);
        Assert.Equal(2, state.FilterOptions.Count);
        Assert.True(state.FilterOptions[0].Selected);
        Assert.Equal("open", state.FilterOptions[0].Value);
        Assert.Equal("Nothing here", state.EmptyState?.Title);
        Assert.Equal("Try another filter", state.EmptyState?.Description);
        Assert.Equal("check", state.EmptyState?.Icon);
        Assert.Equal("Live", state.BadgesByRow[0][0].Text);
        Assert.Equal("code", state.IconsByRow[0]);
        Assert.Equal("cursor-2", state.PaginationCursor);
    }

    [Fact]
    public void RichUiStateBuildsSectionedDisplayLinesAndMapsSelection()
    {
        var info = new BlockLayoutInfo(BlockLayoutKind.List, 0, 0, 0, false);
        IReadOnlyList<LayoutRecord> records =
        [
            new(LayoutRecordKind.Section, 0, 0, 2, "Pinned", ""),
            new(LayoutRecordKind.Section, 0, 2, 1, "Recent", ""),
        ];
        var state = PluginRichUiState.From(info, records);
        var items = state.BuildSectionItems(3);

        Assert.Equal(5, items.Count);
        Assert.True(items[0].IsHeader);
        Assert.Equal("Pinned", items[0].HeaderTitle);
        Assert.Equal(0, items[1].Row);
        Assert.Equal(1, items[2].Row);
        Assert.True(items[3].IsHeader);
        Assert.Equal("Recent", items[3].HeaderTitle);
        Assert.Equal(2, items[4].Row);

        Assert.Equal(1, PluginRichUiState.ListIndexOf(items, 0));
        Assert.Equal(4, PluginRichUiState.ListIndexOf(items, 2));
        Assert.Equal(-1, PluginRichUiState.RowAt(items, 0));
        Assert.Equal(2, PluginRichUiState.RowAt(items, 4));
    }

    [Fact]
    public void SearchSessionSplitViewFilterPaginationAndV3Action()
    {
        var core = new FakeRichUiCoreClient();
        PickedAction? picked = null;
        var session = new SearchSession(core, new FakeTimers(), p => picked = p);

        session.EnterPluginScope("acme/rich", "");
        Assert.Equal(("", "acme/rich", "", ""), core.LastRichSearch);

        var q1 = core.LastQueryNo;
        session.OnResults(new FakeRowBlock(q1, 10, [
            new ResultRecord(0, 0, 0, 1.0f, "First", "Sub 1", "", "", []),
            new ResultRecord(0, 0, 0, 0.9f, "Second", "Sub 2", "", "", []),
        ]));

        // Split view fetches row 0 detail immediately, then row 1 on selection change.
        Assert.Equal("Detail for row 0", session.SplitDetailRuns.Single().Text);
        session.Select(1);
        Assert.Equal("Detail for row 1", session.SplitDetailRuns.Single().Text);

        // Filter dropdown sets filter, clears cursor, and re-searches.
        session.ApplyPluginFilter("open");
        Assert.Equal("open", session.PluginFilter);
        Assert.Equal("", session.PluginCursor);
        Assert.Equal(("", "acme/rich", "open", ""), core.LastRichSearch);

        // Pagination cursor keeps filter and passes cursor.
        session.LoadNextPluginPage("cursor-2");
        Assert.Equal("cursor-2", session.PluginCursor);
        Assert.Equal(("", "acme/rich", "open", "cursor-2"), core.LastRichSearch);

        // V3 20-action dispatch calls ActivatePluginAction with 0-based index.
        session.ActivatePluginAction(7);
        Assert.Equal((q1, 10UL, 1u, 7u), core.LastPluginAction);
        Assert.Equal(FlashActionKind.ShowMessage, picked?.Action.Kind);
        Assert.Equal("Action 7 ran", picked?.Action.Argument);
    }

    [Fact]
    public void ToastModelUpdatesAnimatedInPlaceAndAutoDismissesCompletedAndHud()
    {
        var timers = new FakeTimers();
        var model = new PluginToastModel(timers);

        var animated = new PluginToastEvent("acme/rich", "job-1", PluginToastStyle.Animated, false, "Syncing", "Step 1", "");
        model.Show(animated);
        Assert.Equal(PluginToastStyle.Animated, model.ActiveToast?.Style);
        // Animated toast does not schedule auto-dismiss.
        timers.FireAll();
        Assert.NotNull(model.ActiveToast);

        var done = new PluginToastEvent("acme/rich", "job-1", PluginToastStyle.Success, false, "Synced", "Done", "check");
        model.Show(done);
        Assert.Equal("Synced", model.ActiveToast?.Title);
        timers.FireAll();
        Assert.Null(model.ActiveToast);
        Assert.Equal("Synced", model.LastToast?.Title);

        var hud = new PluginToastEvent("acme/rich", "", PluginToastStyle.Success, true, "Copied", "", "check");
        model.Show(hud);
        Assert.Equal("Copied", model.ActiveHud?.Title);
        timers.FireAll();
        Assert.Null(model.ActiveHud);
        Assert.Equal("Copied", model.LastHud?.Title);
    }

    [Fact]
    public void RowActionRunnerGatesConfirmationAndDispatchesV3PluginAction()
    {
        var core = new FakeRichUiCoreClient();
        PickedAction? picked = null;
        var session = new SearchSession(core, new FakeTimers(), p => picked = p);
        session.EnterPluginScope("acme/rich", "");
        session.OnResults(new FakeRowBlock(core.LastQueryNo, 1, [
            new ResultRecord(0, 0, 0, 1.0f, "Item 1", "", "", "", []),
        ]));

        var confirmResult = false;
        var host = new ConfirmingRowActionHost(() => confirmResult);
        var runner = new RowActionRunner(core, session, host);

        var destructive = new RowAction(
            RowActionKind.Activate,
            Pick.Primary,
            null,
            "Delete Item",
            "",
            false,
            ActionIndex: 5,
            Section: "Danger",
            Icon: "trash",
            ConfirmTitle: "Delete item?",
            ConfirmMessage: "This cannot be undone.",
            ConfirmPrimary: "Delete");

        var panelItem = PanelAction.From(destructive, null);
        Assert.True(panelItem.IsDestructive);
        Assert.True(panelItem.NeedsConfirmation);
        Assert.Equal("Danger · Delete Item", panelItem.DisplayTitle);
        Assert.Equal("trash", panelItem.Icon);

        // Cancelled confirmation must not invoke the core action.
        runner.Run(destructive);
        Assert.Equal(1, host.ConfirmCalls);
        Assert.Null(core.LastPluginAction);
        Assert.Null(picked);

        // Approved confirmation dispatches V3 action index 5.
        confirmResult = true;
        runner.Run(destructive);
        Assert.Equal(2, host.ConfirmCalls);
        Assert.Equal(5u, core.LastPluginAction?.ActionIndex);
        Assert.Equal("Action 5 ran", picked?.Action.Argument);
    }

    [Fact]
    public void RowActionTextRendersRichShortcutsAndPageModelEncodesAttachments()
    {
        Assert.Equal(["Ctrl", "Tab"], RowActionText.Keycaps(new Shortcut(RowActionText.TabKey, true, false, false)));
        Assert.Equal(["Alt", "Space"], RowActionText.Keycaps(new Shortcut(RowActionText.SpaceKey, false, false, true)));
        Assert.Equal(["Ctrl", "Shift", "7"], RowActionText.Keycaps(new Shortcut('7', true, true, false)));
        Assert.Equal(["F5"], RowActionText.Keycaps(new Shortcut(RowActionText.F1Key + 4, false, false, false)));

        var pageModel = new PluginPageModel(new FakeRichUiCoreClient());
        pageModel.SetFormAttachments("files", ["C:\\temp\\a.txt", "C:\\temp\\b.txt"]);
        Assert.Equal("C:\\temp\\a.txt\nC:\\temp\\b.txt", pageModel.FormValues["files"]);
    }

    private sealed class FakeRowBlock(ulong queryNo, ulong blockNo, IReadOnlyList<ResultRecord> rows) : IRowBlock
    {
        public ulong QueryNo => queryNo;
        public ulong BlockNo => blockNo;
        public int Count => rows.Count;
        public ResultRecord Record(int index) => rows[index];
        public void Dispose() { }
    }

    private sealed class FakeRichUiCoreClient : ICoreClient
    {
        public ulong LastQueryNo { get; private set; }
        public (string Text, string Plugin, string Filter, string Cursor) LastRichSearch { get; private set; }
        public (ulong QueryNo, ulong BlockNo, uint Row, uint ActionIndex)? LastPluginAction { get; private set; }

        public ulong Search(string text, SearchScope scope = SearchScope.Root) => ++LastQueryNo;

        public ulong SearchPlugin(string text, string plugin) => SearchPlugin(text, plugin, "", "");

        public ulong SearchPlugin(string text, string plugin, string filter, string cursor)
        {
            LastQueryNo++;
            LastRichSearch = (text, plugin, filter, cursor);
            return LastQueryNo;
        }

        public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo) =>
            (new BlockLayoutInfo(BlockLayoutKind.List, 0, 0, 0, false, SplitView: true, HasMore: true, HasFilter: true),
            [
                new LayoutRecord(LayoutRecordKind.FilterOption, 0, 1, 0, "All", ""),
                new LayoutRecord(LayoutRecordKind.FilterOption, 0, 0, 0, "Open", "open"),
                new LayoutRecord(LayoutRecordKind.PaginationCursor, 0, 0, 0, "cursor-2", ""),
            ]);

        public IReadOnlyList<DocRun> PluginRowDetail(ulong queryNo, ulong blockNo, uint row) =>
            [new DocRun(0, 0, 0, 0, 0, $"Detail for row {row}", "")];

        public FlashAction ActivatePluginAction(ulong queryNo, ulong blockNo, uint row, uint actionIndex)
        {
            LastPluginAction = (queryNo, blockNo, row, actionIndex);
            return new FlashAction(FlashActionKind.ShowMessage, $"Action {actionIndex} ran");
        }

        public void AppsSync(IReadOnlyList<AppRecord> apps) { }
        public void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed) { }
        public FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary) => new(FlashActionKind.None, "");
        public (IRowBlock Block, HomeSections Sections) Home(uint suggestionLimit, bool whatsNew) => (new FakeRowBlock(0, 0, []), default);
        public string RowItemKey(ulong queryNo, ulong blockNo, uint row) => "";
        public IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row) => [];
        public IReadOnlyList<CommandEntry> CommandList() => [];
        public void SetPin(string itemKey, uint position = uint.MaxValue) { }
        public void RemovePin(string itemKey) { }
        public IReadOnlyList<string> Pins() => [];
        public void HideSuggestion(string itemKey) { }
        public void UnhideAllSuggestions() { }
        public IReadOnlyList<(string Combo, string ItemKey)> Hotkeys() => [];
        public void SetHotkey(string combo, string itemKey) { }
        public void RemoveHotkey(string itemKey) { }
        public FlashAction HotkeyFired(string combo) => new(FlashActionKind.None, "");
        public IReadOnlyList<(string Alias, string ItemKey)> Aliases() => [];
        public void AddAlias(string alias, string itemKey) { }
        public void RemoveAlias(string alias) { }
        public DanglingShortcuts GetDanglingShortcuts() => default;
        public IReadOnlyList<Quicklink> Quicklinks() => [];
        public long AddQuicklink(string name, string urlTemplate) => 0;
        public void UpdateQuicklink(long id, string name, string urlTemplate) { }
        public void RemoveQuicklink(long id) { }
        public string GetSetting(string key) => "";
        public void SetSetting(string key, string value) { }
        public IReadOnlyList<SettingDescriptor> SettingDescriptors() => [];
        public void ClearLearnedHistory() { }
        public void ClipboardChanged(ClipContent content, string? sourceApp) { }
        public Clip Clip(string id) => throw new NotImplementedException();
        public void DeleteClip(string id) { }
        public ulong ClearClips(ClipClear mode) => 0;
        public IReadOnlyList<Snippet> GetSnippets() => [];
        public long AddSnippet(string name, string keyword, string text) => 0;
        public void UpdateSnippet(long id, string name, string keyword, string text) { }
        public void RemoveSnippet(long id) { }
        public KeyDecision KeyTyped(KeyEvent key) => default;
        public void ScanFiles() { }
        public int FilesChanged(IReadOnlyList<FileChange> changes, ulong cursor) => 0;
        public IndexStatus GetIndexStatus() => default;
        public void DisableItem(string itemKey) { }
        public void EnableItem(string itemKey) { }
        public IReadOnlyList<DisabledItem> DisabledItems() => [];
        public void ForgetRanking(string itemKey) { }
        public void SetClipPinned(string id, bool pinned) { }
        public void DeleteCalcHistoryEntry(string itemKey) { }
        public ulong ClearCalcHistory() => 0;
        public IReadOnlyList<FallbackEntry> FallbackList() => [];
        public void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue) { }
        public string LinkFor(string itemKey) => "";
        public FlashLink ParseLink(string url) => throw new NotImplementedException();
        public RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default) => throw new NotImplementedException();
        public IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey) => [];
        public RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default) => throw new NotImplementedException();
    }

    private sealed class ConfirmingRowActionHost(Func<bool> confirm) : IRowActionHost
    {
        public int ConfirmCalls { get; private set; }
        public void ClosePanel() { }
        public void CopyName(string title) { }
        public void OpenSettingsAt(SettingsTarget target) { }
        public void DismissWhatsNew() { }
        public void SetActionStatus(string? line) { }

        public bool ConfirmAction(RowAction action)
        {
            ConfirmCalls++;
            return confirm();
        }
    }
}

using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Apps;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Secrets;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Windows Plugin UI Slice 1: plugin scope routing, pushed pages
/// (Detail, Form, actions, Escape), and Settings -> Plugins trust/settings/enable/remove flows
/// backed by the real native <see cref="Core"/>.
/// </summary>
public sealed class PluginSlice1Tests
{
    [Fact]
    public void ActionExecutorRoutesPluginScopePageSettingsPendingAndMessage()
    {
        var host = new FakeActionHost();
        var performers = new FakeActionPerformers();
        var executor = new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers());

        executor.Perform(new FlashAction(FlashActionKind.OpenPlugin, "acme/demo\nhello"), ActionOrigin.Panel);
        Assert.Equal(("acme/demo", false, "hello"), host.LastPluginScope);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.OpenPlugin, "acme/demo"), ActionOrigin.CommandHotkey);
        Assert.Equal(("acme/demo", true, ""), host.LastPluginScope);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.ShowPage, "acme/demo\n2"), ActionOrigin.Panel);
        Assert.Equal(("acme/demo", 2u), host.LastPluginPage);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.Pending, ""), ActionOrigin.Panel);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.ShowMessage, "Saved item"), ActionOrigin.Panel);
        Assert.Equal("Saved item", host.LastInlineMessage);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.OpenPluginSettings, "acme/demo"), ActionOrigin.Panel);
        Assert.Equal(1, host.HideCalls);
        Assert.Equal("acme/demo", performers.OpenedPluginSettings);
    }

    [Fact]
    public void SearchSessionEntersAndLeavesPluginScopeAndReadsBlockLayout()
    {
        var fakeCore = new FakePluginCoreClient
        {
            Layout = (
                new BlockLayoutInfo(BlockLayoutKind.Grid, 3, 16, 9, true),
                [new LayoutRecord(LayoutRecordKind.Item, 0, 0, 1, "Card 1", "")]),
        };
        var session = new SearchSession(fakeCore, new FakeTimers(), _ => { });

        session.EnterPluginScope("acme/demo", "abc");
        Assert.True(session.InPluginScope);
        Assert.Equal(SearchScope.Plugin, session.Scope);
        Assert.Equal("acme/demo", session.PluginId);
        Assert.Equal("abc", session.Text);
        Assert.Equal(("abc", "acme/demo"), fakeCore.LastPluginSearch);

        var queryNo = fakeCore.LastQueryNo;
        session.OnResults(new FakeRowBlock(queryNo, 1, [new ResultRecord(0, 0, 0, 1.0f, "Card 1", "Sub", "", "", [])]));
        Assert.Equal(BlockLayoutKind.Grid, session.LayoutInfo.Kind);
        Assert.Equal(3u, session.LayoutInfo.Columns);
        Assert.Single(session.LayoutRecords);

        // Escape first clears query text, second Escape leaves plugin scope back to Root.
        Assert.True(session.Escape());
        Assert.Equal("", session.Text);
        Assert.True(session.InPluginScope);

        Assert.True(session.Escape());
        Assert.False(session.InPluginScope);
        Assert.Equal(SearchScope.Root, session.Scope);
        Assert.Equal("", session.PluginId);
        Assert.Equal(BlockLayoutKind.List, session.LayoutInfo.Kind);
    }

    [Fact]
    public void PluginPageModelOpensFormSubmitsActivatesAndPopsOnEscape()
    {
        var fakeCore = new FakePluginCoreClient
        {
            Page = new PagePayload(
                new PageInfo(PageKind.Form, 1, 1, false, 0),
                [],
                [new FormRecord(3, 1, 0, 0, 0, "title", "Title", "Initial", "Enter title")]),
            PageActionsList = [new RowAction(RowActionKind.Activate, Pick.Primary, null, "Copy", "", false, false, "", "", false, false, false)],
            ActivateResult = new FlashAction(FlashActionKind.CopyText, "Copied!"),
        };
        var model = new PluginPageModel(fakeCore);

        model.Open("acme/demo", 1);
        Assert.True(model.IsOpen);
        Assert.Equal("acme/demo", model.PluginId);
        Assert.Equal(1u, model.PageNo);
        Assert.Equal("Initial", model.FormValues["title"]);
        Assert.Single(model.Actions);

        model.SetFormValue("title", "Updated");
        Assert.True(model.SubmitForm());
        Assert.Equal("Updated", fakeCore.SubmittedValues?["title"]);

        var action = model.ActivateAction(0);
        Assert.Equal(new FlashAction(FlashActionKind.CopyText, "Copied!"), action);

        Assert.True(model.Escape());
        Assert.False(model.IsOpen);
        Assert.Equal(("acme/demo", 1u), fakeCore.LastClosedPage);
    }

    [Fact]
    public void PluginsPageModelReviewsApprovesConfiguresAndRemovesRealCorePlugin()
    {
        var dataDir = TempDir("win-plugin-data");
        var pluginDir = TempDir("win-plugin-src");
        try
        {
            File.WriteAllText(Path.Combine(pluginDir, "main.mjs"), "export default {};\n");
            File.WriteAllText(
                Path.Combine(pluginDir, "plugin.json"),
                """
                {
                  "api": "1.0",
                  "id": "acme/hello-win",
                  "name": "Hello Windows",
                  "version": "1.0.0",
                  "author": "Acme",
                  "description": "Test plugin for Windows slice 1",
                  "keyword": "hw",
                  "runtime": "node",
                  "main": "main.mjs",
                  "settings": [
                    {
                      "key": "greeting",
                      "title": "Greeting",
                      "type": "text",
                      "default": "hi"
                    },
                    {
                      "key": "enabled_flag",
                      "title": "Enabled Flag",
                      "type": "toggle",
                      "default": true
                    }
                  ]
                }
                """);

            var started = CoreStart.Open(dataDir, _ => { }, null, SecretVault.InMemory());
            Assert.NotNull(started.Core);
            using var core = started.Core;
            var client = new CoreClient(core);
            var model = new PluginsPageModel(client);

            model.Reload();
            Assert.Empty(model.Plugins);

            Assert.True(model.ReviewFolder(pluginDir));
            Assert.True(model.IsReviewOpen);
            Assert.NotEmpty(model.ReviewHash);

            Assert.True(model.ApproveReviewed());
            Assert.False(model.IsReviewOpen);
            Assert.Single(model.Plugins);
            Assert.Equal("acme/hello-win", model.SelectedPluginId);
            Assert.Equal(2, model.SelectedSettings.Count);

            Assert.True(model.SaveSetting("acme/hello-win", "greeting", PluginSettingKind.Text, "bonjour"));
            var greeting = Assert.Single(model.SelectedSettings, s => s.Key == "greeting");
            Assert.Equal("bonjour", PluginsPageModel.DecodeTomlFragment(greeting.Kind, greeting.Value));

            Assert.True(model.SetEnabled("acme/hello-win", false));
            Assert.Equal(PluginState.Off, model.SelectedPlugin!.State);

            Assert.True(model.SetEnabled("acme/hello-win", true));
            Assert.NotEqual(PluginState.Off, model.SelectedPlugin!.State);

            Assert.True(model.RemovePlugin("acme/hello-win"));
            Assert.Empty(model.Plugins);
        }
        finally
        {
            TryDelete(dataDir);
            TryDelete(pluginDir);
        }
    }

    private static string TempDir(string prefix)
    {
        var path = Path.Combine(Path.GetTempPath(), $"flash-{prefix}-{Guid.NewGuid():N}");
        Directory.CreateDirectory(path);
        return path;
    }

    private static void TryDelete(string path)
    {
        try
        {
            if (Directory.Exists(path))
            {
                Directory.Delete(path, recursive: true);
            }
        }
        catch (IOException)
        {
        }
    }

    private sealed class FakeTimers : IUiTimers
    {
        public IDisposable Once(TimeSpan delay, Action fire) => new Noop();
        private sealed class Noop : IDisposable { public void Dispose() { } }
    }

    private sealed class FakeActionHost : IActionHost
    {
        public int HideCalls { get; private set; }
        public (string Id, bool OpenPanel, string InitialText)? LastPluginScope { get; private set; }
        public (string Id, uint PageNo)? LastPluginPage { get; private set; }
        public string? LastInlineMessage { get; private set; }

        public bool PanelHasForeground => true;
        public void HideForAction() => HideCalls++;
        public void ShowClipboardScope(bool openPanel) { }
        public void ReShowWithMessage(string line) { }
        public void HideReShown() { }
        public void SetActionStatus(string? line) { }
        public void ShowPluginScope(string pluginId, bool openPanel, string initialText = "") =>
            LastPluginScope = (pluginId, openPanel, initialText);
        public void ShowPluginPage(string pluginId, uint pageNo) => LastPluginPage = (pluginId, pageNo);
        public void ShowInlineMessage(string line) => LastInlineMessage = line;
    }

    private sealed class FakeActionPerformers : IActionPerformers
    {
        public string? OpenedPluginSettings { get; private set; }
        public void OpenApp(string id) { }
        public string? OpenFile(string path) => null;
        public string? RevealFile(string path) => null;
        public bool OpenUrl(Uri url) => true;
        public void CopyText(string text, Action<string?> done) => done(null);

        public void CopyConcealed(string text, Action<string?> done) => done(null);
        public void PasteText(string text, Action<string?> done) => done(null);
        public void PasteCalcResult(string text, Action<string?> done) => done(null);
        public void PasteClip(string id, Action<string?> done) => done(null);
        public void CopyClip(string id, Action<string?> done) => done(null);
        public void OpenSettings() { }
        public void OpenPluginSettings(string pluginId) => OpenedPluginSettings = pluginId;
        public void ShowWhatsNew() { }
        public void Quit() { }
        public void ReloadApps() { }
    }

    private sealed class FakeRowBlock(ulong queryNo, ulong blockNo, IReadOnlyList<ResultRecord> rows) : IRowBlock
    {
        public ulong QueryNo => queryNo;
        public ulong BlockNo => blockNo;
        public int Count => rows.Count;
        public ResultRecord Record(int index) => rows[index];
        public void Dispose() { }
    }

    private sealed class FakePluginCoreClient : ICoreClient
    {
        public ulong LastQueryNo { get; private set; }
        public (string Text, string Plugin)? LastPluginSearch { get; private set; }
        public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) Layout { get; set; } =
            (new(BlockLayoutKind.List, 0, 0, 0, false), []);
        public PagePayload Page { get; set; } = new(new(PageKind.Detail, 1, 1, false, 0), [], []);
        public IReadOnlyList<RowAction> PageActionsList { get; set; } = [];
        public FlashAction ActivateResult { get; set; } = new(FlashActionKind.None, "");
        public Dictionary<string, string>? SubmittedValues { get; private set; }
        public (string Plugin, uint PageNo)? LastClosedPage { get; private set; }

        public ulong Search(string text, SearchScope scope = SearchScope.Root) => ++LastQueryNo;
        public ulong SearchPlugin(string text, string plugin)
        {
            LastPluginSearch = (text, plugin);
            return ++LastQueryNo;
        }
        public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo) => Layout;
        public PagePayload PageGet(string plugin, uint pageNo) => Page;
        public IReadOnlyList<RowAction> PageActions(string plugin, uint pageNo) => PageActionsList;
        public FlashAction PageActivate(string plugin, uint pageNo, uint pick) => ActivateResult;
        public uint PageClose(string plugin, uint pageNo)
        {
            LastClosedPage = (plugin, pageNo);
            return 0;
        }
        public void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values) =>
            SubmittedValues = new Dictionary<string, string>(values, StringComparer.Ordinal);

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
}

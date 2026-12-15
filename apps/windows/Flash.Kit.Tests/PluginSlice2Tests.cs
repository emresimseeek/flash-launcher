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
/// Headless tests for Windows Plugin UI Slice 2: in-app Plugin Store marketplace model,
/// OAuth sign-in model, plugin tray/menu &amp; CreatePlugin model, action routing, and real-Core smoke tests.
/// </summary>
public sealed class PluginSlice2Tests
{
    [Fact]
    public void StoreMarketplaceModelFiltersCategoriesOsCompatibilityAndOpensDetailDrawer()
    {
        var fakeCore = new FakeSlice2CoreClient
        {
            DetailLines =
            [
                new StoreDetailLine(StoreLineKind.Title, false, "GitHub"),
                new StoreDetailLine(StoreLineKind.Heading, false, "Permissions"),
                new StoreDetailLine(StoreLineKind.Item, true, "Network: api.github.com"),
                new StoreDetailLine(StoreLineKind.Code, false, "export default {}"),
            ],
        };
        var model = new StoreMarketplaceModel(fakeCore, new FakeTimers());
        var block = new FakeRowBlock(1, 1,
        [
            new ResultRecord(0, 0, 0, 1f, "Editor Projects", "Built-in projects", "storeicon:native.projects", "Installed", []),
            new ResultRecord(0, 0, 0, 1f, "GitHub", "Search issues and PRs", "storeicon:plugin", "Update", []),
            new ResultRecord(0, 0, 0, 1f, "Apple Notes", "macOS only notes", "storeicon:native.apple_notes", "macOS only", []),
            new ResultRecord(0, 0, 0, 1f, "Revoked Plugin Warning", "Removed for safety", "storeicon:warning", "", []),
        ]);
        var keys = new[] { "store:native.projects", "store:acme/github", "store:native.apple_notes", "store:notice:1" };

        model.UpdateFromBlock(block, "", i => keys[i]);

        // Windows-incompatible entry is hidden by default while kill-list notice stays visible.
        Assert.Equal(3, model.FilteredItems.Count);
        Assert.DoesNotContain(model.FilteredItems, i => i.ItemKey == "store:native.apple_notes");

        model.SetOnlyCompatible(false);
        Assert.Equal(4, model.FilteredItems.Count);

        model.SelectCategory(StoreCategory.Installed);
        Assert.Contains(model.FilteredItems, i => i.ItemKey == "store:native.projects");
        Assert.Contains(model.FilteredItems, i => i.ItemKey == "store:acme/github");
        Assert.Contains(model.FilteredItems, i => i.IsNotice);

        model.OnStoreNotice(new StoreNoticeEvent(StoreNoticeKind.Revoked, 7, "Plugin revoked", "acme/bad was disabled"));
        Assert.Equal("Plugin revoked", model.ActiveNotice?.Title);
        model.DismissNotice();
        Assert.Null(model.ActiveNotice);

        var gh = Assert.Single(model.Items, i => i.ItemKey == "store:acme/github");
        model.OpenDetail(gh);
        Assert.True(model.IsDetailOpen);
        Assert.Equal(4, model.DetailLines.Count);
        Assert.True(model.Escape());
        Assert.False(model.IsDetailOpen);
    }

    [Fact]
    public void PluginOAuthModelDrivesBrowserDeviceFlowAndSignOutSafely()
    {
        var opened = new List<Uri>();
        var copied = new List<string>();
        var fakeCore = new FakeSlice2CoreClient
        {
            OAuthGrant = new OAuthGrantRecord(
                State: OAuthState.SignedOut,
                ProviderName: "GitHub"),
        };
        var model = new PluginOAuthModel(fakeCore, opened.Add, copied.Add);

        model.Select("acme/github", hasSignIn: true);
        Assert.Equal("Not signed in to GitHub.", model.StatusLine);
        Assert.Empty(opened);

        // Non-HTTPS URL is refused; valid HTTPS URL auto-opens once.
        fakeCore.OAuthGrant = new OAuthGrantRecord(
            State: OAuthState.InBrowser,
            ProviderName: "GitHub",
            OpenUrl: "javascript:alert(1)");
        model.HandleOAuthChanged("acme/github");
        Assert.Empty(opened);

        fakeCore.OAuthGrant = new OAuthGrantRecord(
            State: OAuthState.InBrowser,
            ProviderName: "GitHub",
            OpenUrl: "https://github.com/login/oauth/authorize");
        model.HandleOAuthChanged("acme/github");
        Assert.Single(opened);
        model.Reload();
        Assert.Single(opened);

        // Device-flow code copy & expiry text.
        fakeCore.OAuthGrant = new OAuthGrantRecord(
            State: OAuthState.CodeShown,
            ProviderName: "GitHub",
            ShownUri: "https://github.com/login/device",
            UserCode: "ABCD-1234",
            CodeExpiresAt: DateTimeOffset.UtcNow.AddMinutes(10).ToUnixTimeSeconds());
        model.HandleOAuthChanged("acme/github");
        Assert.True(model.CopyUserCode());
        Assert.Equal(["ABCD-1234"], copied);
        Assert.NotNull(model.CodeExpiresLine);

        Assert.True(model.SignIn());
        Assert.Equal("acme/github", fakeCore.LastSignedInPlugin);

        Assert.True(model.SignOut());
        Assert.Equal("acme/github", fakeCore.LastSignedOutPlugin);
    }

    [Fact]
    public void PluginMenuModelDiscoversActiveMenusActivatesAndCreatesPlugins()
    {
        var fakeCore = new FakeSlice2CoreClient
        {
            Installed =
            [
                new InstalledPlugin(
                    PluginState.Ready, true, "acme/tray", "Tray Tool", "tt", "Desc", "C:/p", "", "",
                    false, false, false, "1.0.0", "Acme", "", false,
                    HasMenuBar: true, MenuBarOn: true, InputSelection: false, InputClipboard: false,
                    InputAllowed: false, IsDev: false, HasSignIn: false),
                new InstalledPlugin(
                    PluginState.Ready, false, "acme/hidden", "Hidden", "", "", "C:/h", "", "",
                    false, false, false, "1.0.0", "Acme", "", false,
                    HasMenuBar: true, MenuBarOn: false, InputSelection: false, InputClipboard: false,
                    InputAllowed: false, IsDev: false, HasSignIn: false),
            ],
            MenuItems =
            [
                new PluginMenuItem(PluginMenuItemKind.Head, 0, false, false, 3, "Tray Tool", "", ""),
                new PluginMenuItem(PluginMenuItemKind.Item, 0, false, true, 3, "Sync Now", "", ""),
            ],
            MenuActivateResult = new FlashAction(FlashActionKind.ShowMessage, "Synced"),
            CreateResult = new FlashAction(FlashActionKind.OpenFile, "C:/dev/my-plugin"),
        };

        var model = new PluginMenuModel(fakeCore);
        model.RefreshAll();

        var snap = Assert.Single(model.ActiveMenus);
        Assert.Equal("acme/tray", snap.PluginId);
        Assert.Equal(3u, snap.Snapshot);
        Assert.Single(snap.Items);

        model.MarkOpened("acme/tray");
        Assert.Equal("acme/tray", fakeCore.LastMenuOpened);

        var act = model.Activate("acme/tray", snap.Snapshot, 1);
        Assert.Equal(new FlashAction(FlashActionKind.ShowMessage, "Synced"), act);

        Assert.True(model.SetMenuEnabled("acme/tray", false));
        Assert.Equal(("acme/tray", false), fakeCore.LastMenuEnabled);

        var created = model.CreatePlugin("list", "My Tool");
        Assert.Equal(new FlashAction(FlashActionKind.OpenFile, "C:/dev/my-plugin"), created);
        Assert.Equal(("list", "My Tool"), fakeCore.LastCreatedPlugin);

        // Multi-command scope ids (<pluginId>#<commandId>) resolve to the base plugin id.
        Assert.Equal("acme/tray", SearchSession.BasePluginId("acme/tray#sync"));
        Assert.Equal("acme/tray", SearchSession.BasePluginId("acme/tray"));
        fakeCore.LastMenuOpened = null;
        model.MarkOpened("acme/tray#sync");
        Assert.Equal("acme/tray", fakeCore.LastMenuOpened);
        model.RefreshPlugin("acme/tray#sync");
        Assert.Single(model.ActiveMenus, m => m.PluginId == "acme/tray");
    }

    [Fact]
    public void ActionExecutorRoutesStoreAndCreatePluginActions()
    {
        var host = new FakeActionHost();
        var performers = new FakeActionPerformers();
        var executor = new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers());

        executor.Perform(new FlashAction(FlashActionKind.StoreTask, "Installing..."), ActionOrigin.Panel);
        Assert.Equal("Installing...", host.LastInlineMessage);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.OpenStoreSource, "acme/github"), ActionOrigin.Panel);
        Assert.Equal("acme/github", host.LastStoreSource);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.PublishPlugin, ""), ActionOrigin.Panel);
        Assert.Equal(1, host.PublishCalls);
        Assert.Equal(0, host.HideCalls);

        executor.Perform(new FlashAction(FlashActionKind.CreatePlugin, "oauth\nMy OAuth"), ActionOrigin.Panel);
        Assert.Equal(1, host.HideCalls);
        Assert.Equal(("oauth", "My OAuth"), performers.LastCreatedPlugin);
    }

    [Fact]
    public void RealCoreBridgeExposesOAuthMenuAndStoreDetailSafely()
    {
        var dataDir = Path.Combine(Path.GetTempPath(), $"flash-slice2-{Guid.NewGuid():N}");
        Directory.CreateDirectory(dataDir);
        try
        {
            var started = CoreStart.Open(dataDir, _ => { }, null, SecretVault.InMemory());
            Assert.NotNull(started.Core);
            using var core = started.Core;
            var client = new CoreClient(core);

            var oauth = new PluginOAuthModel(client);
            oauth.Select("nonexistent/plugin", hasSignIn: true);
            Assert.Equal(OAuthState.SignedOut, oauth.Record.State);

            var menus = new PluginMenuModel(client);
            menus.RefreshAll();
            Assert.Empty(menus.ActiveMenus);

            var page = new PluginsPageModel(client);
            page.Reload();
            Assert.Empty(page.Plugins);
        }
        finally
        {
            try
            {
                if (Directory.Exists(dataDir))
                {
                    Directory.Delete(dataDir, recursive: true);
                }
            }
            catch (IOException)
            {
            }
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
        public int PublishCalls { get; private set; }
        public string? LastInlineMessage { get; private set; }
        public string? LastStoreSource { get; private set; }

        public bool PanelHasForeground => true;
        public void HideForAction() => HideCalls++;
        public void ShowClipboardScope(bool openPanel) { }
        public void ReShowWithMessage(string line) { }
        public void HideReShown() { }
        public void SetActionStatus(string? line) { }
        public void ShowInlineMessage(string line) => LastInlineMessage = line;
        public void ShowStoreSource(string pluginId) => LastStoreSource = pluginId;
        public void PublishPlugin() => PublishCalls++;
    }

    private sealed class FakeActionPerformers : IActionPerformers
    {
        public (string Template, string Name)? LastCreatedPlugin { get; private set; }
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
        public void ShowWhatsNew() { }
        public void Quit() { }
        public void ReloadApps() { }
        public void CreatePlugin(string templateId, string name, Action<string?> done)
        {
            LastCreatedPlugin = (templateId, name);
            done(null);
        }
    }

    private sealed class FakeRowBlock(ulong queryNo, ulong blockNo, IReadOnlyList<ResultRecord> rows) : IRowBlock
    {
        public ulong QueryNo => queryNo;
        public ulong BlockNo => blockNo;
        public int Count => rows.Count;
        public ResultRecord Record(int index) => rows[index];
        public void Dispose() { }
    }

    private sealed class FakeSlice2CoreClient : ICoreClient
    {
        public IReadOnlyList<StoreDetailLine> DetailLines { get; set; } = [];
        public OAuthGrantRecord OAuthGrant { get; set; } = new();
        public IReadOnlyList<InstalledPlugin> Installed { get; set; } = [];
        public IReadOnlyList<PluginMenuItem> MenuItems { get; set; } = [];
        public FlashAction MenuActivateResult { get; set; } = new(FlashActionKind.None, "");
        public FlashAction CreateResult { get; set; } = new(FlashActionKind.None, "");

        public string? LastSignedInPlugin { get; private set; }
        public string? LastSignedOutPlugin { get; private set; }
        public string? LastMenuOpened { get; set; }
        public (string Plugin, bool Enabled)? LastMenuEnabled { get; private set; }
        public (string Template, string Name)? LastCreatedPlugin { get; private set; }

        public void AppsSync(IReadOnlyList<AppRecord> apps) { }
        public void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed) { }
        public ulong Search(string text, SearchScope scope = SearchScope.Root) => 1;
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
        public IReadOnlyList<StoreDetailLine> StoreDetail(string itemKey) => DetailLines;
        public OAuthGrantRecord PluginOAuth(string plugin) => OAuthGrant;
        public void SignInPlugin(string plugin) => LastSignedInPlugin = plugin;
        public void SignOutPlugin(string plugin) => LastSignedOutPlugin = plugin;
        public IReadOnlyList<InstalledPlugin> Plugins() => Installed;
        public IReadOnlyList<PluginMenuItem> PluginMenu(string plugin) => MenuItems;
        public FlashAction ActivatePluginMenuItem(string plugin, uint snapshot, uint index) => MenuActivateResult;
        public void PluginMenuOpened(string plugin) => LastMenuOpened = plugin;
        public void SetPluginMenuEnabled(string plugin, bool enabled) => LastMenuEnabled = (plugin, enabled);
        public FlashAction CreatePlugin(string templateId, string name)
        {
            LastCreatedPlugin = (templateId, name);
            return CreateResult;
        }
    }
}

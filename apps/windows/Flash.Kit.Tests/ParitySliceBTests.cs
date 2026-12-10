using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Secrets;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Parity Slice B: Fallbacks, SeedWebSearches, AppActions, FileActions,
/// LinkEntries, TextRecords (Snippets/Quicklinks scopes), and Arguments (RenderSnippet/RenderQuicklink).
/// </summary>
public sealed class ParitySliceBTests
{
    private static Flash.Core.Core StartRealCore(string dataDir)
    {
        var start = CoreStart.Open(
            dataDir,
            ev =>
            {
                if (ev is ResultsEvent r)
                {
                    r.Block.Dispose();
                }
            },
            null,
            SecretVault.InMemory());
        Assert.NotNull(start.Core);
        return start.Core!;
    }

    [Fact]
    public void CoreStartSeedsWebSearchesAndListsSnippetsAndQuicklinksCommands()
    {
        using var scratch = new Scratch("parity-b-seed");
        using var core = StartRealCore(scratch.Path);
        var client = new CoreClient(core);

        // The core seeds the web searches on its own worker after start, so the first read can
        // come before the seed commits.
        var deadline = DateTime.UtcNow.AddSeconds(5);
        var quicklinks = client.Quicklinks();
        while (quicklinks.Count < 2 && DateTime.UtcNow < deadline)
        {
            Thread.Sleep(10);
            quicklinks = client.Quicklinks();
        }
        Assert.True(quicklinks.Count >= 2);

        var fallbacks = client.FallbackList();
        Assert.NotEmpty(fallbacks);

        var keys = client.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);
        Assert.Contains("snippets.search", keys);
        Assert.Contains("quicklinks.search", keys);
        Assert.True(RowGlyphs.ByIconKey.ContainsKey("snippets.search"));
        Assert.True(RowGlyphs.ByIconKey.ContainsKey("quicklinks.search"));
    }

    [Fact]
    public void ActionExecutorRoutesSearchListShowListAndSetQuery()
    {
        var host = new ScopeRecordingHost();
        var performers = new FakePerformers();
        var executor = new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers());

        executor.Perform(new FlashAction(FlashActionKind.ShowList, "snippets"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.ShowList, "quicklinks"), ActionOrigin.CommandHotkey);
        executor.Perform(new FlashAction(FlashActionKind.SearchList, "files\nquarterly report"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.SetQuery, "> echo hi"), ActionOrigin.Panel);

        Assert.Equal(
            [
                "scope:Snippets:0:",
                "scope:Quicklinks:1:",
                "scope:Files:0:quarterly report",
                "set-query:> echo hi",
            ],
            host.Events);
    }

    [Fact]
    public void SearchSessionEntersScopeWithInitialTextAndActivatesEmptyScope()
    {
        var core = new FakeCore();
        var picked = new List<PickedAction>();
        var session = new SearchSession(core, new FakeTimers(), picked.Add);

        session.EnterScope(SearchScope.Files, "budget");
        Assert.Equal(SearchScope.Files, session.Scope);
        Assert.Equal("budget", session.Text);
        Assert.True(session.InScope);

        session.EnterScope(SearchScope.Snippets);
        Assert.Equal(SearchScope.Snippets, session.Scope);
        Assert.Equal("", session.Text);
        session.OnResults(new FakeBlock(2, 1, ("sig", RecordKinds.Snippet)));
        session.Activate();
        Assert.Single(picked);
    }

    [Fact]
    public void RowActionRunnerHandlesCopyLinkCopyPathCopyAppIdAndShowCalcHistory()
    {
        var core = new FakeCore
        {
            RowKeys = _ => "commands:files.search",
        };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.TextChanged("files");
        session.OnResults(new IconBlock(1, 1, "Search Files", RecordKinds.File, @"C:\Users\me\notes.txt"));

        var host = new RecordingRowHost();
        var runner = new RowActionRunner(core, session, host);
        runner.Run(Entries.Other(RowActionKind.CopyPath, "Copy Path"));
        runner.Run(Entries.Other(RowActionKind.CopyAppId, "Copy App ID"));
        runner.Run(Entries.Other(RowActionKind.CopyLink, "Copy Link"));
        runner.Run(Entries.Other(RowActionKind.ShowCalcHistory, "Show Calculator History"));

        Assert.Contains(@"copy:C:\Users\me\notes.txt", host.Events);
        Assert.Contains("copy:commands:files.search", host.Events);
        Assert.Contains("copy:flash://item/commands%3Afiles.search", host.Events);
        Assert.Contains("scope:Calculator", host.Events);
        Assert.Contains("link-for commands:files.search", core.Calls);
    }

    [Fact]
    public void RealCoreLinkForAndRenderSnippetAndRenderQuicklinkRoundTrip()
    {
        using var scratch = new Scratch("parity-b-roundtrip");
        using var core = StartRealCore(scratch.Path);
        var client = new CoreClient(core);

        var link = client.LinkFor("commands:files.search");
        Assert.StartsWith("flash://item/", link, StringComparison.Ordinal);
        var parsed = client.ParseLink(link);
        Assert.Equal(FlashLinkKind.Item, parsed.Kind);
        Assert.Equal("commands:files.search", parsed.ItemKey);

        var renderedSnippet = client.RenderSnippet("Hello {date}");
        Assert.DoesNotContain("{date}", renderedSnippet.Text, StringComparison.Ordinal);

        var id = client.AddQuicklink("Docs", "https://example.com/search?q={query}");
        var renderedQuicklink = client.RenderQuicklink(id, new SnippetRenderRequest(ArgumentValues: ["flash"]));
        Assert.Equal(QuicklinkLinkKind.Url, renderedQuicklink.Kind);
        Assert.Contains("example.com", renderedQuicklink.Link, StringComparison.Ordinal);
    }

    private sealed class ScopeRecordingHost : IActionHost
    {
        public List<string> Events { get; } = [];

        public bool PanelHasForeground => true;

        public void HideForAction() => Events.Add("hide");

        public void ShowClipboardScope(bool openPanel) => Events.Add($"scope:Clipboard:{(openPanel ? 1 : 0)}:");

        public void ShowScope(SearchScope scope, bool openPanel) => Events.Add($"scope:{scope}:{(openPanel ? 1 : 0)}:");

        public void ShowScope(SearchScope scope, bool openPanel, string initialText) =>
            Events.Add($"scope:{scope}:{(openPanel ? 1 : 0)}:{initialText}");

        public void SetQuery(string query) => Events.Add($"set-query:{query}");

        public void ReShowWithMessage(string line) => Events.Add($"reshow:{line}");

        public void HideReShown() => Events.Add("hide-reshown");

        public void SetActionStatus(string? line) => Events.Add($"status:{line ?? ""}");
    }

    private sealed class RecordingRowHost : IRowActionHost
    {
        public List<string> Events { get; } = [];

        public void ClosePanel() { }

        public void CopyName(string title) => Events.Add($"copy:{title}");

        public void CopyText(string text) => Events.Add($"copy:{text}");

        public void ShowScope(SearchScope scope) => Events.Add($"scope:{scope}");

        public void OpenSettingsAt(Flash.Kit.Settings.SettingsTarget target) { }

        public void DismissWhatsNew() { }

        public void SetActionStatus(string? line) { }
    }

    private sealed class IconBlock(ulong queryNo, ulong blockNo, string title, ushort kind, string iconKey) : IRowBlock
    {
        public ulong QueryNo { get; } = queryNo;

        public ulong BlockNo { get; } = blockNo;

        public int Count => 1;

        public ResultRecord Record(int index) => new(0, 1, kind, 1, title, "", iconKey, "", []);

        public void Dispose() { }
    }
}

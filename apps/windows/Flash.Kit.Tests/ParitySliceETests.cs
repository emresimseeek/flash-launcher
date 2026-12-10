using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Parity Slice E: remaining Windows-compatible core features, Notes, Pack16A
/// (Folder Browse, Large Files, Git Repos, SSH Hosts, Cron &amp; Regex Tester), Store, Browsers,
/// Calendar, Screenshots, Lookups, Integrations, Shell, Terminals, and Plugins.
/// </summary>
public sealed class ParitySliceETests
{
    private static (Flash.Core.Core Core, Func<ulong, ResultBlock> WaitBlock) StartRealCore(string dataDir)
    {
        var sync = new object();
        var blocks = new Dictionary<ulong, ResultBlock>();
        var gate = new ManualResetEventSlim(false);
        var start = CoreStart.Open(
            dataDir,
            ev =>
            {
                if (ev is ResultsEvent r)
                {
                    lock (sync)
                    {
                        if (blocks.TryGetValue(r.Block.QueryNo, out var prev))
                        {
                            prev.Dispose();
                        }
                        blocks[r.Block.QueryNo] = r.Block;
                        gate.Set();
                    }
                }
            },
            null,
            SecretVault.InMemory());
        Assert.NotNull(start.Core);
        var core = start.Core!;

        ResultBlock WaitBlock(ulong queryNo)
        {
            var deadline = DateTime.UtcNow.AddSeconds(5);
            while (true)
            {
                lock (sync)
                {
                    if (blocks.Remove(queryNo, out var block))
                    {
                        return block;
                    }
                    gate.Reset();
                }
                var remaining = deadline - DateTime.UtcNow;
                Assert.True(remaining > TimeSpan.Zero && gate.Wait(remaining, TestContext.Current.CancellationToken));
            }
        }

        return (core, WaitBlock);
    }

    [Fact]
    public void CoreStartEnablesSliceECommandsAndAllHaveRowGlyphs()
    {
        using var scratch = new Scratch("parity-e-cmds");
        var (core, _) = StartRealCore(scratch.Path);
        using (core)
        {
            var keys = core.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);
            Assert.Contains("color.pick", keys);
            Assert.Contains("shell.run", keys);
            Assert.Contains("store.open", keys);
            Assert.Contains("notes.open", keys);
            Assert.Contains("tasks.open", keys);
            Assert.Contains("files.browse", keys);
            Assert.Contains("files.large", keys);
            Assert.Contains("dev.git_repos", keys);
            Assert.Contains("dev.ssh", keys);
            Assert.Contains("dev.tester", keys);
            Assert.Contains("dev.regex", keys);

            foreach (var key in keys)
            {
                Assert.True(RowGlyphs.ByIconKey.ContainsKey(key), $"missing RowGlyphs entry for {key}");
            }
            Assert.True(RowGlyphs.ByIconKey.ContainsKey("browsers.history"));
            Assert.True(RowGlyphs.ByIconKey.ContainsKey("browsers.bookmarks"));
            Assert.True(RowGlyphs.ByIconKey.ContainsKey("calendar.schedule"));
        }
    }

    [Fact]
    public void DevTesterScopeExplainsCronExpressionsOverRealCore()
    {
        using var scratch = new Scratch("parity-e-cron");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            var q = core.Search("*/5 * * * *", SearchScope.DevTester);
            using var block = wait(q);
            Assert.True(block.Count >= 1);
            Assert.Contains("5", block.Record(0).Title, StringComparison.Ordinal);
        }
    }

    [Fact]
    public void ActionExecutorRoutesAllSliceEScopes()
    {
        var host = new ScopeHost();
        var executor = new ActionExecutor(host, new FakePerformers(), new RecordingRunner(_ => { }), new FakeTimers());

        var names = new[]
        {
            "projects",
            "obsidian",
            "output",
            "packages",
            "onepassword",
            "bitwarden",
            "store",
            "plugin-templates",
            "browser-history",
            "bookmarks",
            "web-history",
            "now_playing",
            "screenshots",
            "calendar",
            "flash_notes",
            "flash_tasks",
            "folder_browse",
            "large_files",
            "git_repos",
            "ssh_hosts",
            "dev_tester",
        };
        foreach (var name in names)
        {
            executor.Perform(new FlashAction(FlashActionKind.ShowList, name), ActionOrigin.Panel);
        }

        Assert.Equal(names.Length, host.Scopes.Count);
        Assert.Contains("FlashNotes", host.Scopes);
        Assert.Contains("FlashTasks", host.Scopes);
        Assert.Contains("FolderBrowse", host.Scopes);
        Assert.Contains("DevTester", host.Scopes);
    }

    private sealed class ScopeHost : IActionHost
    {
        public List<string> Scopes { get; } = [];

        public bool PanelHasForeground => true;

        public void HideForAction() { }

        public void ShowClipboardScope(bool openPanel) => Scopes.Add("Clipboard");

        public void ShowScope(SearchScope scope, bool openPanel) => Scopes.Add(scope.ToString());

        public void ReShowWithMessage(string line) { }

        public void HideReShown() { }

        public void SetActionStatus(string? line) { }
    }
}

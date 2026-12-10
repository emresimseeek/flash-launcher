using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Secrets;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Flash.Kit.Welcome;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless end-to-end flow tests over the real Rust core and Kit models, covering pure in-app flows
/// without taking over the desktop, keyboard, mouse, or clipboard.
/// </summary>
public sealed class HeadlessUiFlowsTests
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
    public void TypingUpdatesRowsAndCalculatorCopiesResult()
    {
        using var scratch = new Scratch("headless-calc");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            core.AppsSync([new AppRecord("app.paint", "Paint", [], "app.paint", "mspaint.exe", 0, "")]);
            var appQ = core.Search("pai");
            using (var appBlock = wait(appQ))
            {
                Assert.True(appBlock.Count >= 1);
                Assert.Equal("Paint", appBlock.Record(0).Title);
            }

            var calcQ = core.Search("21*2");
            using var calcBlock = wait(calcQ);
            Assert.True(calcBlock.Count >= 1);
            Assert.Equal("42", calcBlock.Record(0).Title);

            var action = core.Activate(calcQ, calcBlock.BlockNo, 0, Pick.Primary);
            Assert.Equal(FlashActionKind.CopyText, action.Kind);
            Assert.Equal("42", action.Argument);

            var host = new FakeActionHost();
            var performers = new FakePerformers();
            var executor = new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers());
            executor.Perform(action, ActionOrigin.Panel);
            Assert.Contains("copy-text 42", performers.Calls);
        }
    }

    [Fact]
    public void EmptyStateHomeShowsPinnedAndSuggestedRows()
    {
        using var scratch = new Scratch("headless-home");
        var (core, _) = StartRealCore(scratch.Path);
        using (core)
        {
            core.AppsSync([
                new AppRecord("app.paint", "Paint", [], "app.paint", "mspaint.exe", 0, ""),
                new AppRecord("app.notepad", "Notepad", [], "app.notepad", "notepad.exe", 0, ""),
            ]);
            core.SetPin("apps:app.paint", 0);

            var (homeBlock, homeSections) = core.Home(whatsNew: false);
            using (homeBlock)
            {
                Assert.Equal(1, (int)homeSections.Pinned);
                Assert.Equal("Paint", homeBlock.Record(0).Title);
            }
        }
    }

    [Fact]
    public void SystemCommandsRouteToRecordingRunner()
    {
        using var scratch = new Scratch("headless-sys");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            var q = core.Search("lock");
            using var block = wait(q);
            Assert.True(block.Count >= 1);
            var action = core.Activate(q, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(FlashActionKind.System, action.Kind);
            Assert.Equal("lock", action.Argument);

            var host = new FakeActionHost();
            var recorded = new List<string>();
            var executor = new ActionExecutor(host, new FakePerformers(), new RecordingRunner(recorded.Add), new FakeTimers());
            executor.Perform(action, ActionOrigin.Panel);
            Assert.Equal(["system lock"], recorded);
        }
    }

    [Fact]
    public void QuicklinkExpandsQueryAndOpensUrl()
    {
        using var scratch = new Scratch("headless-ql");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            _ = core.AddQuicklink("Docs", "https://example.com/search?q={query}");
            var q = core.Search("Docs rust");
            using var block = wait(q);
            Assert.True(block.Count >= 1);
            var action = core.Activate(q, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(FlashActionKind.OpenUrl, action.Kind);
            Assert.Equal("https://example.com/search?q=rust", action.Argument);

            var performers = new FakePerformers();
            var executor = new ActionExecutor(new FakeActionHost(), performers, new RecordingRunner(_ => { }), new FakeTimers());
            executor.Perform(action, ActionOrigin.Panel);
            Assert.Contains("open-url https://example.com/search?q=rust", performers.Calls);
        }
    }

    [Fact]
    public void ActionsPanelFiltersAndSelectsRowAction()
    {
        var panel = new ActionPanelModel();
        Assert.True(panel.Open("Paint", Entries.App, null));
        Assert.Equal(Entries.App.Count, panel.Items.Count);
        panel.Type("pin");
        Assert.Single(panel.Items);
        Assert.Equal(RowActionKind.Pin, panel.SelectedItem!.Action.Kind);
        Assert.Equal(PanelKey.Run, panel.Key(PanelKeyName.Enter));
    }

    [Fact]
    public void ClipboardHistoryListsCopyAndSeparatesPrimaryPasteFromAlternateCopy()
    {
        using var scratch = new Scratch("headless-clip");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            core.ClipboardChanged(new TextClip("42"), "Flash");
            core.Flush(TimeSpan.FromSeconds(5));

            var q = core.Search("42", SearchScope.Clipboard);
            using var block = wait(q);
            Assert.True(block.Count >= 1);
            Assert.Equal("42", block.Record(0).Title);

            var primary = core.Activate(q, block.BlockNo, 0, Pick.Primary);
            var alternate = core.Activate(q, block.BlockNo, 0, Pick.Alternate);
            Assert.Equal(FlashActionKind.PasteClip, primary.Kind);
            Assert.Equal(FlashActionKind.CopyClip, alternate.Kind);
            Assert.Equal(primary.Argument, alternate.Argument);
        }
    }

    [Fact]
    public void WhatsNewRowAppearsAfterVersionBumpAndDismissesCleanly()
    {
        var store = new MemoryStore();
        store.Set(WhatsNew.LastSeenKey, "0.1.0");
        var whatsNew = new WhatsNew(store, "0.2.0", "# What's New\n- Faster file search");
        whatsNew.Start();
        Assert.True(whatsNew.RowWanted);
        whatsNew.MarkSeen();
        Assert.False(whatsNew.RowWanted);
        Assert.Equal("0.2.0", store.Get(WhatsNew.LastSeenKey));
    }

    [Fact]
    public async Task CommandHotkeyFiresRealCoreActionAndLoginToggleUsesFakeItem()
    {
        using var scratch = new Scratch("headless-hotkey");
        var (core, _) = StartRealCore(scratch.Path);
        using (core)
        {
            core.SetHotkey("ctrl+alt+shift+KeyL", "commands:system.lock");
            var action = core.HotkeyFired("ctrl+alt+shift+KeyL");
            Assert.Equal(FlashActionKind.System, action.Kind);
            Assert.Equal("lock", action.Argument);
        }

        var fake = new FakeLoginItem();
        var toggle = new LoginToggle(fake);
        await toggle.RefreshAsync();
        Assert.Equal(LoginState.Disabled, toggle.State);
        await toggle.ToggleAsync(true);
        Assert.Equal(LoginState.Enabled, toggle.State);
        Assert.Equal(1, fake.Enables);
        await toggle.ToggleAsync(false);
        Assert.Equal(LoginState.Disabled, toggle.State);
        Assert.Equal(1, fake.Disables);
    }

    [Fact]
    public void WelcomeModelShowsOnlyOnFirstLaunch()
    {
        var store = new MemoryStore();
        Assert.True(WelcomeModel.ShouldShow(store, storeWritable: true, timingMode: false, welcomeSwitch: false, startupActivation: false));
        var model = new WelcomeModel(store);
        model.Finish();
        Assert.False(WelcomeModel.ShouldShow(store, storeWritable: true, timingMode: false, welcomeSwitch: false, startupActivation: false));
    }

    [Fact]
    public void FilesSearchReturnsOpenFolderOnPrimaryAndRevealFileOnAlternate()
    {
        using var scratch = new Scratch("headless-files");
        var dataDir = Path.Combine(scratch.Path, "data");
        var rootDir = Path.Combine(scratch.Path, "root");
        var subDir = Path.Combine(rootDir, "AlphaFolder");
        var filePath = Path.Combine(subDir, "BetaReport.txt");
        Directory.CreateDirectory(dataDir);
        Directory.CreateDirectory(subDir);
        File.WriteAllText(filePath, "hello");

        var (core, wait) = StartRealCore(dataDir);
        using (core)
        {
            core.SetSetting("files.roots", Toml.Array([rootDir]));
            core.ScanFiles();
            core.Flush(TimeSpan.FromSeconds(5));

            var folderQ = core.Search("AlphaFolder", SearchScope.Files);
            using (var folderBlock = wait(folderQ))
            {
                Assert.True(folderBlock.Count >= 1);
                var openAct = core.Activate(folderQ, folderBlock.BlockNo, 0, Pick.Primary);
                Assert.Equal(FlashActionKind.OpenFile, openAct.Kind);
                Assert.Equal(subDir, openAct.Argument);
            }

            var fileQ = core.Search("BetaReport", SearchScope.Files);
            using (var fileBlock = wait(fileQ))
            {
                Assert.True(fileBlock.Count >= 1);
                var revealAct = core.Activate(fileQ, fileBlock.BlockNo, 0, Pick.Alternate);
                Assert.Equal(FlashActionKind.RevealFile, revealAct.Kind);
                Assert.Equal(filePath, revealAct.Argument);
            }
        }
    }
}

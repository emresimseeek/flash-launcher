using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Launcher;
using Flash.Kit.Secrets;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Parity Slice A: Row Controls, Calculator History, DevTools (UUID &amp; concealed
/// copy), Snippet Templates, Clip Actions, and generalized Files/Calculator scopes.
/// </summary>
public sealed class ParitySliceATests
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
    public void CoreStartEnablesDevToolsUuidAndCalculatorHistoryCommands()
    {
        using var scratch = new Scratch("parity-a-cmds");
        var (core, _) = StartRealCore(scratch.Path);
        using (core)
        {
            var keys = core.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);
            Assert.Contains("dev.uuid", keys);
            Assert.Contains("dev.uuid_v7", keys);
            Assert.Contains("calculator.history", keys);
        }
    }

    [Fact]
    public void DevToolsGenerateUuidAndRouteCopyConcealedAndPasteResult()
    {
        using var scratch = new Scratch("parity-a-dev");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            var q = core.Search("generate uuid");
            using var block = wait(q);
            Assert.True(block.Count >= 1);
            var action = core.Activate(q, block.BlockNo, 0, Pick.Primary);
            Assert.Equal(FlashActionKind.CopyText, action.Kind);
            Assert.Equal(36, action.Argument.Length);
        }

        var performers = new FakePerformers();
        var executor = new ActionExecutor(new FakeActionHost(), performers, new RecordingRunner(_ => { }), new FakeTimers());
        executor.Perform(new FlashAction(FlashActionKind.CopyConcealed, "s3cr3t"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.PasteResult, "42"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.PasteClipPlain, "abc123"), ActionOrigin.Panel);
        Assert.Contains("copy-concealed s3cr3t", performers.Calls);
        Assert.DoesNotContain("copy-text s3cr3t", performers.Calls);
        Assert.Contains("paste-calc 42", performers.Calls);
        Assert.Contains("paste-clip abc123", performers.Calls);
    }

    [Fact]
    public void RowActionRunnerHandlesDisableResetRankingPinClipAndDeleteCalcEntry()
    {
        var core = new FakeCore
        {
            RowKeys = _ => "clipboard:deadbeef",
        };
        var timers = new FakeTimers();
        var session = new SearchSession(core, timers, _ => { });
        session.TextChanged("test");
        session.OnResults(new FakeBlock(1, 1, ("clip", RecordKinds.Clip)));

        var host = new FakeRowHost();
        var runner = new RowActionRunner(core, session, host);
        runner.Run(Entries.Other(RowActionKind.PinClip, "Pin Clip"));
        runner.Run(Entries.Other(RowActionKind.UnpinClip, "Unpin Clip"));
        runner.Run(Entries.Other(RowActionKind.DisableItem, "Disable"));
        runner.Run(Entries.Other(RowActionKind.ResetRanking, "Reset Ranking"));
        runner.Run(Entries.Other(RowActionKind.DeleteCalcEntry, "Delete Entry"));

        Assert.Contains("clip-pin deadbeef 1", core.Calls);
        Assert.Contains("clip-pin deadbeef 0", core.Calls);
        Assert.Contains("disable clipboard:deadbeef", core.Calls);
        Assert.Contains("forget-ranking clipboard:deadbeef", core.Calls);
        Assert.Contains("calc-delete clipboard:deadbeef", core.Calls);
    }

    [Fact]
    public void SearchSessionEntersAndLeavesFilesAndCalculatorScopes()
    {
        var core = new FakeCore();
        var session = new SearchSession(core, new FakeTimers(), _ => { });

        session.EnterScope(SearchScope.Files);
        Assert.Equal(SearchScope.Files, session.Scope);
        Assert.True(session.InScope);
        Assert.False(session.InClipboardScope);
        Assert.True(session.Escape());
        Assert.Equal(SearchScope.Root, session.Scope);

        session.EnterScope(SearchScope.Calculator);
        Assert.Equal(SearchScope.Calculator, session.Scope);
        Assert.True(session.BackspaceOnEmpty());
        Assert.Equal(SearchScope.Root, session.Scope);
    }

    private sealed class FakeRowHost : IRowActionHost
    {
        public void ClosePanel() { }
        public void CopyName(string title) { }
        public void OpenSettingsAt(Flash.Kit.Settings.SettingsTarget target) { }
        public void DismissWhatsNew() { }
        public void SetActionStatus(string? line) { }
    }
}

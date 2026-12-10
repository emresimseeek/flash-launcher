using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for Parity Slice C: MediaCommands, AppCommands, HiddenFilesCommand, DarkModeCommand,
/// SettingsPanes, Rates, ClipTools, QrCodes, Emoji, and SmallWins.
/// </summary>
public sealed class ParitySliceCTests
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
    public void CoreStartEnablesSliceCCommandsAndAllHaveRowGlyphs()
    {
        using var scratch = new Scratch("parity-c-cmds");
        var (core, _) = StartRealCore(scratch.Path);
        using (core)
        {
            var keys = core.CommandList().Select(c => c.IconKey).ToHashSet(StringComparer.Ordinal);
            Assert.Contains("system.volume_up", keys);
            Assert.Contains("system.toggle_hidden_files", keys);
            Assert.Contains("system.toggle_dark_mode", keys);
            Assert.Contains("clipboard.paste_sequentially", keys);
            Assert.Contains("text.qr_code", keys);
            Assert.Contains("emoji.search", keys);
            Assert.Contains("files.downloads", keys);
            Assert.Contains("files.recent", keys);
            Assert.Contains("system.clean_keyboard", keys);

            foreach (var key in keys)
            {
                Assert.True(RowGlyphs.ByIconKey.ContainsKey(key), $"missing RowGlyphs entry for {key}");
            }
        }
    }

    [Fact]
    public void EmojiScopeSearchesRealUnicodeEmoji()
    {
        using var scratch = new Scratch("parity-c-emoji");
        var (core, wait) = StartRealCore(scratch.Path);
        using (core)
        {
            var q = core.Search("fire", SearchScope.Emoji);
            using var block = wait(q);
            Assert.True(block.Count >= 1);
            var first = block.Record(0);
            Assert.False(string.IsNullOrEmpty(first.Title));
        }
    }

    [Fact]
    public void ActionExecutorRoutesEmojiDownloadsRecentFilesAndClipTools()
    {
        var host = new ScopeHost();
        var performers = new FakePerformers();
        var executor = new ActionExecutor(host, performers, new RecordingRunner(_ => { }), new FakeTimers());

        executor.Perform(new FlashAction(FlashActionKind.ShowList, "emoji"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.ShowList, "downloads"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.ShowList, "recent_files"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.PasteClipUnrecorded, "clip-1"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.PasteClipAs, "clip-2\nplain"), ActionOrigin.Panel);
        executor.Perform(new FlashAction(FlashActionKind.ShowQrCode, "https://flash.app"), ActionOrigin.Panel);

        Assert.Equal(["Emoji", "Downloads", "RecentFiles"], host.Scopes);
        Assert.Contains("paste-clip clip-1", performers.Calls);
        Assert.Contains("paste-clip clip-2", performers.Calls);
        Assert.Contains("copy-text https://flash.app", performers.Calls);
    }

    [Fact]
    public void SystemCommandRunnerRoutesMediaAndToggleCommands()
    {
        var api = new RecordingSystemApi();
        var runner = new SystemCommandRunner(api, work => work(), ui => ui());
        var errors = new List<string?>();

        foreach (var cmd in new[] { "volume_up", "volume_down", "toggle_mute", "play_pause", "next_track", "previous_track", "show_desktop", "toggle_hidden_files", "toggle_dark_mode" })
        {
            runner.Run(cmd, errors.Add);
        }

        Assert.All(errors, Assert.Null);
        Assert.Contains("media:volume_up", api.Calls);
        Assert.Contains("media:toggle_mute", api.Calls);
        Assert.Contains("media:play_pause", api.Calls);
        Assert.Contains("show_desktop", api.Calls);
        Assert.Contains("toggle_hidden_files", api.Calls);
        Assert.Contains("toggle_dark_mode", api.Calls);
    }

    [Fact]
    public void QrCodeEncodeProducesSquareMatrix()
    {
        var qr = QrCode.Encode("https://flash.app");
        Assert.True(qr.Size >= 21);
        Assert.Equal(qr.Size * qr.Size, qr.Modules.Length);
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

    private sealed class RecordingSystemApi : ISystemApi
    {
        public List<string> Calls { get; } = [];

        public int LockWorkStation() => 0;

        public bool IsModernStandby() => false;

        public (int Error, IDisposable? Restore) EnableShutdownPrivilege() => (0, null);

        public int Suspend() => 0;

        public int ExitWindows(uint flags, uint reason) => 0;

        public void GrantOwnerForeground() { }

        public int EmptyRecycleBin(uint flags) => 0;

        public void StartScreenSaver() { }

        public void TurnOffDisplays() { }

        public void SendMediaKey(string name) => Calls.Add($"media:{name}");

        public void ShowDesktop() => Calls.Add("show_desktop");

        public string? ToggleHiddenFiles()
        {
            Calls.Add("toggle_hidden_files");
            return null;
        }

        public string? ToggleDarkMode()
        {
            Calls.Add("toggle_dark_mode");
            return null;
        }
    }
}

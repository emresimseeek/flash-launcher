using Flash.Kit.App;
using Flash.Kit.DesktopShell;

namespace Flash.Kit.Tests;

/// <summary>The shell helper (<c>helpers\flash-shell.exe</c>): where it is found, the lines both sides write, the
/// shared recovery journal, and the host's handshake, ping, quit and crash restarts.</summary>
public sealed class ShellHelperTests
{
    private static readonly DateTimeOffset _t0 = new(2026, 12, 14, 12, 0, 0, TimeSpan.Zero);

    [Fact]
    public void ThePackagedShellHelperResolvesUnderHelpers()
    {
        using var scratch = new Scratch("shell-helper");
        var helpers = Path.Combine(scratch.Path, CoreStart.HelperFolder);
        Directory.CreateDirectory(helpers);
        File.WriteAllText(Path.Combine(helpers, CoreStart.ShellHelperFile), "");

        var resolved = CoreStart.ResolveShellHelper(scratch.Path);

        Assert.Equal(Path.GetFullPath(Path.Combine(scratch.Path, "helpers", "flash-shell.exe")), resolved);
        Assert.Null(CoreStart.ResolveShellHelper(Path.Combine(scratch.Path, "elsewhere")));
        Assert.Null(CoreStart.ResolveShellHelper(""));
    }

    // Byte for byte the lines the helper's own Rust tests decode (ipc_tests.rs).
    [Fact]
    public void TheHostWritesTheLinesTheHelperDecodes()
    {
        Assert.Equal("""{"t":"ping","v":1,"seq":3}""", ShellHelperProtocol.Ping(3));
        Assert.Equal("""{"t":"quit","v":1}""", ShellHelperProtocol.Quit());
        Assert.Equal("""{"t":"restore_taskbar","v":1}""", ShellHelperProtocol.RestoreTaskbar());
        Assert.Equal("""{"t":"game_mode","v":1,"on":true}""", ShellHelperProtocol.GameMode(true));
        Assert.Equal("""{"t":"config","v":1}""", ShellHelperProtocol.Config(null));
        Assert.Equal("""{"t":"config","v":1,"journal":"C:\\Data\\taskbar-hidden.json"}""", ShellHelperProtocol.Config(@"C:\Data\taskbar-hidden.json"));
    }

    // The helper writes its keys sorted (serde_json's map), so these are the exact lines it sends.
    [Fact]
    public void TheHelperLinesParse()
    {
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.Hello) { Pid = 9 }, ShellHelperProtocol.Parse("""{"pid":9,"t":"hello","v":1}"""));
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.Ready), ShellHelperProtocol.Parse("""{"surfaces":[],"t":"ready","v":1}"""));
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.Pong) { Seq = ulong.MaxValue }, ShellHelperProtocol.Parse("""{"seq":18446744073709551615,"t":"pong","v":1}"""));
        Assert.Equal(
            new ShellHelperMessage(ShellHelperMessageKind.State) { TaskbarHidden = true, AppBarPx = 48 },
            ShellHelperProtocol.Parse("""{"appbar_px":48,"surfaces":["dock"],"t":"state","taskbar_hidden":true,"v":1}"""));
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.Fault) { Code = "explorer_hung" }, ShellHelperProtocol.Parse("""{"code":"explorer_hung","t":"fault","v":1}"""));
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.Action) { Code = "open_launcher" }, ShellHelperProtocol.Parse("""{"args":null,"name":"open_launcher","t":"action","v":1}"""));
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.SettingsPatch) { Payload = """{"pins":[]}""" }, ShellHelperProtocol.Parse("""{"patch":{"pins":[]},"t":"settings_patch","v":1}"""));
        Assert.Equal(
            new ShellHelperMessage(ShellHelperMessageKind.Action) { Code = "reveal_path", Payload = """{"path":"C:\\a.exe"}""" },
            ShellHelperProtocol.Parse("""{"args":{"path":"C:\\a.exe"},"name":"reveal_path","t":"action","v":1}"""));
    }

    [Theory]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData("not json")]
    [InlineData("[1]")]
    [InlineData("""{"t":"hello"}""")]
    [InlineData("""{"t":"hello","v":2,"pid":1}""")]
    [InlineData("""{"t":"hello","v":"1","pid":1}""")]
    [InlineData("""{"v":1,"pid":1}""")]
    [InlineData("""{"t":7,"v":1}""")]
    [InlineData("""{"t":"warp","v":1}""")]
    [InlineData("""{"t":"pong","v":1,"seq":1""")]
    public void LinesTheHostCannotUseAreNull(string line) => Assert.Null(ShellHelperProtocol.Parse(line));

    [Fact]
    public void AnOverlongLineIsNull() =>
        Assert.Null(ShellHelperProtocol.Parse("{\"t\":\"ready\",\"v\":1,\"x\":\"" + new string('a', ShellHelperProtocol.MaxLineBytes) + "\"}"));

    // The helper writes the journal Flash.exe already reads (journal_tests.rs has the same bytes).
    [Fact]
    public void TheHelperJournalReadsAsFlashExeMark()
    {
        Assert.Equal(new TaskbarMark(3), FileTaskbarSentinel.Parse("""{"taskbar_hidden":true,"pid":1234,"prior_state":3}"""u8));
        Assert.Equal(new TaskbarMark(null), FileTaskbarSentinel.Parse("""{"taskbar_hidden":true,"pid":1234}"""u8));
    }

    [Fact]
    public void RestartsBackOffOneTwoFourThenGiveUp()
    {
        var policy = new ShellHelperRestartPolicy();
        Assert.Equal(TimeSpan.FromSeconds(1), policy.NextDelay(_t0));
        Assert.Equal(TimeSpan.FromSeconds(2), policy.NextDelay(_t0.AddSeconds(5)));
        Assert.Equal(TimeSpan.FromSeconds(4), policy.NextDelay(_t0.AddSeconds(10)));
        Assert.Null(policy.NextDelay(_t0.AddSeconds(20)));
    }

    [Fact]
    public void OldRestartsLeaveTheWindow()
    {
        var policy = new ShellHelperRestartPolicy();
        _ = policy.NextDelay(_t0);
        _ = policy.NextDelay(_t0.AddSeconds(1));
        _ = policy.NextDelay(_t0.AddSeconds(2));
        // The first restart is 60 s old: one slot is free again, with the third backoff step.
        Assert.Equal(TimeSpan.FromSeconds(4), policy.NextDelay(_t0.AddSeconds(60)));
        Assert.Null(policy.NextDelay(_t0.AddSeconds(60.5)));
        // A quiet minute later every slot is free.
        Assert.Equal(TimeSpan.FromSeconds(1), policy.NextDelay(_t0.AddSeconds(200)));
    }

    [Fact]
    public void HandshakePingAndQuit()
    {
        var s = new ShellHelperSupervisor(@"C:\Data\taskbar-hidden.json");
        Assert.Null(s.Ping());
        Assert.True(s.Start());
        Assert.False(s.Start());
        Assert.Equal(ShellHelperPhase.Starting, s.Phase);

        var (hello, replies) = s.OnLine("""{"pid":42,"t":"hello","v":1}""");
        Assert.Equal(ShellHelperMessageKind.Hello, hello?.Kind);
        Assert.Equal(42, s.HelperPid);
        Assert.Equal(new[] { ShellHelperProtocol.Config(@"C:\Data\taskbar-hidden.json") }, replies);

        Assert.Empty(s.OnLine("""{"surfaces":[],"t":"ready","v":1}""").Replies);
        Assert.Equal(ShellHelperPhase.Ready, s.Phase);

        Assert.Equal("""{"t":"ping","v":1,"seq":1}""", s.Ping());
        Assert.False(s.PingAnswered);
        Assert.Null(s.Ping());
        _ = s.OnLine("""{"seq":7,"t":"pong","v":1}""");
        Assert.False(s.PingAnswered);
        _ = s.OnLine("""{"seq":1,"t":"pong","v":1}""");
        Assert.True(s.PingAnswered);
        Assert.Equal("""{"t":"ping","v":1,"seq":2}""", s.Ping());

        Assert.Equal(ShellHelperProtocol.Quit(), s.Quit());
        Assert.Null(s.Quit());
        Assert.Equal(new ShellHelperExit(ShellHelperExitAction.None, TimeSpan.Zero), s.OnExited(_t0));
        Assert.Equal(ShellHelperPhase.Stopped, s.Phase);
        Assert.Equal(0, s.HelperPid);
    }

    [Fact]
    public void StateLinesAreKept()
    {
        var s = new ShellHelperSupervisor(null);
        _ = s.Start();
        _ = s.OnLine("""{"appbar_px":0,"surfaces":[],"t":"state","taskbar_hidden":false,"v":1}""");
        Assert.Equal(new ShellHelperMessage(ShellHelperMessageKind.State), s.LastState);
    }

    [Fact]
    public void ACrashRestartsWithBackoffUntilItGivesUp()
    {
        var s = new ShellHelperSupervisor(null);
        var delays = new List<TimeSpan>();
        for (var i = 0; i < 3; i++)
        {
            Assert.True(s.Start());
            var exit = s.OnExited(_t0.AddSeconds(i));
            Assert.Equal(ShellHelperExitAction.Restart, exit.Action);
            delays.Add(exit.Delay);
        }
        Assert.Equal(new[] { TimeSpan.FromSeconds(1), TimeSpan.FromSeconds(2), TimeSpan.FromSeconds(4) }, delays);
        Assert.True(s.Start());
        Assert.Equal(ShellHelperExitAction.GiveUp, s.OnExited(_t0.AddSeconds(4)).Action);
        Assert.Equal(ShellHelperPhase.GaveUp, s.Phase);
        Assert.False(s.Start());
        Assert.Equal(ShellHelperExitAction.None, s.OnExited(_t0.AddSeconds(5)).Action);
    }

    [Fact]
    public void ACrashDuringTheHandshakeIsACrash()
    {
        var s = new ShellHelperSupervisor(null);
        _ = s.Start();
        _ = s.OnLine("""{"pid":5,"t":"hello","v":1}""");
        Assert.Equal(ShellHelperExitAction.Restart, s.OnExited(_t0).Action);
        // A stale line from the dead helper changes nothing.
        Assert.Empty(s.OnLine("""{"surfaces":[],"t":"ready","v":1}""").Replies);
        Assert.Equal(ShellHelperPhase.Stopped, s.Phase);
    }

    [Fact]
    public void AHelloAfterTheHandshakeIsNotAnsweredAgain()
    {
        var s = new ShellHelperSupervisor(null);
        _ = s.Start();
        _ = s.OnLine("""{"pid":5,"t":"hello","v":1}""");
        _ = s.OnLine("""{"surfaces":[],"t":"ready","v":1}""");
        Assert.Empty(s.OnLine("""{"pid":6,"t":"hello","v":1}""").Replies);
        Assert.Equal(5, s.HelperPid);
    }

    [Fact]
    public void LinesAreReadWithTheirEndingsAndABound()
    {
        var overlong = new string('x', ShellHelperProtocol.MaxLineBytes + 10);
        using var reader = new StringReader("a\r\nb\n\n" + overlong + "\nc\n" + overlong);
        Assert.Equal("a", ShellHelperSupervisor.ReadLine(reader));
        Assert.Equal("b", ShellHelperSupervisor.ReadLine(reader));
        Assert.Equal("", ShellHelperSupervisor.ReadLine(reader));
        Assert.Equal("", ShellHelperSupervisor.ReadLine(reader));
        Assert.Equal("c", ShellHelperSupervisor.ReadLine(reader));
        Assert.Equal("", ShellHelperSupervisor.ReadLine(reader));
        Assert.Null(ShellHelperSupervisor.ReadLine(reader));
    }

    [Fact]
    public void AFinalLineWithoutANewlineIsRead()
    {
        using var reader = new StringReader("""{"pid":1,"t":"hello","v":1}""");
        Assert.Equal("""{"pid":1,"t":"hello","v":1}""", ShellHelperSupervisor.ReadLine(reader));
        Assert.Null(ShellHelperSupervisor.ReadLine(reader));
    }

    // The same text the helper's config_tests read back (flash-shell/src/dock/config_tests.rs).
    [Fact]
    public void TheSettingsCarryTheDockTheThemeAndPinIcons()
    {
        var dock = DockSettings.Default with
        {
            Enabled = true,
            Edge = DockEdge.Left,
            Glass = DockGlassMode.TrueBlack,
            GlassOpacity = 0.7,
            Pins = [new DockPin(@"C:\Apps\a.exe", @"c:\apps\a.exe", "A")],
            Stacks = [@"C:\Users\x\Downloads"],
        };
        var icons = new Dictionary<string, string> { [@"c:\apps\a.exe"] = @"C:\i\a.png" };

        var json = ShellHelperProtocol.Settings(dock, dark: false, icons);

        using var doc = System.Text.Json.JsonDocument.Parse(json);
        var d = doc.RootElement.GetProperty("dock");
        Assert.True(d.GetProperty("enabled").GetBoolean());
        Assert.Equal("Left", d.GetProperty("edge").GetString());
        Assert.Equal("TrueBlack", d.GetProperty("glass").GetString());
        Assert.Equal(0.7, d.GetProperty("glass_opacity").GetDouble());
        Assert.Equal(@"C:\i\a.png", d.GetProperty("icons").GetProperty(@"c:\apps\a.exe").GetString());
        Assert.False(doc.RootElement.GetProperty("theme").GetProperty("dark").GetBoolean());
        // A system-following theme leaves "dark" out, so the helper reads the system's own.
        using var system = System.Text.Json.JsonDocument.Parse(ShellHelperProtocol.Settings(dock, dark: null, null));
        Assert.False(system.RootElement.GetProperty("theme").TryGetProperty("dark", out _));
        Assert.False(system.RootElement.GetProperty("dock").TryGetProperty("icons", out _));
    }

    [Fact]
    public void ConfigCarriesTheSettingsAndTheWatchdogFlag()
    {
        Assert.Equal("""{"t":"config","v":1,"journal":"j","settings":{"dock":{}},"watchdog":true}""", ShellHelperProtocol.Config("j", """{"dock":{}}""", watchdog: true));
        Assert.Equal("""{"t":"config","v":1,"settings":{}}""", ShellHelperProtocol.Config(null, "{}", watchdog: false));
    }

    [Fact]
    public void TheHandshakeAnswersWithTheLatestConfig()
    {
        var s = new ShellHelperSupervisor("j");
        Assert.True(s.Start());
        // Before hello nothing is sent; the handshake carries it.
        Assert.Null(s.Configure("first"));
        Assert.Null(s.WhenRunning(ShellHelperProtocol.GameMode(true)));
        var (_, replies) = s.OnLine("""{"pid":4,"t":"hello","v":1}""");
        Assert.Equal(["first"], replies);
        Assert.Equal("second", s.Configure("second"));
        Assert.Equal(ShellHelperProtocol.GameMode(true), s.WhenRunning(ShellHelperProtocol.GameMode(true)));
        _ = s.Quit();
        Assert.Null(s.Configure("third"));
    }

    [Fact]
    public void AnUnchangedConfigIsNotSentAgain()
    {
        var s = new ShellHelperSupervisor("j");
        Assert.True(s.Start());
        _ = s.Configure("same");
        var (_, replies) = s.OnLine("""{"pid":4,"t":"hello","v":1}""");
        Assert.Equal(["same"], replies);
        // A timer tick re-syncs the shell with the same settings; the helper must not restyle for it.
        Assert.Null(s.Configure("same"));
        Assert.Equal("changed", s.Configure("changed"));
        Assert.Null(s.Configure("changed"));
        // A restarted helper hears the config again in its handshake.
        _ = s.OnExited(DateTimeOffset.UnixEpoch);
        Assert.True(s.Start());
        var (_, again) = s.OnLine("""{"pid":5,"t":"hello","v":1}""");
        Assert.Equal(["changed"], again);
        Assert.Null(s.Configure("changed"));
    }

    private static DockPin? PinFor(string path) => new(path, DockKeys.Normalize(path), Path.GetFileNameWithoutExtension(path));

    [Fact]
    public void DockPatchesPinUnpinAndReorder()
    {
        var a = new DockPin("a.exe", "a.exe", "A");
        var b = new DockPin("b.exe", "b.exe", "B");
        var c = new DockPin("c.exe", "c.exe", "C");
        var dock = DockSettings.Default with { Pins = [a, b, c] };

        var reordered = ShellDockPatch.Apply(dock, """{"op":"reorder","order":["c.exe","a.exe"]}""", PinFor);
        Assert.Equal([c, a, b], reordered!.Pins);
        var unpinned = ShellDockPatch.Apply(dock, """{"op":"unpin","match":"B.EXE"}""", PinFor);
        Assert.Equal([a, c], unpinned!.Pins);
        var pinned = ShellDockPatch.Apply(dock, """{"op":"pin","target":"shell:AppsFolder\\T!App","match":"T!App","label":"Terminal"}""", PinFor);
        Assert.Equal(new DockPin(@"shell:AppsFolder\T!App", "t!app", "Terminal"), pinned!.Pins[^1]);
        var dropped = ShellDockPatch.Apply(dock, """{"op":"pin_path","path":"D:\\Tools\\x.exe"}""", PinFor);
        Assert.Equal(@"d:\tools\x.exe", dropped!.Pins[^1].MatchKey);
        // Pinning an app that is already pinned never shows it twice.
        var again = ShellDockPatch.Apply(dock, """{"op":"pin","target":"a.exe","match":"a.exe","label":"A"}""", PinFor);
        Assert.Equal(3, again!.Pins.Count);
    }

    [Fact]
    public void DockPatchesAddAndRemoveStacksOnce()
    {
        var dock = DockSettings.Default;
        var added = ShellDockPatch.Apply(dock, """{"op":"add_stack","path":"C:\\Down"}""", PinFor)!;
        Assert.Equal([@"C:\Down"], added.Stacks);
        Assert.Same(added, ShellDockPatch.Apply(added, """{"op":"add_stack","path":"c:\\down"}""", PinFor));
        Assert.Empty(ShellDockPatch.Apply(added, """{"op":"remove_stack","path":"C:\\DOWN"}""", PinFor)!.Stacks);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("not json")]
    [InlineData("[]")]
    [InlineData("""{"op":"explode"}""")]
    [InlineData("""{"op":"pin"}""")]
    [InlineData("""{"op":"reorder","order":5}""")]
    public void UnusableDockPatchesChangeNothing(string? patch) =>
        Assert.Null(ShellDockPatch.Apply(DockSettings.Default, patch, PinFor));

    [Fact]
    public void ADroppedFileThatCannotBePinnedChangesNothing() =>
        Assert.Null(ShellDockPatch.Apply(DockSettings.Default, """{"op":"pin_path","path":"x"}""", _ => null));
}

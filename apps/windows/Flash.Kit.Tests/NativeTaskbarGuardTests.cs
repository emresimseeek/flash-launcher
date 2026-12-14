using Flash.Kit.DesktopShell;

namespace Flash.Kit.Tests;

/// <summary>The native taskbar guard against a recorded fake taskbar: the real desktop taskbar is never touched.</summary>
public sealed class NativeTaskbarGuardTests : IDisposable
{
    private const uint Visible = 0;
    private const uint AutoHide = TaskbarState.AutoHide;
    private readonly string _dir;

    public NativeTaskbarGuardTests()
    {
        _dir = Path.Combine(Path.GetTempPath(), $"flash-taskbar-{Guid.NewGuid():N}");
        _ = Directory.CreateDirectory(_dir);
    }

    public void Dispose()
    {
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
            // A scanner may still hold a file; the temp folder is cleaned by the system.
        }
    }

    private string MarkFile => Path.Combine(_dir, "taskbar-hidden.json");

    [Fact]
    public void TheMarkIsWrittenBeforeTheHideAndRemovedAfterTheShow()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        Assert.True(guard.Hide());
        Assert.True(guard.IsHidden && sentinel.IsSet);
        Assert.Equal(new TaskbarMark(Visible), sentinel.Mark);
        Assert.Equal(["state 1 marked=True", "hide marked=True"], taskbar.Calls);
        guard.Restore();
        Assert.False(guard.IsHidden || sentinel.IsSet);
        Assert.Equal(["state 1 marked=True", "hide marked=True", "state 0 marked=True", "show marked=True"], taskbar.Calls);
        guard.Restore();
        Assert.Equal(4, taskbar.Calls.Count);
    }

    [Fact]
    public void HidingReleasesTheWorkAreaByTurningAutoHideOnAndRestoringPutsTheUsersStateBack()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        Assert.Equal(AutoHide, taskbar.State);
        guard.Restore();
        Assert.Equal(Visible, taskbar.State);
    }

    [Fact]
    public void AnAutoHidingTaskbarKeepsItsStateUntouched()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = AutoHide };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        Assert.DoesNotContain(taskbar.Calls, c => c.StartsWith("state", StringComparison.Ordinal));
        guard.Restore();
        Assert.Equal(AutoHide, taskbar.State);
        Assert.False(sentinel.IsSet);
    }

    [Fact]
    public void ThePriorStateIsReadOnceSoAHideAgainNeverRemembersTheDocksOwnAutoHide()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        // Explorer restarted and showed its taskbar: the shell asks the dock to hide it again.
        _ = guard.Hide();
        _ = guard.Hide();
        Assert.Equal(new TaskbarMark(Visible), sentinel.Mark);
        Assert.Equal(1, taskbar.Calls.Count(c => c.StartsWith("state", StringComparison.Ordinal)));
        guard.Restore();
        Assert.Equal(Visible, taskbar.State);
    }

    [Fact]
    public void AShellThatDroppedAutoHideGetsItBackOnTheNextHide()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        taskbar.State = Visible;
        _ = guard.Hide();
        Assert.Equal(AutoHide, taskbar.State);
        Assert.Equal(new TaskbarMark(Visible), sentinel.Mark);
    }

    [Fact]
    public void NoMarkMeansNoHide()
    {
        var sentinel = new InMemoryTaskbarSentinel { FailWrites = true };
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        Assert.False(guard.Hide());
        Assert.False(guard.IsHidden);
        Assert.Equal(Visible, taskbar.State);
        Assert.Empty(taskbar.Calls);
    }

    [Fact]
    public void WithoutExplorerTheStateIsUnknownAndNeverSet()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = null };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        Assert.True(guard.Hide());
        Assert.Equal(new TaskbarMark(null), sentinel.Mark);
        guard.Restore();
        Assert.DoesNotContain(taskbar.Calls, c => c.StartsWith("state", StringComparison.Ordinal));
    }

    [Fact]
    public void ApplyFollowsTheSwitchAndHidesAgainWhenTheShellBroughtItBack()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = AutoHide };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        guard.Apply(true);
        guard.Apply(true);
        Assert.Equal(["hide marked=True", "hide marked=True"], taskbar.Calls);
        guard.Apply(false);
        Assert.False(sentinel.IsSet);
        Assert.Equal("show marked=True", taskbar.Calls[^1]);
    }

    [Fact]
    public void AFailedRestoreKeepsTheMarkAndTheNextStartTriesAgain()
    {
        var path = MarkFile;
        var taskbar = new FakeTaskbar(null) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(path));
        _ = guard.Hide();
        taskbar.ShowWorks = false;
        guard.Restore();
        Assert.False(guard.IsHidden);
        Assert.True(File.Exists(path));
        Assert.Equal(new TaskbarMark(Visible), new FileTaskbarSentinel(path).Read());
        // The next start: Explorer is back.
        var next = new FakeTaskbar(null) { State = AutoHide };
        Assert.True(new NativeTaskbarGuard(next, new FileTaskbarSentinel(path)).RecoverStale());
        Assert.Equal(Visible, next.State);
        Assert.False(File.Exists(path));
    }

    [Fact]
    public void AStateThatDoesNotStickKeepsTheMark()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        taskbar.StateWorks = false;
        guard.Restore();
        Assert.True(sentinel.IsSet);
        taskbar.StateWorks = true;
        guard.Restore();
        Assert.False(sentinel.IsSet);
        Assert.Equal(Visible, taskbar.State);
    }

    [Fact]
    public void AnUncleanExitIsPutRightAtTheNextStartWithTheMarksStateNotTheLiveOne()
    {
        var path = MarkFile;
        var crashedBar = new FakeTaskbar(null) { State = Visible };
        var crashed = new NativeTaskbarGuard(crashedBar, new FileTaskbarSentinel(path));
        Assert.True(crashed.Hide());
        Assert.True(File.Exists(path));
        // The process dies here: the taskbar stays hidden and auto-hiding.
        var taskbar = new FakeTaskbar(null) { State = crashedBar.State };
        var next = new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(path));
        Assert.True(next.RecoverStale());
        Assert.Equal(Visible, taskbar.State);
        Assert.Equal(["state 0 marked=False", "show marked=False"], taskbar.Calls);
        Assert.False(File.Exists(path));
        Assert.False(next.RecoverStale());
        Assert.Equal(2, taskbar.Calls.Count);
    }

    [Fact]
    public void AHideOverAStaleMarkKeepsTheMarksState()
    {
        var path = MarkFile;
        Assert.True(new FileTaskbarSentinel(path).Write(new TaskbarMark(Visible)));
        // Live state is the dead run's auto-hide; the mark is the authority.
        var taskbar = new FakeTaskbar(null) { State = AutoHide };
        var guard = new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(path));
        _ = guard.Hide();
        Assert.Equal(new TaskbarMark(Visible), new FileTaskbarSentinel(path).Read());
        guard.Restore();
        Assert.Equal(Visible, taskbar.State);
    }

    [Fact]
    public void AnOlderMarkWithoutTheStateShowsTheTaskbarAndLeavesTheStateAlone()
    {
        var path = MarkFile;
        File.WriteAllText(path, "{\"taskbar_hidden\":true,\"pid\":42}");
        var taskbar = new FakeTaskbar(null) { State = AutoHide };
        Assert.True(new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(path)).RecoverStale());
        Assert.Equal(["show marked=False"], taskbar.Calls);
        Assert.Equal(AutoHide, taskbar.State);
        Assert.False(File.Exists(path));
    }

    [Theory]
    [InlineData("{\"taskbar_hidden\":true,\"pid\":7,\"prior_state\":0}", 0u)]
    [InlineData("{\"taskbar_hidden\":true,\"pid\":7,\"prior_state\":1}", 1u)]
    [InlineData("{\"taskbar_hidden\":true,\"pid\":7}", null)]
    [InlineData("{\"prior_state\":-1}", null)]
    [InlineData("{\"prior_state\":\"0\"}", null)]
    [InlineData("not json", null)]
    [InlineData("", null)]
    public void TheMarkFileReadsBackwardsCompatibly(string json, uint? prior)
    {
        File.WriteAllText(MarkFile, json);
        Assert.Equal(new TaskbarMark(prior), new FileTaskbarSentinel(MarkFile).Read());
    }

    [Fact]
    public void TheMarkFileRoundTripsThePriorState()
    {
        var sentinel = new FileTaskbarSentinel(MarkFile);
        Assert.Null(sentinel.Read());
        Assert.True(sentinel.Write(new TaskbarMark(AutoHide)));
        Assert.Equal(new TaskbarMark(AutoHide), sentinel.Read());
        Assert.Contains("\"taskbar_hidden\":true", File.ReadAllText(MarkFile), StringComparison.Ordinal);
        Assert.True(sentinel.Write(new TaskbarMark(null)));
        Assert.Equal(new TaskbarMark(null), sentinel.Read());
        sentinel.Clear();
        Assert.Null(sentinel.Read());
    }

    [Fact]
    public void RecoveryLeavesATaskbarThisRunHidesAlone()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        Assert.False(guard.RecoverStale());
        Assert.True(guard.IsHidden);
    }

    [Fact]
    public void TheWayOutShowsTheTaskbarEvenWithoutAMark()
    {
        var taskbar = new FakeTaskbar(null) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(MarkFile));
        guard.ForceRestore();
        Assert.Equal(["show marked=False"], taskbar.Calls);
        Assert.False(File.Exists(MarkFile));
    }

    [Fact]
    public void TheWayOutPutsTheMarkedStateBack()
    {
        Assert.True(new FileTaskbarSentinel(MarkFile).Write(new TaskbarMark(Visible)));
        var taskbar = new FakeTaskbar(null) { State = AutoHide };
        new NativeTaskbarGuard(taskbar, new FileTaskbarSentinel(MarkFile)).ForceRestore();
        Assert.Equal(Visible, taskbar.State);
        Assert.False(File.Exists(MarkFile));
    }

    [Fact]
    public void TheTaskbarIsNeverWantedHiddenInATestLaunchOrWithTheDockOff()
    {
        var on = DockSettings.Default with { Enabled = true, HideNativeTaskbar = true };
        Assert.True(NativeTaskbarGuard.Wanted(on, testLaunch: false));
        Assert.False(NativeTaskbarGuard.Wanted(on, testLaunch: true));
        Assert.False(NativeTaskbarGuard.Wanted(on with { Enabled = false }, false));
        Assert.False(NativeTaskbarGuard.Wanted(on with { HideNativeTaskbar = false }, false));
    }

    [Fact]
    public void RestoreRunsSafelyFromManyThreads()
    {
        var sentinel = new InMemoryTaskbarSentinel();
        var taskbar = new FakeTaskbar(sentinel) { State = Visible };
        var guard = new NativeTaskbarGuard(taskbar, sentinel);
        _ = guard.Hide();
        Parallel.For(0, 16, _ => guard.Restore());
        Assert.Equal(1, taskbar.Calls.Count(c => c.StartsWith("show", StringComparison.Ordinal)));
        Assert.False(guard.IsHidden);
    }

    [Theory]
    [InlineData(null, false)]
    [InlineData(0u, true)]
    [InlineData(1u, false)]
    [InlineData(2u, true)]
    [InlineData(3u, false)]
    public void AutoHideIsNeededOnlyWhenTheKnownStateLacksIt(uint? prior, bool needed) =>
        Assert.Equal(needed, TaskbarState.NeedsAutoHide(prior));

    private sealed class FakeTaskbar(InMemoryTaskbarSentinel? sentinel) : INativeTaskbarVisibility
    {
        private readonly object _gate = new();

        public List<string> Calls { get; } = [];

        /// <summary>Explorer's state; null while Explorer is not there.</summary>
        public uint? State { get; set; }

        public bool ShowWorks { get; set; } = true;

        public bool StateWorks { get; set; } = true;

        public int Hide()
        {
            Record("hide");
            return 2;
        }

        public bool Show()
        {
            Record("show");
            return ShowWorks;
        }

        public uint? ReadState() => State;

        public bool WriteState(uint state)
        {
            Record(FormattableString.Invariant($"state {state}"));
            if (State is null || !StateWorks)
            {
                return false;
            }
            State = state;
            return true;
        }

        private void Record(string verb)
        {
            lock (_gate)
            {
                Calls.Add($"{verb} marked={sentinel?.IsSet == true}");
            }
        }
    }
}

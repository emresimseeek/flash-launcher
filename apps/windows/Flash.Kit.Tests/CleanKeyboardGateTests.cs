using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class CleanKeyboardGateTests
{
    [Fact]
    public void LockedGateSwallowsKeyDownsAndPassesKeyUps()
    {
        var gate = new CleanKeyboardGate();
        gate.Arm(deadlineMs: 10_000);

        Assert.Equal(CleanKeyboardKeyAction.Swallow, gate.Decide(isKeyUp: false, nowMs: 1_000));
        // The Ctrl and Alt of the shortcut that started the lock are released while it is on.
        Assert.Equal(CleanKeyboardKeyAction.Pass, gate.Decide(isKeyUp: true, nowMs: 1_000));
    }

    [Fact]
    public void OpenGatePassesEverything()
    {
        var gate = new CleanKeyboardGate();
        Assert.False(gate.IsArmed);
        Assert.Equal(CleanKeyboardKeyAction.Pass, gate.Decide(isKeyUp: false, nowMs: 1_000));

        gate.Arm(deadlineMs: 10_000);
        gate.Disarm();
        Assert.Equal(CleanKeyboardKeyAction.Pass, gate.Decide(isKeyUp: false, nowMs: 1_000));
    }

    [Fact]
    public void KeysPassAtTheDeadlineEvenBeforeTheOverlayUnlocks()
    {
        var gate = new CleanKeyboardGate();
        gate.Arm(deadlineMs: 10_000);

        Assert.Equal(CleanKeyboardKeyAction.Swallow, gate.Decide(isKeyUp: false, nowMs: 9_999));
        Assert.Equal(CleanKeyboardKeyAction.PassExpired, gate.Decide(isKeyUp: false, nowMs: 10_000));
    }

    [Fact]
    public void DeadlineTimerOpensTheGateOnceWithNoKeyPressed()
    {
        var gate = new CleanKeyboardGate();
        gate.Arm(deadlineMs: 10_000);

        Assert.False(gate.Expire(nowMs: 9_999));
        Assert.True(gate.IsArmed);
        Assert.True(gate.Expire(nowMs: 10_050));
        Assert.False(gate.IsArmed);
        Assert.False(gate.Expire(nowMs: 10_100));
        Assert.Equal(CleanKeyboardKeyAction.Pass, gate.Decide(isKeyUp: false, nowMs: 10_100));
    }

    [Fact]
    public void DeadlineUnlockMatchesTheModel()
    {
        var driver = new GateDriver();
        var model = new CleanKeyboardModel();
        Assert.True(model.Engage(30, nowMs: 1_000, driver));
        Assert.Equal(31_000, model.DeadlineMs);
        Assert.True(driver.Gate.IsArmed);

        // The UI thread is stalled: only the hook thread's timer runs, and it opens the gate on time.
        Assert.False(driver.Gate.Expire(nowMs: 30_999));
        Assert.True(driver.Gate.Expire(nowMs: 31_000));

        // When the overlay's thread catches up, the model unlocks from the same deadline.
        model.Tick(31_200, driver);
        Assert.False(model.IsLocked);
        Assert.Equal(1, driver.ReleaseCalls);
    }

    [Fact]
    public void EngagingAgainWhileLockedMovesTheDeadline()
    {
        var driver = new GateDriver();
        var model = new CleanKeyboardModel();
        Assert.True(model.Engage(30, nowMs: 1_000, driver));
        Assert.True(model.Engage(120, nowMs: 5_000, driver));

        Assert.Equal(125_000, model.DeadlineMs);
        Assert.Equal(125_000, driver.LastDeadlineMs);
        Assert.Equal(CleanKeyboardKeyAction.Swallow, driver.Gate.Decide(isKeyUp: false, nowMs: 40_000));
        model.Tick(40_000, driver);
        Assert.True(model.IsLocked);
    }

    [Fact]
    public void TimerFailureLeavesTheModelUnlockedWithNothingInstalled()
    {
        var driver = new StepDriver(timerStarts: false);
        var model = new CleanKeyboardModel();

        Assert.False(model.Engage(60, nowMs: 1_000, driver));
        Assert.False(model.IsLocked);
        Assert.Equal(0, model.DeadlineMs);
        Assert.Equal(0, model.RemainingMs);
        Assert.False(driver.HookInstalled);
        Assert.False(driver.Gate.IsArmed);
        Assert.Equal(1, driver.UndoCalls);
        Assert.Equal(0, driver.LiveBrushes);
        Assert.False(driver.WindowExists);
    }

    [Fact]
    public void FullStartArmsTheGateAndReleaseTearsAllDown()
    {
        var driver = new StepDriver(timerStarts: true);
        var model = new CleanKeyboardModel();

        Assert.True(model.Engage(60, nowMs: 1_000, driver));
        Assert.True(driver.HookInstalled);
        Assert.True(driver.Gate.IsArmed);

        model.Unlock(driver);
        Assert.False(driver.HookInstalled);
        Assert.False(driver.Gate.IsArmed);
        Assert.Equal(0, driver.LiveBrushes);
    }

    [Fact]
    public void StartupStopsAtTheFirstFailedStep()
    {
        var ran = new List<string>();
        var undone = 0;
        var ok = OverlayStartup.Run(
            () => undone++,
            () => { ran.Add("brushes"); return true; },
            () => { ran.Add("window"); return false; },
            () => { ran.Add("hook"); return true; });

        Assert.False(ok);
        Assert.Equal(new[] { "brushes", "window" }, ran);
        Assert.Equal(1, undone);
    }

    private sealed class GateDriver : ICleanKeyboardDriver
    {
        public CleanKeyboardGate Gate { get; } = new();

        public long LastDeadlineMs { get; private set; }

        public int ReleaseCalls { get; private set; }

        public bool EngageHook(long deadlineMs)
        {
            LastDeadlineMs = deadlineMs;
            Gate.Arm(deadlineMs);
            return true;
        }

        public void RefreshOverlay()
        {
        }

        public void ReleaseHook()
        {
            Gate.Disarm();
            ReleaseCalls++;
        }
    }

    // Mirrors the Win32 overlay's engage order with the same startup runner.
    private sealed class StepDriver(bool timerStarts) : ICleanKeyboardDriver
    {
        public CleanKeyboardGate Gate { get; } = new();

        public bool HookInstalled { get; private set; }

        public bool WindowExists { get; private set; }

        public int LiveBrushes { get; private set; }

        public int UndoCalls { get; private set; }

        public bool EngageHook(long deadlineMs)
        {
            if (!OverlayStartup.Run(
                ReleaseHook,
                () => { LiveBrushes = 4; return true; },
                () => { WindowExists = true; return true; },
                () => timerStarts,
                () => { HookInstalled = true; return true; }))
            {
                return false;
            }
            Gate.Arm(deadlineMs);
            return true;
        }

        public void RefreshOverlay()
        {
        }

        public void ReleaseHook()
        {
            UndoCalls++;
            Gate.Disarm();
            HookInstalled = false;
            WindowExists = false;
            LiveBrushes = 0;
        }
    }
}

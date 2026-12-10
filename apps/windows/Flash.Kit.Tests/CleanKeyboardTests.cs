using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class CleanKeyboardTests
{
    [Fact]
    public void DurationClampAndAutoUnlock_NeverLeavesUserStuck()
    {
        Assert.Equal(10, CleanKeyboardModel.ClampDurationSeconds(1));
        Assert.Equal(180, CleanKeyboardModel.ClampDurationSeconds(999));
        Assert.Equal(60, CleanKeyboardModel.ClampDurationSeconds(60));

        var driver = new FakeDriver();
        var model = new CleanKeyboardModel();

        Assert.False(model.IsLocked);
        Assert.True(model.Engage(30, nowMs: 1_000, driver));
        Assert.True(model.IsLocked);
        Assert.Equal(30_000, model.RemainingMs);
        Assert.Equal("00:30", CleanKeyboardModel.FormatCountdown(model.RemainingMs));

        model.RecordBlockedKey(driver);
        model.RecordBlockedKey(driver);
        Assert.Equal(2, model.BlockedKeyCount);

        model.Tick(16_000, driver);
        Assert.True(model.IsLocked);
        Assert.Equal(15_000, model.RemainingMs);

        // Reaching timeout automatically unlocks and releases the hook.
        model.Tick(31_000, driver);
        Assert.False(model.IsLocked);
        Assert.Equal(1, driver.ReleaseCalls);
    }

    [Fact]
    public void HoldToUnlock_ProgressesResetsOnCancelAndUnlocksAt1500Ms()
    {
        var driver = new FakeDriver();
        var model = new CleanKeyboardModel();
        Assert.True(model.Engage(120, nowMs: 1_000, driver));

        model.BeginHoldUnlock(2_000, driver);
        model.Tick(2_750, driver);
        Assert.True(model.IsLocked);
        Assert.Equal(0.5, model.HoldProgress01, precision: 2);

        // Releasing early resets hold progress without unlocking.
        model.CancelHoldUnlock(driver);
        Assert.True(model.IsLocked);
        Assert.False(model.IsHoldingUnlock);
        Assert.Equal(0.0, model.HoldProgress01);

        // Holding full 1,500 ms unlocks immediately.
        model.BeginHoldUnlock(3_000, driver);
        model.Tick(4_500, driver);
        Assert.False(model.IsLocked);
        Assert.Equal(1, driver.ReleaseCalls);
    }

    [Fact]
    public void ShutdownAndActions_ForceUnlockAndMatchMetadata()
    {
        var driver = new FakeDriver();
        var model = new CleanKeyboardModel();
        Assert.True(model.Engage(60, nowMs: 0, driver));
        model.Shutdown(driver);
        Assert.False(model.IsLocked);
        Assert.Equal(1, driver.ReleaseCalls);

        var actions = CleanKeyboardAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(CleanKeyboardActionKind.Toggle60s, CleanKeyboardAction.Match(actions[0]));
        Assert.Equal('L', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(CleanKeyboardActionKind.Lock30s, CleanKeyboardAction.Match(actions[1]));
        Assert.Equal(CleanKeyboardActionKind.Lock120s, CleanKeyboardAction.Match(actions[2]));

        var bounds = CleanKeyboardModel.CenteredBounds(new CleanKeyboardBounds(0, 0, 1920, 1080));
        Assert.Equal(770, bounds.X);
        Assert.Equal(442, bounds.Y);
        Assert.Equal(380, bounds.Width);
        Assert.Equal(196, bounds.Height);
    }

    private sealed class FakeDriver : ICleanKeyboardDriver
    {
        public int EngageCalls { get; private set; }

        public int RefreshCalls { get; private set; }

        public int ReleaseCalls { get; private set; }

        public long LastDeadlineMs { get; private set; }

        public bool EngageHook(long deadlineMs)
        {
            EngageCalls++;
            LastDeadlineMs = deadlineMs;
            return true;
        }

        public void RefreshOverlay() => RefreshCalls++;

        public void ReleaseHook() => ReleaseCalls++;
    }
}

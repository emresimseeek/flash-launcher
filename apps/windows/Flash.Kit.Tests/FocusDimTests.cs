using Flash.Kit.FocusDim;

namespace Flash.Kit.Tests;

public sealed class FocusDimTests
{
    private sealed class FakeDriver : IFocusDimDriver
    {
        public bool FailEnsure { get; set; }
        public bool OverlayExists { get; private set; }
        public bool OverlayVisible { get; private set; }
        public byte LastAlpha { get; private set; }
        public nint LastBehindHwnd { get; private set; }
        public int HideCount { get; private set; }
        public int DestroyCount { get; private set; }

        public bool EnsureOverlay(byte alphaByte)
        {
            if (FailEnsure)
            {
                return false;
            }
            OverlayExists = true;
            LastAlpha = alphaByte;
            return true;
        }

        public bool UpdateAlpha(byte alphaByte)
        {
            if (!OverlayExists)
            {
                return false;
            }
            LastAlpha = alphaByte;
            return true;
        }

        public bool PlaceBehindForeground(nint foregroundHwnd)
        {
            if (!OverlayExists || foregroundHwnd == 0)
            {
                return false;
            }
            OverlayVisible = true;
            LastBehindHwnd = foregroundHwnd;
            return true;
        }

        public void HideOverlay()
        {
            OverlayVisible = false;
            HideCount++;
        }

        public void DestroyOverlay()
        {
            OverlayExists = false;
            OverlayVisible = false;
            LastBehindHwnd = 0;
            DestroyCount++;
        }
    }

    [Fact]
    public void ClampOpacityAndToAlphaByte_StayWithinConfiguredBounds()
    {
        Assert.Equal(0.15, FocusDimModel.ClampOpacity(0.01));
        Assert.Equal(0.15, FocusDimModel.ClampOpacity(-0.5));
        Assert.Equal(0.80, FocusDimModel.ClampOpacity(0.99));
        Assert.Equal(0.45, FocusDimModel.ClampOpacity(double.NaN));
        Assert.Equal(0.45, FocusDimModel.ClampOpacity(double.PositiveInfinity));

        Assert.Equal((byte)38, FocusDimModel.ToAlphaByte(0.15));
        Assert.Equal((byte)64, FocusDimModel.ToAlphaByte(FocusDimMetrics.PresetSubtle));
        Assert.Equal((byte)115, FocusDimModel.ToAlphaByte(FocusDimMetrics.PresetFocus));
        Assert.Equal((byte)166, FocusDimModel.ToAlphaByte(FocusDimMetrics.PresetDeep));
        Assert.Equal((byte)204, FocusDimModel.ToAlphaByte(0.80));
    }

    [Fact]
    public void EnableDisableToggle_AndSummaryFormatting()
    {
        var driver = new FakeDriver();
        var model = new FocusDimModel(selfProcessId: 100);

        Assert.False(model.IsEnabled);
        Assert.Equal("Off", model.FormatSummary());

        Assert.True(model.Toggle(driver, foregroundPid: 200, foregroundHwnd: 0x1234));
        Assert.True(model.IsEnabled);
        Assert.True(driver.OverlayExists);
        Assert.True(driver.OverlayVisible);
        Assert.Equal((nint)0x1234, driver.LastBehindHwnd);
        Assert.Equal((byte)115, driver.LastAlpha);
        Assert.Equal("Focus Dim \u00B7 45%", model.FormatSummary());

        Assert.False(model.Toggle(driver));
        Assert.False(model.IsEnabled);
        Assert.False(driver.OverlayExists);
        Assert.Equal(1, driver.DestroyCount);
        Assert.Equal("Off", model.FormatSummary());
    }

    [Fact]
    public void StepOpacityAndPresets_UpdateActiveOverlay()
    {
        var driver = new FakeDriver();
        var model = new FocusDimModel(selfProcessId: 100);

        // Selecting a preset enables Focus Dimmer when off.
        _ = model.SetOpacity(FocusDimMetrics.PresetSubtle, driver, enableIfDisabled: true, foregroundPid: 200, foregroundHwnd: 0x2222);
        Assert.True(model.IsEnabled);
        Assert.Equal(0.25, model.Opacity);
        Assert.Equal("Focus Dim \u00B7 25%", model.FormatSummary());
        Assert.Equal((byte)64, driver.LastAlpha);

        _ = model.StepOpacity(FocusDimMetrics.OpacityStep, driver);
        Assert.Equal(0.35, model.Opacity);

        _ = model.StepOpacity(-0.50, driver);
        Assert.Equal(0.15, model.Opacity);
        Assert.Equal((byte)38, driver.LastAlpha);

        _ = model.SetOpacity(FocusDimMetrics.PresetDeep, driver);
        Assert.Equal(0.65, model.Opacity);
        Assert.Equal("Focus Dim \u00B7 65%", model.FormatSummary());
        Assert.Equal((byte)166, driver.LastAlpha);
    }

    [Fact]
    public void FlashOwnPidAndExcludedTargets_NeverDimAndHideOverlay()
    {
        var driver = new FakeDriver();
        var model = new FocusDimModel(selfProcessId: 4242);
        model.ExcludeProcess(777);
        model.ExcludeWindow(0x9999);

        Assert.True(model.Enable(driver, foregroundPid: 200, foregroundHwnd: 0x1001));
        Assert.True(driver.OverlayVisible);

        // Flash's own PID is always excluded, even if IncludeProcess is called on it.
        model.IncludeProcess(4242);
        Assert.False(model.ShouldDim(4242, 0x1002));
        model.OnForegroundChanged(4242, 0x1002, driver);
        Assert.False(driver.OverlayVisible);

        // Excluded PID hides overlay.
        Assert.False(model.ShouldDim(777, 0x1003));
        model.OnForegroundChanged(777, 0x1003, driver);
        Assert.False(driver.OverlayVisible);

        // Excluded HWND hides overlay.
        Assert.False(model.ShouldDim(200, 0x9999));
        model.OnForegroundChanged(200, 0x9999, driver);
        Assert.False(driver.OverlayVisible);

        // Normal window restores overlay behind it.
        model.OnForegroundChanged(300, 0x5555, driver);
        Assert.True(driver.OverlayVisible);
        Assert.Equal((nint)0x5555, driver.LastBehindHwnd);

        // Shutdown destroys overlay immediately.
        model.Shutdown(driver);
        Assert.False(model.IsEnabled);
        Assert.False(driver.OverlayExists);
        Assert.Equal(1, driver.DestroyCount);
    }

    [Fact]
    public void EnsureFailure_LeavesDimmerDisabledSafely()
    {
        var driver = new FakeDriver { FailEnsure = true };
        var model = new FocusDimModel(selfProcessId: 100);

        Assert.False(model.Enable(driver, foregroundPid: 200, foregroundHwnd: 0x1001));
        Assert.False(model.IsEnabled);
    }

    [Fact]
    public void FocusDimAction_MatchesAllFourSyntheticActions()
    {
        var actions = FocusDimAction.CreateRowActions();
        Assert.Equal(4, actions.Length);
        Assert.Equal(FocusDimActionKind.Toggle, FocusDimAction.Match(actions[0]));
        Assert.Equal(FocusDimActionKind.PresetSubtle, FocusDimAction.Match(actions[1]));
        Assert.Equal(FocusDimActionKind.PresetFocus, FocusDimAction.Match(actions[2]));
        Assert.Equal(FocusDimActionKind.PresetDeep, FocusDimAction.Match(actions[3]));
    }
}

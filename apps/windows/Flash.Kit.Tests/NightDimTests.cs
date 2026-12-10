using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class NightDimTests
{
    [Fact]
    public void ClampAndVisual_EnforceSafeAlphaCeilingAndColorRef()
    {
        Assert.Equal(0.0, NightDimModel.ClampDim(-0.5));
        Assert.Equal(0.70, NightDimModel.ClampDim(0.95));
        Assert.Equal(0.35, NightDimModel.ClampDim(double.NaN));

        Assert.Equal(0.0, NightDimModel.ClampWarmth(-1.0));
        Assert.Equal(1.0, NightDimModel.ClampWarmth(2.5));
        Assert.Equal(0.65, NightDimModel.ClampWarmth(double.PositiveInfinity));

        var extreme = NightDimModel.ComputeVisual(1.0, 1.0);
        Assert.True(extreme.Alpha <= NightDimMetrics.MaxAlphaByte);
        Assert.Equal((byte)255, extreme.Red);
        Assert.True(extreme.Red > extreme.Green && extreme.Green > extreme.Blue);
        Assert.Equal((uint)(extreme.Red | (extreme.Green << 8) | (extreme.Blue << 16)), extreme.ColorRef);

        var clear = NightDimModel.ComputeVisual(0.0, 0.0);
        Assert.Equal((byte)0, clear.Alpha);
        Assert.Equal(0u, clear.ColorRef);
    }

    [Fact]
    public void Presets_ExposeAllFourAndApplyCorrectLevels()
    {
        var driver = new FakeDriver();
        var model = new NightDimModel();

        Assert.Equal(4, NightDimModel.Presets.Count);
        Assert.False(model.IsEnabled);
        Assert.Equal("Night Dim \u00B7 Off", model.FormatSummary());

        Assert.True(model.ApplyPreset(NightDimModel.WarmEvening, driver));
        Assert.True(model.IsEnabled);
        Assert.Equal(0.20, model.DimLevel);
        Assert.Equal(0.55, model.Warmth);
        Assert.Equal("Night Dim \u00B7 20% \u00B7 Warm", model.FormatSummary());
        Assert.True(driver.LastAlpha <= NightDimMetrics.MaxAlphaByte);

        Assert.True(model.ApplyPreset(NightDimModel.AmberNight, driver));
        Assert.Equal("Night Dim \u00B7 35% \u00B7 Amber", model.FormatSummary());

        Assert.True(model.ApplyPreset(NightDimModel.ExtraDim, driver));
        Assert.Equal("Night Dim \u00B7 50% \u00B7 Neutral", model.FormatSummary());

        Assert.True(model.ApplyPreset(NightDimModel.DeepNight, driver));
        Assert.Equal("Night Dim \u00B7 65% \u00B7 Amber", model.FormatSummary());
        Assert.True(driver.LastAlpha <= NightDimMetrics.MaxAlphaByte);
    }

    [Fact]
    public void ToggleStepAndShutdown_DriveLifecycleCleanly()
    {
        var driver = new FakeDriver();
        var model = new NightDimModel();

        Assert.True(model.Toggle(driver));
        Assert.True(model.IsEnabled);
        Assert.Equal(1, driver.ApplyCalls);

        Assert.Equal(0.45, model.StepDim(NightDimMetrics.DimStep, driver));
        Assert.Equal(2, driver.ApplyCalls);

        Assert.Equal(0.35, model.StepDim(-NightDimMetrics.DimStep, driver));
        Assert.Equal(3, driver.ApplyCalls);

        Assert.Equal(0.80, model.StepWarmth(NightDimMetrics.WarmthStep, driver));
        Assert.Equal(4, driver.ApplyCalls);

        Assert.False(model.Toggle(driver));
        Assert.False(model.IsEnabled);
        Assert.Equal(1, driver.DestroyCalls);

        // Stepping while disabled updates state without re-creating the overlay.
        Assert.Equal(0.45, model.StepDim(NightDimMetrics.DimStep, driver));
        Assert.Equal(4, driver.ApplyCalls);

        Assert.True(model.Enable(driver));
        model.Shutdown(driver);
        Assert.False(model.IsEnabled);
        Assert.Equal(2, driver.DestroyCalls);
    }

    [Fact]
    public void Actions_ExposeToggleShortcutAndAllPresets()
    {
        var actions = NightDimAction.CreateRowActions();
        Assert.Equal(5, actions.Count);
        Assert.Equal(NightDimActionKind.Toggle, NightDimAction.Match(actions[0]));
        Assert.Equal('N', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(NightDimActionKind.WarmEvening, NightDimAction.Match(actions[1]));
        Assert.Equal(NightDimActionKind.AmberNight, NightDimAction.Match(actions[2]));
        Assert.Equal(NightDimActionKind.ExtraDim, NightDimAction.Match(actions[3]));
        Assert.Equal(NightDimActionKind.DeepNight, NightDimAction.Match(actions[4]));
    }

    private sealed class FakeDriver : INightDimDriver
    {
        public int ApplyCalls { get; private set; }

        public int DestroyCalls { get; private set; }

        public uint LastColorRef { get; private set; }

        public byte LastAlpha { get; private set; }

        public bool ApplyOverlay(uint colorRef, byte alphaByte)
        {
            ApplyCalls++;
            LastColorRef = colorRef;
            LastAlpha = alphaByte;
            return true;
        }

        public void DestroyOverlay() => DestroyCalls++;
    }
}

using Flash.Core;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class BreakCurtainTests
{
    private sealed class FakeDriver : IBreakCurtainDriver
    {
        public bool FailShow { get; set; }
        public int Shows { get; private set; }
        public int Refreshes { get; private set; }
        public int Hides { get; private set; }

        public bool ShowCurtain()
        {
            Shows++;
            return !FailShow;
        }

        public void RefreshCurtain() => Refreshes++;

        public void HideCurtain() => Hides++;
    }

    [Fact]
    public void ClampDuration_Enforces10To600Seconds()
    {
        Assert.Equal(10, BreakCurtainModel.ClampDurationSeconds(-5));
        Assert.Equal(10, BreakCurtainModel.ClampDurationSeconds(0));
        Assert.Equal(10, BreakCurtainModel.ClampDurationSeconds(9));
        Assert.Equal(20, BreakCurtainModel.ClampDurationSeconds(20));
        Assert.Equal(600, BreakCurtainModel.ClampDurationSeconds(600));
        Assert.Equal(600, BreakCurtainModel.ClampDurationSeconds(999));
    }

    [Fact]
    public void Presets_HaveExpectedDurationsAndPrompts()
    {
        Assert.Equal(20, BreakCurtainModel.PresetDurationSeconds(BreakCurtainPreset.EyeRest20s));
        Assert.Equal("Look 20 ft away and relax your eyes", BreakCurtainModel.PresetPrompt(BreakCurtainPreset.EyeRest20s));

        Assert.Equal(120, BreakCurtainModel.PresetDurationSeconds(BreakCurtainPreset.Stretch2m));
        Assert.Equal("Stand up, roll your shoulders, and stretch", BreakCurtainModel.PresetPrompt(BreakCurtainPreset.Stretch2m));

        Assert.Equal(300, BreakCurtainModel.PresetDurationSeconds(BreakCurtainPreset.Pause5m));
        Assert.Equal("Step away for a quiet mindful reset", BreakCurtainModel.PresetPrompt(BreakCurtainPreset.Pause5m));
    }

    [Fact]
    public void BoxBreathing_TransitionsThrough4_4_4_2_CycleAndWraps()
    {
        var inhaleStart = BreakCurtainModel.ComputeBreathPhase(0);
        Assert.Equal(BreathPhase.Inhale, inhaleStart.Phase);
        Assert.Equal(0.0, inhaleStart.PhaseProgress01, 3);
        Assert.Equal(4_000, inhaleStart.PhaseRemainingMs);

        var inhaleMid = BreakCurtainModel.ComputeBreathPhase(2_000);
        Assert.Equal(BreathPhase.Inhale, inhaleMid.Phase);
        Assert.Equal(0.5, inhaleMid.PhaseProgress01, 3);

        var holdStart = BreakCurtainModel.ComputeBreathPhase(4_000);
        Assert.Equal(BreathPhase.Hold, holdStart.Phase);
        Assert.Equal(0.0, holdStart.PhaseProgress01, 3);

        var exhaleMid = BreakCurtainModel.ComputeBreathPhase(10_000);
        Assert.Equal(BreathPhase.Exhale, exhaleMid.Phase);
        Assert.Equal(0.5, exhaleMid.PhaseProgress01, 3);

        var restMid = BreakCurtainModel.ComputeBreathPhase(13_000);
        Assert.Equal(BreathPhase.Rest, restMid.Phase);
        Assert.Equal(0.5, restMid.PhaseProgress01, 3);
        Assert.Equal(1_000, restMid.PhaseRemainingMs);

        var wrapped = BreakCurtainModel.ComputeBreathPhase(14_000);
        Assert.Equal(BreathPhase.Inhale, wrapped.Phase);
        Assert.Equal(0.0, wrapped.PhaseProgress01, 3);
    }

    [Fact]
    public void Extend_Adds30SecondsAndRespects600SecondCap()
    {
        var model = new BreakCurtainModel();
        var driver = new FakeDriver();

        Assert.False(model.Extend(30, driver));
        Assert.True(model.Start(BreakCurtainPreset.EyeRest20s, nowMs: 1_000, driver));
        Assert.Equal(20_000, model.TargetDurationMs);

        Assert.True(model.Extend(30, driver));
        Assert.Equal(50_000, model.TargetDurationMs);
        Assert.Equal("00:50", BreakCurtainModel.FormatCountdown(model.RemainingMs));

        Assert.True(model.StartCustom(590, "Custom", nowMs: 2_000, driver));
        Assert.True(model.Extend(30, driver));
        Assert.Equal(600_000, model.TargetDurationMs);
        Assert.False(model.Extend(30, driver));
    }

    [Fact]
    public void Tick_CompletesOnceWithSingleShotJustCompleted()
    {
        var model = new BreakCurtainModel();
        var driver = new FakeDriver();

        Assert.True(model.Start(BreakCurtainPreset.EyeRest20s, nowMs: 10_000, driver));
        Assert.False(model.JustCompleted);

        Assert.True(model.Tick(20_000, driver));
        Assert.Equal(10_000, model.RemainingMs);
        Assert.Equal(0.5, model.Progress01, 3);
        Assert.Equal(BreathPhase.Exhale, model.Breathing.Phase);
        Assert.False(model.JustCompleted);

        Assert.False(model.Tick(30_000, driver));
        Assert.False(model.IsActive);
        Assert.True(model.JustCompleted);
        Assert.Equal(1, driver.Hides);
        Assert.Contains("Complete", model.FormatSummary());

        // Subsequent ticks reset the single-shot JustCompleted flag.
        Assert.False(model.Tick(31_000, driver));
        Assert.False(model.JustCompleted);
    }

    [Fact]
    public void Skip_DismissesImmediatelyWithoutSettingJustCompleted()
    {
        var model = new BreakCurtainModel();
        var driver = new FakeDriver();

        Assert.True(model.Start(BreakCurtainPreset.Stretch2m, nowMs: 5_000, driver));
        model.Skip(driver);

        Assert.False(model.IsActive);
        Assert.False(model.JustCompleted);
        Assert.Equal(1, driver.Hides);
        Assert.Contains("Ready", model.FormatSummary());
    }

    [Fact]
    public void LayoutAndActions_SupportMultiMonitorPrimaryCardAndShutdown()
    {
        var virtualScreen = new BreakCurtainRect(-1920, 0, 3840, 1080);
        var primaryScreen = new BreakCurtainRect(0, 0, 1920, 1080);
        var card = BreakCurtainModel.PrimaryCardBounds(virtualScreen, primaryScreen);

        // Primary monitor begins at client X = 1920 inside the virtual-screen window.
        Assert.Equal(1920 + ((1920 - BreakCurtainMetrics.CardWidth) / 2), card.X);
        Assert.Equal((1080 - BreakCurtainMetrics.CardHeight) / 2, card.Y);

        var extendBtn = BreakCurtainModel.ExtendButtonRect(card);
        var skipBtn = BreakCurtainModel.SkipButtonRect(card);
        Assert.True(extendBtn.Contains(extendBtn.X + 4, extendBtn.Y + 4));
        Assert.True(skipBtn.Contains(skipBtn.X + 4, skipBtn.Y + 4));
        Assert.False(extendBtn.Contains(skipBtn.X + 4, skipBtn.Y + 4));

        var actions = BreakCurtainAction.CreateRowActions();
        Assert.Equal(4, actions.Count);
        Assert.Equal(new Shortcut('R', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(BreakCurtainActionKind.StartCalmBreak, BreakCurtainAction.Match(actions[0]));
        Assert.Equal(BreakCurtainActionKind.EyeRest20s, BreakCurtainAction.Match(actions[1]));
        Assert.Equal(BreakCurtainActionKind.Stretch2m, BreakCurtainAction.Match(actions[2]));
        Assert.Equal(BreakCurtainActionKind.Pause5m, BreakCurtainAction.Match(actions[3]));

        var model = new BreakCurtainModel();
        var driver = new FakeDriver();
        Assert.True(model.Toggle(BreakCurtainPreset.Pause5m, nowMs: 1_000, driver));
        model.Shutdown(driver);
        Assert.False(model.IsActive);
        Assert.Equal(1, driver.Hides);
    }
}

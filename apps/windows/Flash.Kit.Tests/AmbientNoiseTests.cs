using Flash.Core;
using Flash.Kit.Audio;

namespace Flash.Kit.Tests;

public sealed class AmbientNoiseTests
{
    private sealed class FakeDriver : IAmbientNoiseDriver
    {
        public int Starts { get; private set; }
        public int Stops { get; private set; }
        public int Updates { get; private set; }
        public bool SleepTicking { get; private set; }

        public bool StartAudio()
        {
            Starts++;
            return true;
        }

        public void StopAudio() => Stops++;

        public void UpdateHud() => Updates++;

        public void SetSleepTicking(bool active) => SleepTicking = active;
    }

    [Fact]
    public void DspEngine_AllFourGeneratorsProduceFiniteBoundedNonZeroRmsSamples()
    {
        var engine = new AmbientDspEngine();
        const int n = 4_096;
        var buf = new float[n];

        void VerifyLayer(double b, double p, double r, double w)
        {
            engine.Reset();
            engine.FillBuffer(buf, master01: 1.0, brown01: b, pink01: p, rain01: r, white01: w);
            var sumSq = 0.0;
            for (var i = 0; i < n; i++)
            {
                var s = buf[i];
                Assert.True(float.IsFinite(s));
                Assert.InRange(s, -1.0f, 1.0f);
                sumSq += s * s;
            }
            var rms = Math.Sqrt(sumSq / n);
            Assert.True(rms > 0.01, $"Expected non-trivial RMS, got {rms}");
        }

        VerifyLayer(1.0, 0.0, 0.0, 0.0); // Brown
        VerifyLayer(0.0, 1.0, 0.0, 0.0); // Pink
        VerifyLayer(0.0, 0.0, 1.0, 0.0); // Rain
        VerifyLayer(0.0, 0.0, 0.0, 1.0); // White

        var pcm = new short[256];
        engine.FillPcm16(pcm, master01: 0.5, brown01: 0.6, pink01: 0.4, rain01: 0.2, white01: 0.1);
        Assert.Contains(pcm, sample => sample != 0);
    }

    [Fact]
    public void PresetsAndVolumeClamp_Enforce0To100AndUpdateSummary()
    {
        var model = new AmbientNoiseModel();
        var driver = new FakeDriver();

        Assert.Equal(0, AmbientNoiseModel.ClampVolume(-25));
        Assert.Equal(100, AmbientNoiseModel.ClampVolume(150));

        Assert.Equal(55, model.BrownVolume);
        Assert.Equal(45, model.PinkVolume);
        Assert.Equal(15, model.RainVolume);
        Assert.Equal(0, model.WhiteVolume);

        model.ApplyPreset(AmbientPreset.RainyStudy, driver);
        Assert.Equal(80, model.RainVolume);
        Assert.Equal(AmbientPreset.RainyStudy, model.Preset);

        model.ApplyPreset(AmbientPreset.CabinRumble, driver);
        Assert.Equal(85, model.BrownVolume);

        model.ApplyPreset(AmbientPreset.DeepFocus, driver);
        Assert.True(model.Play(nowMs: 1_000, driver));
        Assert.Equal("Ambient \u00B7 Deep Focus \u00B7 45%", model.FormatSummary());

        Assert.Equal(100, model.SetMasterVolume(120, driver));
        Assert.Equal(0, model.SetWhiteVolume(-5, driver));
    }

    [Fact]
    public void SleepTimer_AutoStopsOnceAndClearsResources()
    {
        var model = new AmbientNoiseModel();
        var driver = new FakeDriver();

        Assert.True(model.Play(nowMs: 10_000, driver));
        model.SetSleepTimer(AmbientSleepTimer.Minutes15, nowMs: 10_000, driver);
        Assert.True(driver.SleepTicking);
        Assert.Equal("15:00", model.FormatSleepRemaining());

        Assert.True(model.Tick(nowMs: 10_000 + (5 * 60_000L), driver));
        Assert.Equal("10:00", model.FormatSleepRemaining());
        Assert.False(model.JustAutoStopped);

        Assert.False(model.Tick(nowMs: 10_000 + (15 * 60_000L), driver));
        Assert.False(model.IsPlaying);
        Assert.True(model.JustAutoStopped);
        Assert.False(driver.SleepTicking);
        Assert.Equal(1, driver.Stops);

        // Single-shot JustAutoStopped clears on next tick.
        Assert.False(model.Tick(nowMs: 10_000 + (16 * 60_000L), driver));
        Assert.False(model.JustAutoStopped);
    }

    [Fact]
    public void ActionsAndShutdown_MatchShortcutAndStopAudio()
    {
        var actions = AmbientNoiseAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(new Shortcut('O', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(AmbientNoiseActionKind.OpenMixer, AmbientNoiseAction.Match(actions[0]));
        Assert.Equal(AmbientNoiseActionKind.TogglePlayback, AmbientNoiseAction.Match(actions[1]));

        var model = new AmbientNoiseModel();
        var driver = new FakeDriver();
        Assert.True(model.TogglePlayPause(nowMs: 1_000, driver));
        Assert.Equal(1, driver.Starts);

        model.Shutdown(driver);
        Assert.False(model.IsPlaying);
        Assert.Equal(1, driver.Stops);
        Assert.False(driver.SleepTicking);
    }
}

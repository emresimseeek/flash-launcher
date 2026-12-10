using Flash.Core;

namespace Flash.Kit.Audio;

/// <summary>Built-in studio soundscape presets for the Offline Ambient Focus Noise Mixer.</summary>
public enum AmbientPreset
{
    /// <summary>Balanced deep brown and pink noise with subtle rain.</summary>
    DeepFocus = 0,

    /// <summary>Prominent rain layer supported by gentle brown and pink warmth.</summary>
    RainyStudy = 1,

    /// <summary>Rich low-frequency brown cabin rumble with light pink smoothing.</summary>
    CabinRumble = 2,
}

/// <summary>Optional automatic sleep timer durations in minutes.</summary>
public enum AmbientSleepTimer
{
    /// <summary>No automatic stop.</summary>
    Off = 0,

    /// <summary>Stop automatically after 15 minutes.</summary>
    Minutes15 = 15,

    /// <summary>Stop automatically after 30 minutes.</summary>
    Minutes30 = 30,

    /// <summary>Stop automatically after 60 minutes.</summary>
    Minutes60 = 60,
}

/// <summary>Integer screen bounds in physical pixels.</summary>
/// <param name="X">Left edge in pixels.</param>
/// <param name="Y">Top edge in pixels.</param>
/// <param name="Width">Width in pixels.</param>
/// <param name="Height">Height in pixels.</param>
public readonly record struct AmbientNoiseBounds(int X, int Y, int Width, int Height);

/// <summary>Audio format, mixer bounds, and HUD geometry constants for Ambient Focus Noise.</summary>
public static class AmbientNoiseMetrics
{
    /// <summary>Output sample rate in Hz.</summary>
    public const int SampleRate = 44_100;

    /// <summary>Output channel count (mono PCM).</summary>
    public const int Channels = 1;

    /// <summary>Bits per PCM sample.</summary>
    public const int BitsPerSample = 16;

    /// <summary>Samples per double-buffered PCM chunk (100 ms at 44.1 kHz).</summary>
    public const int BufferSamples = 4_410;

    /// <summary>Minimum volume percentage.</summary>
    public const int MinVolume = 0;

    /// <summary>Default master volume percentage.</summary>
    public const int DefaultMasterVolume = 45;

    /// <summary>Maximum volume percentage.</summary>
    public const int MaxVolume = 100;

    /// <summary>HUD window width in DIPs.</summary>
    public const double WindowWidthDip = 440.0;

    /// <summary>HUD window height in DIPs.</summary>
    public const double WindowHeightDip = 350.0;

    /// <summary>HUD screen margin in DIPs.</summary>
    public const double MarginDip = 16.0;

    /// <summary>Sleep-timer tick cadence in milliseconds (active only while playing with a timer set).</summary>
    public const int SleepTickIntervalMs = 500;
}

/// <summary>
/// Pure C# offline DSP synthesizer generating Brown, Pink (Paul Kellet IIR), Rain (band-filtered
/// with droplet modulation), and White noise from a deterministic xorshift64 PRNG.
/// Zero external audio files, zero network calls, soft-clipped to [-1.0, 1.0].
/// </summary>
public sealed class AmbientDspEngine
{
    private ulong _rngState;
    private double _brownZ;
    private double _pinkB0;
    private double _pinkB1;
    private double _pinkB2;
    private double _pinkB3;
    private double _pinkB4;
    private double _pinkB5;
    private double _pinkB6;
    private double _rainHpPrevIn;
    private double _rainHpPrevOut;
    private double _rainLpOut;
    private double _rainEnv;
    private double _dropPulse;

    /// <summary>Creates a new DSP engine initialized with a deterministic non-zero seed.</summary>
    public AmbientDspEngine(ulong seed = 0x9E37_79B9_7F4A_7C15UL)
    {
        _rngState = seed == 0 ? 0x9E37_79B9_7F4A_7C15UL : seed;
    }

    /// <summary>Resets all IIR filter accumulators while keeping the PRNG deterministic.</summary>
    public void Reset()
    {
        _brownZ = 0.0;
        _pinkB0 = 0.0;
        _pinkB1 = 0.0;
        _pinkB2 = 0.0;
        _pinkB3 = 0.0;
        _pinkB4 = 0.0;
        _pinkB5 = 0.0;
        _pinkB6 = 0.0;
        _rainHpPrevIn = 0.0;
        _rainHpPrevOut = 0.0;
        _rainLpOut = 0.0;
        _rainEnv = 0.0;
        _dropPulse = 0.0;
    }

    /// <summary>Generates one soft-clipped Brown noise sample in <c>[-1.0, 1.0]</c>.</summary>
    public double NextBrown()
    {
        var white = NextUniformSigned();
        _brownZ = (_brownZ * 0.992) + (white * 0.045);
        _brownZ = Math.Clamp(_brownZ, -1.5, 1.5);
        return SoftClip(_brownZ * 1.4);
    }

    /// <summary>Generates one Paul Kellet IIR Pink noise sample in <c>[-1.0, 1.0]</c>.</summary>
    public double NextPink()
    {
        var white = NextUniformSigned();
        _pinkB0 = (0.99886 * _pinkB0) + (white * 0.0555179);
        _pinkB1 = (0.99332 * _pinkB1) + (white * 0.0750759);
        _pinkB2 = (0.96900 * _pinkB2) + (white * 0.1538520);
        _pinkB3 = (0.86650 * _pinkB3) + (white * 0.3104856);
        _pinkB4 = (0.55000 * _pinkB4) + (white * 0.5329522);
        _pinkB5 = (-0.7616 * _pinkB5) - (white * 0.0168980);
        var pink = _pinkB0 + _pinkB1 + _pinkB2 + _pinkB3 + _pinkB4 + _pinkB5 + _pinkB6 + (white * 0.5362);
        _pinkB6 = white * 0.115926;
        return SoftClip(pink * 0.14);
    }

    /// <summary>Generates one band-filtered Rain noise sample with gentle droplet modulation in <c>[-1.0, 1.0]</c>.</summary>
    public double NextRain()
    {
        var white = NextUniformSigned();
        // 1-pole high-pass to remove sub-bass rumble, then 1-pole low-pass for rain hiss band.
        var hp = 0.88 * (_rainHpPrevOut + white - _rainHpPrevIn);
        _rainHpPrevIn = white;
        _rainHpPrevOut = hp;
        _rainLpOut += 0.24 * (hp - _rainLpOut);

        // Slow rain-intensity modulation + occasional soft droplet impulse.
        var modNoise = NextUniformSigned();
        _rainEnv = (_rainEnv * 0.9995) + (modNoise * 0.0008);
        var gain = Math.Clamp(0.75 + (_rainEnv * 3.0), 0.45, 1.15);

        if ((NextU64() & 0x1FFFUL) == 0UL)
        {
            _dropPulse = 0.35 * (0.5 + (0.5 * Math.Abs(modNoise)));
        }
        _dropPulse *= 0.975;

        var sample = (_rainLpOut * gain * 1.45) + (_dropPulse * white);
        return SoftClip(sample);
    }

    /// <summary>Generates one soft bright White noise sample in <c>[-1.0, 1.0]</c>.</summary>
    public double NextWhite() => SoftClip(NextUniformSigned() * 0.32);

    /// <summary>Fills <paramref name="destination"/> with mixed, soft-clipped floating-point samples in <c>[-1.0, 1.0]</c>.</summary>
    public void FillBuffer(
        Span<float> destination,
        double master01,
        double brown01,
        double pink01,
        double rain01,
        double white01)
    {
        var master = Math.Clamp(Sanitize(master01), 0.0, 1.0);
        var bGain = Math.Clamp(Sanitize(brown01), 0.0, 1.0);
        var pGain = Math.Clamp(Sanitize(pink01), 0.0, 1.0);
        var rGain = Math.Clamp(Sanitize(rain01), 0.0, 1.0);
        var wGain = Math.Clamp(Sanitize(white01), 0.0, 1.0);

        if (master <= 0.0 || (bGain <= 0.0 && pGain <= 0.0 && rGain <= 0.0 && wGain <= 0.0))
        {
            destination.Clear();
            return;
        }

        for (var i = 0; i < destination.Length; i++)
        {
            var sum = 0.0;
            if (bGain > 0.0)
            {
                sum += NextBrown() * bGain;
            }
            if (pGain > 0.0)
            {
                sum += NextPink() * pGain;
            }
            if (rGain > 0.0)
            {
                sum += NextRain() * rGain;
            }
            if (wGain > 0.0)
            {
                sum += NextWhite() * wGain;
            }
            destination[i] = (float)SoftClip(sum * master);
        }
    }

    /// <summary>Fills <paramref name="destination"/> with 16-bit signed PCM samples.</summary>
    public void FillPcm16(
        Span<short> destination,
        double master01,
        double brown01,
        double pink01,
        double rain01,
        double white01)
    {
        var master = Math.Clamp(Sanitize(master01), 0.0, 1.0);
        var bGain = Math.Clamp(Sanitize(brown01), 0.0, 1.0);
        var pGain = Math.Clamp(Sanitize(pink01), 0.0, 1.0);
        var rGain = Math.Clamp(Sanitize(rain01), 0.0, 1.0);
        var wGain = Math.Clamp(Sanitize(white01), 0.0, 1.0);

        if (master <= 0.0 || (bGain <= 0.0 && pGain <= 0.0 && rGain <= 0.0 && wGain <= 0.0))
        {
            destination.Clear();
            return;
        }

        for (var i = 0; i < destination.Length; i++)
        {
            var sum = 0.0;
            if (bGain > 0.0)
            {
                sum += NextBrown() * bGain;
            }
            if (pGain > 0.0)
            {
                sum += NextPink() * pGain;
            }
            if (rGain > 0.0)
            {
                sum += NextRain() * rGain;
            }
            if (wGain > 0.0)
            {
                sum += NextWhite() * wGain;
            }
            var clipped = SoftClip(sum * master);
            destination[i] = (short)Math.Clamp((int)Math.Round(clipped * 32_767.0), -32_767, 32_767);
        }
    }

    private ulong NextU64()
    {
        var x = _rngState;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        _rngState = x;
        return x;
    }

    private double NextUniformSigned()
    {
        // Convert top 53 bits to [-1.0, 1.0].
        var u = (NextU64() >> 11) * (1.0 / (1UL << 53));
        return (u * 2.0) - 1.0;
    }

    private static double SoftClip(double value)
    {
        if (double.IsNaN(value) || double.IsInfinity(value))
        {
            return 0.0;
        }
        return Math.Clamp(Math.Tanh(value), -1.0, 1.0);
    }

    private static double Sanitize(double v) => double.IsNaN(v) || double.IsInfinity(v) ? 0.0 : v;
}

/// <summary>Actions exposed in the Flash Actions Panel for Ambient Focus Noise.</summary>
public enum AmbientNoiseActionKind
{
    /// <summary>Open or hide the Ambient Focus Noise mixer HUD.</summary>
    OpenMixer = 0,

    /// <summary>Toggle Ambient Focus Noise playback directly.</summary>
    TogglePlayback = 1,
}

/// <summary>Row actions and shortcut definitions for Offline Ambient Focus Noise Mixer.</summary>
public static class AmbientNoiseAction
{
    private const string MixerIcon = "flash.ambient_noise.mixer";
    private const string ToggleIcon = "flash.ambient_noise.toggle";

    /// <summary>Creates the synthetic actions-panel entries for Ambient Focus Noise.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('O', Primary: true, Shift: false, Alt: true),
                Title: "Ambient Focus Noise",
                Footer: "Ambient Noise",
                NamesFrontApp: false,
                Icon: MixerIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: "Toggle Ambient Noise",
                Footer: "Toggle",
                NamesFrontApp: false,
                Icon: ToggleIcon),
        };

    /// <summary>Matches a <see cref="RowAction"/> to its <see cref="AmbientNoiseActionKind"/>.</summary>
    public static AmbientNoiseActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            MixerIcon => AmbientNoiseActionKind.OpenMixer,
            ToggleIcon => AmbientNoiseActionKind.TogglePlayback,
            _ => null,
        };
}

/// <summary>Platform driver seam for headless Ambient Noise tests and the Win32 waveOut + HUD controller.</summary>
public interface IAmbientNoiseDriver
{
    /// <summary>Opens the audio output device and starts streaming synthesized PCM.</summary>
    bool StartAudio();

    /// <summary>Immediately stops and closes the audio output device.</summary>
    void StopAudio();

    /// <summary>Refreshes the mixer HUD controls and readout.</summary>
    void UpdateHud();

    /// <summary>Enables or disables the sleep-timer tick cadence.</summary>
    void SetSleepTicking(bool active);
}

/// <summary>
/// Pure headless state machine for the Offline Synthesized DSP Ambient Focus Noise Mixer.
/// Manages master and 4-layer volumes, 3 studio presets, optional auto-stop sleep timer,
/// monotonic <see cref="Tick"/>, and clean shutdown teardown.
/// </summary>
public sealed class AmbientNoiseModel
{
    private long _sleepDeadlineMs;
    private long _lastNowMs;

    /// <summary>Creates a mixer initialized to the <see cref="AmbientPreset.DeepFocus"/> preset.</summary>
    public AmbientNoiseModel()
    {
        ApplyPresetValues(AmbientPreset.DeepFocus);
    }

    /// <summary>True while synthesized ambient audio is actively playing.</summary>
    public bool IsPlaying { get; private set; }

    /// <summary>Active studio soundscape preset.</summary>
    public AmbientPreset Preset { get; private set; } = AmbientPreset.DeepFocus;

    /// <summary>Master output volume percentage (<c>0..=100</c>).</summary>
    public int MasterVolume { get; private set; } = AmbientNoiseMetrics.DefaultMasterVolume;

    /// <summary>Brown noise layer volume percentage (<c>0..=100</c>).</summary>
    public int BrownVolume { get; private set; }

    /// <summary>Pink noise layer volume percentage (<c>0..=100</c>).</summary>
    public int PinkVolume { get; private set; }

    /// <summary>Rain noise layer volume percentage (<c>0..=100</c>).</summary>
    public int RainVolume { get; private set; }

    /// <summary>White noise layer volume percentage (<c>0..=100</c>).</summary>
    public int WhiteVolume { get; private set; }

    /// <summary>Configured optional sleep timer.</summary>
    public AmbientSleepTimer SleepTimer { get; private set; } = AmbientSleepTimer.Off;

    /// <summary>Remaining sleep timer milliseconds while active, or <c>0</c>.</summary>
    public long SleepRemainingMs =>
        IsPlaying && SleepTimer != AmbientSleepTimer.Off
            ? Math.Max(0, _sleepDeadlineMs - _lastNowMs)
            : 0;

    /// <summary>Single-shot flag set to <c>true</c> on the tick that triggers sleep auto-stop.</summary>
    public bool JustAutoStopped { get; private set; }

    /// <summary>Clamps a volume percentage into <c>0..=100</c>.</summary>
    public static int ClampVolume(int volumePercent) =>
        Math.Clamp(volumePercent, AmbientNoiseMetrics.MinVolume, AmbientNoiseMetrics.MaxVolume);

    /// <summary>Returns the display name for a built-in preset.</summary>
    public static string PresetLabel(AmbientPreset preset) =>
        preset switch
        {
            AmbientPreset.DeepFocus => "Deep Focus",
            AmbientPreset.RainyStudy => "Rainy Study",
            AmbientPreset.CabinRumble => "Cabin Rumble",
            _ => "Deep Focus",
        };

    /// <summary>Returns a compact label for a sleep timer setting.</summary>
    public static string SleepTimerLabel(AmbientSleepTimer timer) =>
        timer switch
        {
            AmbientSleepTimer.Off => "Off",
            AmbientSleepTimer.Minutes15 => "15m",
            AmbientSleepTimer.Minutes30 => "30m",
            AmbientSleepTimer.Minutes60 => "60m",
            _ => "Off",
        };

    /// <summary>Formats remaining sleep milliseconds as <c>MM:SS</c> or <c>"Off"</c>.</summary>
    public string FormatSleepRemaining()
    {
        if (SleepTimer == AmbientSleepTimer.Off)
        {
            return "Off";
        }
        if (!IsPlaying)
        {
            return SleepTimerLabel(SleepTimer);
        }
        var totalSec = SleepRemainingMs <= 0 ? 0 : (int)Math.Ceiling(SleepRemainingMs / 1_000.0);
        return $"{totalSec / 60:00}:{totalSec % 60:00}";
    }

    /// <summary>Formats a concise status summary (e.g. <c>"Ambient · Deep Focus · 45%"</c>).</summary>
    public string FormatSummary() =>
        IsPlaying
            ? $"Ambient \u00B7 {PresetLabel(Preset)} \u00B7 {MasterVolume}%"
            : "Ambient \u00B7 Off";

    /// <summary>Applies a studio preset to the 4 layer volumes.</summary>
    public void ApplyPreset(AmbientPreset preset, IAmbientNoiseDriver? driver = null)
    {
        ApplyPresetValues(preset);
        driver?.UpdateHud();
    }

    /// <summary>Sets the master volume (<c>0..=100</c>).</summary>
    public int SetMasterVolume(int percent, IAmbientNoiseDriver? driver = null)
    {
        MasterVolume = ClampVolume(percent);
        driver?.UpdateHud();
        return MasterVolume;
    }

    /// <summary>Sets the Brown layer volume (<c>0..=100</c>).</summary>
    public int SetBrownVolume(int percent, IAmbientNoiseDriver? driver = null)
    {
        BrownVolume = ClampVolume(percent);
        driver?.UpdateHud();
        return BrownVolume;
    }

    /// <summary>Sets the Pink layer volume (<c>0..=100</c>).</summary>
    public int SetPinkVolume(int percent, IAmbientNoiseDriver? driver = null)
    {
        PinkVolume = ClampVolume(percent);
        driver?.UpdateHud();
        return PinkVolume;
    }

    /// <summary>Sets the Rain layer volume (<c>0..=100</c>).</summary>
    public int SetRainVolume(int percent, IAmbientNoiseDriver? driver = null)
    {
        RainVolume = ClampVolume(percent);
        driver?.UpdateHud();
        return RainVolume;
    }

    /// <summary>Sets the White layer volume (<c>0..=100</c>).</summary>
    public int SetWhiteVolume(int percent, IAmbientNoiseDriver? driver = null)
    {
        WhiteVolume = ClampVolume(percent);
        driver?.UpdateHud();
        return WhiteVolume;
    }

    /// <summary>Configures the optional sleep timer and arms its deadline if playing.</summary>
    public void SetSleepTimer(AmbientSleepTimer timer, long nowMs, IAmbientNoiseDriver? driver = null)
    {
        SleepTimer = timer;
        _lastNowMs = nowMs;
        _sleepDeadlineMs = timer == AmbientSleepTimer.Off
            ? 0
            : nowMs + ((long)timer * 60_000L);
        driver?.SetSleepTicking(IsPlaying && timer != AmbientSleepTimer.Off);
        driver?.UpdateHud();
    }

    /// <summary>Cycles the sleep timer through <c>Off -> 15m -> 30m -> 60m -> Off</c>.</summary>
    public AmbientSleepTimer CycleSleepTimer(long nowMs, IAmbientNoiseDriver? driver = null)
    {
        var next = SleepTimer switch
        {
            AmbientSleepTimer.Off => AmbientSleepTimer.Minutes15,
            AmbientSleepTimer.Minutes15 => AmbientSleepTimer.Minutes30,
            AmbientSleepTimer.Minutes30 => AmbientSleepTimer.Minutes60,
            _ => AmbientSleepTimer.Off,
        };
        SetSleepTimer(next, nowMs, driver);
        return next;
    }

    /// <summary>Starts audio playback and arms the sleep timer if configured.</summary>
    public bool Play(long nowMs, IAmbientNoiseDriver driver)
    {
        JustAutoStopped = false;
        if (IsPlaying)
        {
            return true;
        }
        if (!driver.StartAudio())
        {
            return false;
        }
        IsPlaying = true;
        _lastNowMs = nowMs;
        if (SleepTimer != AmbientSleepTimer.Off)
        {
            _sleepDeadlineMs = nowMs + ((long)SleepTimer * 60_000L);
            driver.SetSleepTicking(true);
        }
        driver.UpdateHud();
        return true;
    }

    /// <summary>Stops audio playback immediately and releases audio resources.</summary>
    public void Pause(IAmbientNoiseDriver driver)
    {
        JustAutoStopped = false;
        IsPlaying = false;
        driver.SetSleepTicking(false);
        driver.StopAudio();
        driver.UpdateHud();
    }

    /// <summary>Toggles playback on or off.</summary>
    public bool TogglePlayPause(long nowMs, IAmbientNoiseDriver driver)
    {
        if (IsPlaying)
        {
            Pause(driver);
            return false;
        }
        return Play(nowMs, driver);
    }

    /// <summary>Advances monotonic sleep-timer clock and auto-stops playback when the timer expires.</summary>
    public bool Tick(long nowMs, IAmbientNoiseDriver driver)
    {
        JustAutoStopped = false;
        if (!IsPlaying || SleepTimer == AmbientSleepTimer.Off)
        {
            return false;
        }
        if (nowMs > _lastNowMs)
        {
            _lastNowMs = nowMs;
        }
        if (SleepRemainingMs <= 0)
        {
            IsPlaying = false;
            JustAutoStopped = true;
            driver.SetSleepTicking(false);
            driver.StopAudio();
            driver.UpdateHud();
            return false;
        }
        driver.UpdateHud();
        return true;
    }

    /// <summary>Forces audio teardown during application shutdown.</summary>
    public void Shutdown(IAmbientNoiseDriver? driver)
    {
        IsPlaying = false;
        JustAutoStopped = false;
        driver?.SetSleepTicking(false);
        driver?.StopAudio();
    }

    /// <summary>Computes top-right HUD window bounds inside <paramref name="workArea"/>.</summary>
    public static AmbientNoiseBounds TopRightBounds(AmbientNoiseBounds workArea, double scale)
    {
        var safeScale = scale > 0.0 && !double.IsNaN(scale) && !double.IsInfinity(scale) ? scale : 1.0;
        var margin = (int)Math.Round(AmbientNoiseMetrics.MarginDip * safeScale);
        var w = Math.Min((int)Math.Round(AmbientNoiseMetrics.WindowWidthDip * safeScale), Math.Max(300, workArea.Width - (margin * 2)));
        var h = Math.Min((int)Math.Round(AmbientNoiseMetrics.WindowHeightDip * safeScale), Math.Max(240, workArea.Height - (margin * 2)));
        var x = workArea.X + workArea.Width - w - margin;
        var y = workArea.Y + margin;
        return new AmbientNoiseBounds(x, y, w, h);
    }

    private void ApplyPresetValues(AmbientPreset preset)
    {
        Preset = preset;
        switch (preset)
        {
            case AmbientPreset.DeepFocus:
                BrownVolume = 55;
                PinkVolume = 45;
                RainVolume = 15;
                WhiteVolume = 0;
                break;
            case AmbientPreset.RainyStudy:
                BrownVolume = 25;
                PinkVolume = 20;
                RainVolume = 80;
                WhiteVolume = 5;
                break;
            case AmbientPreset.CabinRumble:
                BrownVolume = 85;
                PinkVolume = 30;
                RainVolume = 10;
                WhiteVolume = 0;
                break;
        }
    }
}

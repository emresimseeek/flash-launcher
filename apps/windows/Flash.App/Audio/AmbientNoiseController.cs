using System.Diagnostics;
using Flash.App.Settings;
using Flash.Kit.Audio;
using Microsoft.UI.Dispatching;

namespace Flash.App.Audio;

/// <summary>Owns <see cref="AmbientNoiseModel"/>, the Win32 <c>waveOut</c> driver, and the lazy mixer HUD window.</summary>
internal sealed partial class AmbientNoiseController : IAmbientNoiseDriver, IDisposable
{
    private readonly AmbientNoiseModel _model = new();
    private readonly Win32AmbientNoiseDriver _audio;
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueueTimer? _sleepTimer;
    private AmbientNoiseHudWindow? _window;
    private bool _isVisible;
    private bool _disposed;

    public AmbientNoiseController(Func<string?> appearance, Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _audio = new Win32AmbientNoiseDriver(() => (
            _model.MasterVolume / 100.0,
            _model.BrownVolume / 100.0,
            _model.PinkVolume / 100.0,
            _model.RainVolume / 100.0,
            _model.WhiteVolume / 100.0));

        if (DispatcherQueue.GetForCurrentThread() is { } queue)
        {
            _sleepTimer = queue.CreateTimer();
            _sleepTimer.Interval = TimeSpan.FromMilliseconds(AmbientNoiseMetrics.SleepTickIntervalMs);
            _sleepTimer.IsRepeating = true;
            _sleepTimer.Tick += OnSleepTick;
        }
    }

    /// <summary>Current concise status line.</summary>
    public string Summary => _model.FormatSummary();

    /// <summary>Whether ambient noise plays.</summary>
    public bool IsPlaying => _model.IsPlaying;

    /// <summary>Toggles mixer HUD visibility without unexpectedly stopping playing audio.</summary>
    public void ToggleMixerHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_isVisible)
        {
            HideHud();
        }
        else
        {
            ShowHud();
        }
        _setStatus(_model.FormatSummary());
    }

    /// <summary>Toggles ambient noise playback directly.</summary>
    public void TogglePlayback()
    {
        if (_disposed)
        {
            return;
        }
        _ = _model.TogglePlayPause(NowMs(), this);
        _setStatus(_model.FormatSummary());
    }

    /// <summary>Applies updated appearance theme if the mixer HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public bool StartAudio() => !_disposed && _audio.Start();

    /// <inheritdoc />
    public void StopAudio() => _audio.Stop();

    /// <inheritdoc />
    public void UpdateHud()
    {
        if (!_disposed)
        {
            _window?.Render(_model);
        }
    }

    /// <inheritdoc />
    public void SetSleepTicking(bool active)
    {
        if (_sleepTimer is null || _disposed)
        {
            return;
        }
        if (active)
        {
            if (!_sleepTimer.IsRunning)
            {
                _sleepTimer.Start();
            }
        }
        else if (_sleepTimer.IsRunning)
        {
            _sleepTimer.Stop();
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _sleepTimer?.Stop();
        _model.Shutdown(this);
        _audio.Dispose();
        var window = _window;
        _window = null;
        _isVisible = false;
        window?.ForceClose();
    }

    private void ShowHud()
    {
        var window = EnsureWindow();
        window.Render(_model);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _isVisible = true;
    }

    private void HideHud()
    {
        _isVisible = false;
        _window?.AppWindow.Hide();
    }

    private AmbientNoiseHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new AmbientNoiseHudWindow(_appearance());
        created.PlayPauseRequested += () =>
        {
            _ = _model.TogglePlayPause(NowMs(), this);
            _setStatus(_model.FormatSummary());
        };
        created.PresetRequested += preset =>
        {
            _model.ApplyPreset(preset, this);
            _setStatus(_model.FormatSummary());
        };
        created.MasterVolumeChanged += v => _ = _model.SetMasterVolume(v, this);
        created.BrownVolumeChanged += v => _ = _model.SetBrownVolume(v, this);
        created.PinkVolumeChanged += v => _ = _model.SetPinkVolume(v, this);
        created.RainVolumeChanged += v => _ = _model.SetRainVolume(v, this);
        created.WhiteVolumeChanged += v => _ = _model.SetWhiteVolume(v, this);
        created.CycleSleepTimerRequested += () => _ = _model.CycleSleepTimer(NowMs(), this);
        created.HideRequested += HideHud;
        _window = created;
        return created;
    }

    private void OnSleepTick(DispatcherQueueTimer sender, object args)
    {
        if (_disposed)
        {
            sender.Stop();
            return;
        }
        _ = _model.Tick(NowMs(), this);
        if (_model.JustAutoStopped)
        {
            _setStatus(_model.FormatSummary());
        }
    }

    private static long NowMs() => Stopwatch.GetTimestamp() * 1_000L / Stopwatch.Frequency;
}

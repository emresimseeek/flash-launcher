using Flash.App.Settings;
using Flash.Kit.SystemMonitor;
using Microsoft.UI.Dispatching;

namespace Flash.App.SystemMonitor;

/// <summary>Owns the lazy <see cref="TrayMonitorWindow"/>, Win32 sampler, and on-demand 2 s timer.</summary>
internal sealed class TrayMonitorController : ITrayMonitorPresenter
{
    private readonly TrayMonitorModel _model = new();
    private readonly Win32SystemStatsSampler _sampler = new();
    private readonly Func<string?> _appearance;
    private TrayMonitorWindow? _window;
    private DispatcherQueueTimer? _timer;

    public TrayMonitorController(Func<string?> appearance)
    {
        _appearance = appearance;
    }

    /// <summary>True while the Mini System Monitor pill and sampling timer are active.</summary>
    public bool IsEnabled => _model.IsEnabled;

    /// <summary>Toggles Mini System Monitor on or off; returns new enabled state.</summary>
    public bool Toggle()
    {
        var initial = _model.IsEnabled ? null : _sampler.Sample();
        return _model.Toggle(this, initial);
    }

    /// <summary>Applies updated appearance theme if the pill window has been created.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Stops the timer, resets the sampler, and closes the pill window on app shutdown.</summary>
    public void Close()
    {
        _model.Disable(this);
        _sampler.Reset();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    /// <inheritdoc />
    public void Show(string text, bool isHighLoad)
    {
        var window = EnsureWindow();
        window.Render(text, isHighLoad);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
    }

    /// <inheritdoc />
    public void Update(string text, bool isHighLoad) => _window?.Render(text, isHighLoad);

    /// <inheritdoc />
    public void Hide()
    {
        _sampler.Reset();
        _window?.AppWindow.Hide();
    }

    /// <inheritdoc />
    public void StartTimer()
    {
        if (_timer is null)
        {
            var queue = DispatcherQueue.GetForCurrentThread();
            if (queue is null)
            {
                return;
            }
            _timer = queue.CreateTimer();
            _timer.Interval = TimeSpan.FromMilliseconds(TrayMonitorMetrics.SampleIntervalMs);
            _timer.Tick += (_, _) => OnTick();
        }
        if (!_timer.IsRunning)
        {
            _timer.Start();
        }
    }

    /// <inheritdoc />
    public void StopTimer() => _timer?.Stop();

    private TrayMonitorWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new TrayMonitorWindow(_appearance());
        created.ModeCycleRequested += () => _ = _model.CycleMode(this);
        created.HideRequested += () => _model.Disable(this);
        _window = created;
        return created;
    }

    private void OnTick()
    {
        if (!_model.IsEnabled)
        {
            StopTimer();
            return;
        }
        _model.IngestSample(_sampler.Sample(), this);
    }
}

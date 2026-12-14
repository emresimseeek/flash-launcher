using System.Diagnostics;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.DesktopShell;

/// <summary>
/// Owns the island's model and its window: the window is made the first time the island has something to show
/// and closed again when the switch goes off. Timers run only while they have work: the resize animation for a few
/// frames and a one-shot collapse after the pointer leaves; everything else follows the sources' own events.
/// </summary>
internal sealed partial class FlashIslandController : IDisposable
{
    private readonly IslandModel _model = new();
    private readonly Func<string?> _appearance;
    private readonly DispatcherQueueTimer _collapse;
    private readonly DispatcherQueueTimer _frames;
    private FlashIslandWindow? _window;
    private ShellRect _from;
    private ShellRect _to;
    private int _step;
    private bool _shown;
    private bool _disposed;

    public FlashIslandController(DispatcherQueue queue, Func<string?> appearance)
    {
        _appearance = appearance;
        _collapse = queue.CreateTimer();
        _collapse.IsRepeating = false;
        _collapse.Tick += (_, _) =>
        {
            if (_model.Tick(NowMs()))
            {
                Apply();
            }
        };
        _frames = queue.CreateTimer();
        _frames.IsRepeating = true;
        _frames.Interval = TimeSpan.FromMilliseconds(ShellLayout.AnimationFrameMs);
        _frames.Tick += (_, _) => NextFrame();
    }

    /// <summary>Whether a top bar shows on the primary monitor (the island then sits below it).</summary>
    public Func<bool> BarShown { get; set; } = () => false;

    /// <summary>Raised when the resting pill is clicked.</summary>
    public event Action? IdleClicked;

    /// <summary>Raised by the timer's Pause/Resume button.</summary>
    public event Action? TimerToggleRequested;

    /// <summary>Raised by the timer's Cancel button.</summary>
    public event Action? TimerCancelRequested;

    /// <summary>Raised by the player's buttons: -1 previous, 0 play/pause, 1 next.</summary>
    public event Action<int>? MediaRequested;

    /// <summary>Raised after the island appeared, moved or went away.</summary>
    public event Action? PlacementChanged;

    /// <summary>What the island shows now.</summary>
    public IslandView View => _model.View;

    /// <summary>Where the island is (its resting rectangle), or null while hidden.</summary>
    public ShellRect? Bounds => _shown ? _to : null;

    /// <summary>Applies new inputs.</summary>
    public void Update(ShellInputs inputs)
    {
        if (_disposed)
        {
            return;
        }
        var wasEnabled = _model.Inputs.Enabled;
        if (_model.Update(inputs) || wasEnabled != inputs.Enabled)
        {
            Apply();
        }
    }

    /// <summary>Places the island again (the bar or the displays changed).</summary>
    public void Relayout()
    {
        if (!_disposed && _shown)
        {
            Apply(animate: false);
        }
    }

    /// <summary>The live dictation level.</summary>
    public void SetLevel(double level, bool breathing) => _window?.SetLevel(level, breathing);

    /// <summary>The track's cover.</summary>
    public void ShowArt(ImageSource? art) => _window?.ShowArt(art);

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _collapse.Stop();
        _frames.Stop();
        CloseWindow();
    }

    private void Apply(bool animate = true)
    {
        var view = _model.View;
        if (!view.Visible)
        {
            _frames.Stop();
            _collapse.Stop();
            if (!_model.Inputs.Enabled)
            {
                // Switched off: nothing of the island stays in memory.
                CloseWindow();
            }
            else
            {
                _window?.HideIsland();
            }
            SetShown(false);
            return;
        }
        if (Win32Monitors.Primary() is not { } monitor)
        {
            return;
        }
        var window = EnsureWindow();
        window.Render(view);
        var target = ShellLayout.IslandBounds(monitor.Bounds, monitor.Scale, view.Activity, view.Expanded, BarShown());
        if (!_shown || !animate)
        {
            _frames.Stop();
            _from = target;
            _to = target;
            ShellUi.Place(window, target);
            if (!_shown)
            {
                window.AppWindow.Show(activateWindow: false);
            }
            SetShown(true, moved: true);
            return;
        }
        if (target == _to)
        {
            return;
        }
        // A new target mid-animation starts from where the window is now.
        _from = _frames.IsRunning ? ShellLayout.Frame(_from, _to, _step) : _to;
        _to = target;
        _step = 0;
        _frames.Start();
        PlacementChanged?.Invoke();
    }

    private void NextFrame()
    {
        if (_window is not { } window || !_shown)
        {
            _frames.Stop();
            return;
        }
        _step++;
        ShellUi.Place(window, ShellLayout.Frame(_from, _to, _step));
        if (_step >= ShellLayout.AnimationSteps)
        {
            _frames.Stop();
            _from = _to;
        }
    }

    private void SetShown(bool shown, bool moved = false)
    {
        var changed = shown != _shown;
        _shown = shown;
        if (changed)
        {
            AppLog.Info(_model.LogLine());
        }
        if (changed || moved)
        {
            PlacementChanged?.Invoke();
        }
    }

    private FlashIslandWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var window = new FlashIslandWindow(_appearance());
        window.HoverStarted += () =>
        {
            _collapse.Stop();
            if (_model.PointerEntered())
            {
                Apply();
            }
        };
        window.HoverEnded += () =>
        {
            if (_model.PointerExited(NowMs()) is { } wait)
            {
                _collapse.Interval = TimeSpan.FromMilliseconds(wait);
                _collapse.Start();
            }
        };
        window.IdleClicked += () => IdleClicked?.Invoke();
        window.TimerToggleRequested += () => TimerToggleRequested?.Invoke();
        window.TimerCancelRequested += () => TimerCancelRequested?.Invoke();
        window.MediaRequested += step => MediaRequested?.Invoke(step);
        _window = window;
        return window;
    }

    private void CloseWindow()
    {
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private static long NowMs() => Stopwatch.GetTimestamp() * 1_000L / Stopwatch.Frequency;
}

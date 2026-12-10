using Flash.App.Settings;
using Flash.Kit.Speech;
using Microsoft.UI.Dispatching;

namespace Flash.App.Speech;

/// <summary>Owns <see cref="ReadAloudModel"/>, <see cref="WinRtReadAloudDriver"/>, and the lazy HUD pill window.</summary>
internal sealed partial class ReadAloudController : IReadAloudHud, IDisposable
{
    private readonly ReadAloudModel _model = new();
    private readonly WinRtReadAloudDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private readonly DispatcherQueue? _dispatcher;
    private ReadAloudHudWindow? _window;
    private bool _disposed;

    public ReadAloudController(Func<string?> appearance, Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
        _dispatcher = DispatcherQueue.GetForCurrentThread();
    }

    /// <summary>True while speech is actively playing or paused.</summary>
    public bool IsActive => _model.IsActive;

    /// <summary>Starts reading <paramref name="rawText"/> aloud asynchronously.</summary>
    public async Task SpeakAsync(string? rawText)
    {
        if (_disposed)
        {
            return;
        }
        var started = await _model.SpeakAsync(rawText, _driver, this);
        // A call replaced by Stop or a newer call leaves no error; its status line belongs to the replacement.
        if (started || _model.LastError is not null)
        {
            RunOnUi(() => _setStatus(_model.FormatStatus()));
        }
    }

    /// <summary>Stops any active speech and hides the HUD.</summary>
    public void Stop()
    {
        _model.Stop(_driver, this);
        RunOnUi(() => _setStatus("Stopped reading"));
    }

    /// <summary>Applies updated appearance theme if the HUD window has been created.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void Show(string statusText, bool isPaused) =>
        RunOnUi(() =>
        {
            if (_disposed)
            {
                return;
            }
            var window = EnsureWindow();
            window.Render(statusText, ReadAloudModel.FormatRate(_model.Rate), isPaused);
            window.AppWindow.Show(activateWindow: false);
            _ = WindowGlue.Activate(window);
        });

    /// <inheritdoc />
    public void Update(string statusText, bool isPaused) =>
        RunOnUi(() =>
        {
            if (!_disposed)
            {
                _window?.Render(statusText, ReadAloudModel.FormatRate(_model.Rate), isPaused);
            }
        });

    /// <inheritdoc />
    public void Hide() =>
        RunOnUi(() => _window?.AppWindow.Hide());

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _model.Stop(_driver, hud: null);
        _driver.Dispose();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private ReadAloudHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        var created = new ReadAloudHudWindow(_appearance());
        created.RateCycleRequested += OnRateCycleRequested;
        created.PauseToggleRequested += () => _model.TogglePause(_driver, this);
        created.StopRequested += Stop;
        _window = created;
        return created;
    }

    private void OnRateCycleRequested()
    {
        _ = _model.CycleRate(this);
        if (_model.IsActive && !string.IsNullOrEmpty(_model.CurrentText))
        {
            _ = SpeakAsync(_model.CurrentText);
        }
    }

    private void RunOnUi(Action work)
    {
        if (_dispatcher is null || _dispatcher.HasThreadAccess)
        {
            work();
        }
        else
        {
            _ = _dispatcher.TryEnqueue(() => work());
        }
    }
}

namespace Flash.Kit.Files;

/// <summary>
/// The recreate rule every folder watch of the app shares: a watch stopped by a completion error is
/// tried again after 1 s, then 2, 4 ... up to 60 s, at most <see cref="RescanPolicy.MaxTries"/> times;
/// the first try that works ends it, and the owner rescans what the gap may have missed.
/// </summary>
public sealed class WatchRetry : IDisposable
{
    private readonly Func<TimeSpan, Action, IDisposable> _after;
    private readonly Func<bool> _start;
    private readonly Action _back;
    private IDisposable? _next;
    private int _tries;

    /// <summary>A retry over a scheduler.</summary>
    /// <param name="after">Runs an action once a delay has passed; disposing the result cancels it.</param>
    /// <param name="start">One try: true when the watch runs again.</param>
    /// <param name="back">Called once the watch runs again.</param>
    public WatchRetry(Func<TimeSpan, Action, IDisposable> after, Func<bool> start, Action back)
    {
        _after = after;
        _start = start;
        _back = back;
    }

    /// <summary>Whether a try is scheduled.</summary>
    public bool Waiting => _next is not null;

    /// <summary>Whether the cap was reached without the watch coming back.</summary>
    public bool GaveUp { get; private set; }

    /// <summary>Tries made since the last failure.</summary>
    public int Tries => _tries;

    /// <summary>The watch stopped: tries begin (a retry already waiting keeps its place).</summary>
    public void Failed()
    {
        if (_next is not null)
        {
            return;
        }
        _tries = 0;
        GaveUp = false;
        Schedule();
    }

    /// <inheritdoc/>
    public void Dispose()
    {
        _next?.Dispose();
        _next = null;
    }

    private void Schedule()
    {
        _tries++;
        _next = _after(RescanPolicy.Delay(_tries), () =>
        {
            _next = null;
            if (_start())
            {
                _back();
                return;
            }
            if (_tries >= RescanPolicy.MaxTries)
            {
                GaveUp = true;
                return;
            }
            Schedule();
        });
    }
}

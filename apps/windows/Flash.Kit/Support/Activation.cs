namespace Flash.Kit.Support;

/// <summary>
/// The process's activation, read once: a packaged app gets its arguments only on the first read, so
/// everything else reads this cache.
/// </summary>
public sealed class LaunchContext<TActivation>(Func<TActivation> read, Func<TActivation, string?> arguments)
    where TActivation : class
{
    private TActivation? _activation;
    private string? _arguments;

    /// <summary>The activation, read on first use.</summary>
    public TActivation Activation => _activation ??= read();

    /// <summary>The launch arguments, or "" for any other kind of activation.</summary>
    public string Arguments => _arguments ??= arguments(Activation) ?? "";
}

/// <summary>
/// Hands a redirected launch to the UI thread. The activation event fires on a thread no page names,
/// possibly before XAML has a queue; the queue check and the pending flag share one lock, so a request
/// that races the start is replayed instead of lost.
/// </summary>
public sealed class ActivationGate
{
    private readonly Lock _lock = new();
    private Func<Action, bool>? _post;
    private Action? _replay;
    private bool _pending;

    /// <summary>A redirected launch arrived. False when the UI queue refused it (the app is quitting).</summary>
    public bool Arrive()
    {
        Func<Action, bool> post;
        Action replay;
        lock (_lock)
        {
            if (_post is null || _replay is null)
            {
                _pending = true;
                return true;
            }
            post = _post;
            replay = _replay;
        }
        return post(replay);
    }

    /// <summary>The UI queue exists now (called once, on the UI thread); a request kept meanwhile runs at once.</summary>
    public void Open(Func<Action, bool> post, Action replay)
    {
        bool pending;
        lock (_lock)
        {
            _post = post;
            _replay = replay;
            pending = _pending;
            _pending = false;
        }
        if (pending)
        {
            replay();
        }
    }
}

/// <summary>
/// The second launch's hand-over to the running instance. The redirect must be awaited or it fails,
/// and a first instance that hangs or is quitting must never keep the second one alive.
/// </summary>
public static class RedirectWait
{
    /// <summary>Runs <paramref name="redirect"/> on a pool thread and waits for it through <paramref name="wait"/>
    /// (the caller's own wait, a COM-aware one on an STA), at most <paramref name="bound"/>. True when the
    /// redirect ended in time.</summary>
    public static bool Run(Func<Task> redirect, TimeSpan bound, Func<WaitHandle, TimeSpan, bool> wait)
    {
        var done = new ManualResetEvent(false);
        // Set only when the redirect itself ends, never on a timer of its own: a second timer with the same
        // bound races the caller's wait, and a hung redirect then looks finished.
        _ = Task.Run(redirect).ContinueWith(
            ended =>
            {
                // A failed redirect ends the wait like a finished one; the process exits either way. Read
                // so the failure is not reported later as unobserved.
                _ = ended.Exception;
                _ = done.Set();
            },
            CancellationToken.None,
            TaskContinuationOptions.ExecuteSynchronously,
            TaskScheduler.Default);
        var finished = wait(done, bound);
        if (finished)
        {
            done.Dispose();
        }
        // On a timeout the event stays open: the redirect may still set it, and the process exits next.
        return finished;
    }
}

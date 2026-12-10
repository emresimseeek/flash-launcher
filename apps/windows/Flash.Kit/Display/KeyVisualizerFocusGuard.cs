namespace Flash.Kit.Display;

/// <summary>Asks, off the keyboard hook, whether the focused element is a password field and what the
/// foreground window is called.</summary>
public interface IFocusedFieldProbe
{
    /// <summary>Sends the question; <paramref name="answer"/> runs at most once, on any thread, with null
    /// for a password flag that could not be read. False when the question could not be sent, and then the
    /// answer never runs.</summary>
    bool Ask(Action<bool?, string?> answer);
}

/// <summary>
/// The Key Visualizer's shield state, read by the keyboard hook without a lock. Every focus change makes it
/// unknown at once and asks the probe again; only the answer to the latest change may clear it. Unknown,
/// a failed read and a password field all count as protected, so a key typed before the answer arrives is
/// never shown.
/// </summary>
public sealed class KeyVisualizerFocusGuard
{
    private const long Unknown = 0;
    private const long Clear = 1;
    private const long Shielded = 2;
    private const long VerdictMask = 3;

    // The generation of the latest focus change above two verdict bits, so one compare-exchange settles
    // an answer only while no newer change has come in.
    private long _state;
    private int _asking;
    private IFocusedFieldProbe? _probe;

    /// <summary>True unless the latest focus change was answered as a plain field in a plain window.</summary>
    public bool IsProtected => (Volatile.Read(ref _state) & VerdictMask) != Clear;

    /// <summary>Starts answering focus changes through <paramref name="probe"/> and asks once for the
    /// element focused now.</summary>
    public void Start(IFocusedFieldProbe probe)
    {
        ArgumentNullException.ThrowIfNull(probe);
        Volatile.Write(ref _probe, probe);
        FocusChanged();
    }

    /// <summary>Stops asking; any answer still on its way is dropped and the state stays protected.</summary>
    public void Stop()
    {
        Volatile.Write(ref _probe, null);
        NewGeneration();
    }

    /// <summary>The focus or the foreground window moved: protected until the probe answers again.</summary>
    public void FocusChanged()
    {
        NewGeneration();
        AskIfNeeded();
    }

    private void NewGeneration()
    {
        long seen;
        long next;
        do
        {
            seen = Volatile.Read(ref _state);
            next = (((seen >> 2) + 1) << 2) | Unknown;
        }
        while (Interlocked.CompareExchange(ref _state, next, seen) != seen);
    }

    // One question at a time: a storm of focus events costs one probe call, and the answer that comes
    // back stale triggers the next.
    private void AskIfNeeded()
    {
        var probe = Volatile.Read(ref _probe);
        if (probe is null || (Volatile.Read(ref _state) & VerdictMask) != Unknown)
        {
            return;
        }
        if (Interlocked.Exchange(ref _asking, 1) != 0)
        {
            return;
        }
        var generation = Volatile.Read(ref _state) >> 2;
        if (!probe.Ask((isPassword, title) => Settle(generation, isPassword, title)))
        {
            // Nothing to wait for; the state stays unknown, which is protected.
            Volatile.Write(ref _asking, 0);
        }
    }

    private void Settle(long generation, bool? isPassword, string? title)
    {
        var verdict = isPassword == false && !SensitiveTitles.Matches(title) ? Clear : Shielded;
        _ = Interlocked.CompareExchange(ref _state, (generation << 2) | verdict, (generation << 2) | Unknown);
        // A full fence: a focus change that saw a question in flight must be seen by the check below.
        _ = Interlocked.Exchange(ref _asking, 0);
        AskIfNeeded();
    }
}

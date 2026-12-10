using Flash.Kit.Paste;

namespace Flash.Kit.Keys;

/// <summary>One expansion's state, shared by the key thread (which may cancel it) and the clipboard
/// thread (which starts its injection); whichever moves it first wins.</summary>
public sealed class ExpansionTicket
{
    private const int Pending = 0;
    private const int Cancelled = 1;
    private const int Injecting = 2;
    private int _state;

    /// <summary>A foreign key or mouse button: cancels it unless its injection already started.</summary>
    public bool TryCancel() => Interlocked.CompareExchange(ref _state, Cancelled, Pending) == Pending;

    /// <summary>The job is about to inject: false when it was cancelled first.</summary>
    public bool TryStartInjecting() => Interlocked.CompareExchange(ref _state, Injecting, Pending) == Pending;

    /// <summary>Whether it was cancelled.</summary>
    public bool IsCancelled => Volatile.Read(ref _state) == Cancelled;
}

/// <summary>
/// The facts the key thread needs from the other threads, as atomics only: no lock is ever taken on
/// the key path. A bumped generation makes the key thread send one "other" key before the next one, so
/// a keyword can never be completed across an injection, an unlock, a start or a Flash window.
/// </summary>
public sealed class KeyLane(Func<long> now, long frequency)
{
    private int _generation;
    private int _injections;
    private long _lastSendEnd;
    private int _flashActive;
    private int _quitting;
    private ExpansionTicket? _pending;
    private int _droppedByTag;
    private int _droppedByWindow;

    /// <summary>How long after Flash's last injected event an untagged synthetic event still counts as Flash's own.</summary>
    public static readonly TimeSpan InjectionWindow = TimeSpan.FromMilliseconds(50);

    /// <summary>The generation now.</summary>
    public int Generation => Volatile.Read(ref _generation);

    /// <summary>Something happened that no keyword may span.</summary>
    public void BumpGeneration() => Interlocked.Increment(ref _generation);

    /// <summary>Whether a Flash window is active (nothing expands inside Flash).</summary>
    public bool FlashWindowActive
    {
        get => Volatile.Read(ref _flashActive) != 0;
        set
        {
            Volatile.Write(ref _flashActive, value ? 1 : 0);
            BumpGeneration();
        }
    }

    /// <summary>Whether the app is quitting (a job not started drops itself).</summary>
    public bool Quitting
    {
        get => Volatile.Read(ref _quitting) != 0;
        set => Volatile.Write(ref _quitting, value ? 1 : 0);
    }

    /// <summary>The expansion waiting for its job, or null.</summary>
    public ExpansionTicket? Pending
    {
        get => Volatile.Read(ref _pending);
        set => Volatile.Write(ref _pending, value);
    }

    /// <summary>An injection starts (any thread).</summary>
    public void InjectionStarted() => Interlocked.Increment(ref _injections);

    /// <summary>An injection's last send returned: the window runs on for <see cref="InjectionWindow"/>, and
    /// the next real key first sends "other".</summary>
    public void InjectionEnded()
    {
        Volatile.Write(ref _lastSendEnd, now());
        _ = Interlocked.Decrement(ref _injections);
        BumpGeneration();
    }

    /// <summary>Whether <paramref name="stamp"/> falls inside an injection or its trailing window.</summary>
    public bool InInjectionWindow(long stamp)
    {
        if (Volatile.Read(ref _injections) > 0)
        {
            return true;
        }
        var end = Volatile.Read(ref _lastSendEnd);
        return end != 0 && stamp - end <= (long)(InjectionWindow.TotalSeconds * frequency);
    }

    /// <summary>An event dropped as Flash's own, by its tag or by the injection window.</summary>
    public void CountDropped(bool byTag)
    {
        if (byTag)
        {
            Interlocked.Increment(ref _droppedByTag);
        }
        else
        {
            Interlocked.Increment(ref _droppedByWindow);
        }
    }

    /// <summary>The dropped counts so far.</summary>
    public (int ByTag, int ByWindow) Dropped => (Volatile.Read(ref _droppedByTag), Volatile.Read(ref _droppedByWindow));
}

/// <summary>An injector that tells the lane when Flash's own events are on their way, for every paste.</summary>
public sealed class LaneInjector(IInputInjector inner, KeyLane lane) : IInputInjector
{
    /// <inheritdoc />
    public int Send(IReadOnlyList<KeyStroke> strokes)
    {
        lane.InjectionStarted();
        try
        {
            return inner.Send(strokes);
        }
        finally
        {
            lane.InjectionEnded();
        }
    }

    /// <inheritdoc />
    public IReadOnlyList<ushort> HeldModifiers() => inner.HeldModifiers();
}

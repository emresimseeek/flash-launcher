namespace Flash.Kit.Support;

/// <summary>
/// Tells a slow request whether it is still the one the user wants. Each start takes a ticket, and a newer
/// start or a cancel makes every older ticket stale, so work that finishes late can drop its result instead
/// of overwriting newer state. Safe from any thread: results and media callbacks arrive off the UI thread.
/// </summary>
public sealed class LatestRequest
{
    private long _current;

    /// <summary>Starts a request and returns its ticket; every earlier ticket becomes stale.</summary>
    public long Begin() => Interlocked.Increment(ref _current);

    /// <summary>Makes every ticket handed out so far stale.</summary>
    public void Cancel() => Interlocked.Increment(ref _current);

    /// <summary>True while <paramref name="ticket"/> is the newest request and nothing cancelled it.</summary>
    public bool IsCurrent(long ticket) => Interlocked.Read(ref _current) == ticket;
}

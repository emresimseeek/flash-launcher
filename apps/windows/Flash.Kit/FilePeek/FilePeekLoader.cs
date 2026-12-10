using Flash.Kit.Support;

namespace Flash.Kit.FilePeek;

/// <summary>A finished inspection with the ticket of the peek that asked for it.</summary>
public readonly record struct FilePeekResult(long Ticket, FilePeekSnapshot Snapshot);

/// <summary>
/// Runs Quick Peek inspections off the UI thread (a slow share or a large folder must not freeze the
/// launcher) and keeps only the newest: a result whose peek was replaced or cancelled comes back null.
/// </summary>
public sealed class FilePeekLoader
{
    private readonly LatestRequest _latest = new();
    private readonly Func<string, FilePeekSnapshot> _inspect;

    /// <summary>Creates a loader; <paramref name="inspect"/> replaces <see cref="FilePeekModel.Inspect"/> in tests.</summary>
    public FilePeekLoader(Func<string, FilePeekSnapshot>? inspect = null)
    {
        _inspect = inspect ?? (path => FilePeekModel.Inspect(path));
    }

    /// <summary>Inspects <paramref name="path"/> on a pool thread; null when a newer peek or a cancel replaced it.</summary>
    public async Task<FilePeekResult?> InspectAsync(string path)
    {
        var ticket = _latest.Begin();
        var snapshot = await Task.Run(() => _inspect(path)).ConfigureAwait(false);
        return _latest.IsCurrent(ticket) ? new FilePeekResult(ticket, snapshot) : null;
    }

    /// <summary>True while <paramref name="ticket"/> still belongs to the newest peek.</summary>
    public bool IsCurrent(long ticket) => _latest.IsCurrent(ticket);

    /// <summary>Drops every peek still running, for example when the window shuts down.</summary>
    public void Cancel() => _latest.Cancel();
}

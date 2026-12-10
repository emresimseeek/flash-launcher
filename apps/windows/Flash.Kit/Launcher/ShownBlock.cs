namespace Flash.Kit.Launcher;

/// <summary>
/// The block the panel's realized rows were last filled from (UI thread). A query of a scope with a slow
/// phase delivers a second block under the same query number, often with the same row count, and Enter
/// resolves against that second block; so a refill is keyed by query and block number together, or the
/// rows on screen would name other apps than the ones Enter opens.
/// </summary>
public sealed class ShownBlock
{
    private (ulong Query, ulong Block)? _shown;

    /// <summary>True when <paramref name="block"/> is not the one the rows show, which it then becomes.</summary>
    public bool NeedsRefill(IRowBlock block)
    {
        var key = (block.QueryNo, block.BlockNo);
        if (_shown == key)
        {
            return false;
        }
        _shown = key;
        return true;
    }

    /// <summary>No rows are shown any more.</summary>
    public void Clear() => _shown = null;
}

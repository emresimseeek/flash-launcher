namespace Flash.Kit.Launcher;

public sealed partial class SearchSession
{
    /// <summary>
    /// Whether the block shown answers the latest query: a row digit opens only what the user can see is current,
    /// never a row of an older block still on screen while the next one is on its way.
    /// </summary>
    public bool IsLatestBlock => Block is { } block && block.QueryNo == _latestQueryNo;
}

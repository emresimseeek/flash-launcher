using Flash.Core;

namespace Flash.Kit.Launcher;

public sealed partial class SearchSession
{
    /// <summary>Whether the block shown is a <c>flash://item</c> link's confirmation row rather than a search's.</summary>
    public bool IsLinkBlock { get; private set; }

    /// <summary>
    /// A <c>flash://search</c> link: whatever scope or page was open is left, and <paramref name="text"/> is searched
    /// in <paramref name="scope"/> as typed. The text never matches an instant plugin keyword: the link named its scope.
    /// No row is armed until the user moves, clicks or types, so a page cannot line up a command for one Enter.
    /// </summary>
    public void OpenSearchLink(SearchScope scope, string text)
    {
        ResetForLink();
        if (scope != SearchScope.Root)
        {
            EnterScope(scope, text, unselected: true);
            return;
        }
        IsUnselected = true;
        Text = text;
        Run(stale: false);
        Changed?.Invoke();
    }

    /// <summary>
    /// A <c>flash://item</c> link: its single confirmation row is shown at the root, selected and ready for Enter.
    /// The session owns <paramref name="block"/> from here; its query number is adopted so the row resolves.
    /// </summary>
    public void ShowLinkItem(IRowBlock block)
    {
        ResetForLink();
        Block = block;
        IsLinkBlock = true;
        _latestQueryNo = block.QueryNo;
        Changed?.Invoke();
    }

    // Back to an empty root with nothing pending, as a hide leaves it, without searching anything yet.
    private void ResetForLink()
    {
        ClearPending();
        _composing = false;
        _pageReturn = null;
        _instantKeyword = null;
        // Counted even at the root: the window copies the session's text into the field only on a new entry,
        // and a link replaces whatever was typed.
        ScopeEntries++;
        Scope = SearchScope.Root;
        PluginId = "";
        PluginFilter = "";
        PluginCursor = "";
        ActiveWindowPreset = WindowPreset.Default;
        ResetFilters();
        Text = "";
        _queryText = "";
        Selection = 0;
        IsUnselected = false;
        DropBlock();
        _latestQueryNo = 0;
        _staleRerun = false;
    }
}

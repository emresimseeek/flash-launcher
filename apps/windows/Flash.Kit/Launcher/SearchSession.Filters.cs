using Flash.Core;
using Flash.Kit.Clipboard;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.Kit.Launcher;

public sealed partial class SearchSession
{
    /// <summary>The clipboard scope's kind filter; every kind outside the scope.</summary>
    public ClipKindFilter ClipFilter { get; private set; } = ClipKindFilter.All;

    /// <summary>The clipboard scope's tag filter; empty (every tag) outside the scope or while a kind is picked.</summary>
    public string ClipTag { get; private set; } = "";

    /// <summary>The tags the clipboard filter offers, read from the per-app tag rules on each entry into the scope.</summary>
    public IReadOnlyList<string> ClipTags { get; private set; } = [];

    /// <summary>The emoji scope's category tag; empty (every category) outside the scope.</summary>
    public string EmojiCategory { get; private set; } = "";

    /// <summary>The tiles in one emoji grid line, which the window sets from its size.</summary>
    public int EmojiColumns { get; set; } = EmojiGrid.Columns(LauncherWindowSize.Default);

    /// <summary>Whether the emoji grid is the scope's surface.</summary>
    public bool InEmojiScope => Scope == SearchScope.Emoji;

    /// <summary>Whether Left and Right step through cells (a plugin grid or the emoji grid) when the caret allows.</summary>
    public bool HasCellGrid => Grid is not null || InEmojiScope;

    /// <summary>
    /// Tab and Shift+Tab inside a scope with a filter: the emoji scope steps its category, the clipboard scope its
    /// kind filter, with or without typed text, and the scope's query runs again. False elsewhere.
    /// </summary>
    public bool StepFilter(bool backwards)
    {
        var delta = backwards ? -1 : 1;
        switch (Scope)
        {
            case SearchScope.Emoji:
                SetEmojiCategory(EmojiGrid.StepCategory(EmojiCategory, delta));
                return true;
            case SearchScope.Clipboard:
                // Tab steps the kinds only; a picked tag counts as All, so the first step leaves it.
                SetClipFilter(ClipKindFilters.Step(ClipFilter, delta));
                return true;
            default:
                return false;
        }
    }

    /// <summary>Picks an emoji category (a pill click); the scope's query runs again from the first tile.</summary>
    public void SetEmojiCategory(string tag)
    {
        if (!InEmojiScope || tag == EmojiCategory)
        {
            return;
        }
        EmojiCategory = tag;
        Rerun();
    }

    /// <summary>Picks a clip kind filter (the picker); a picked tag is dropped, and the scope's query runs again
    /// from the first clip.</summary>
    public void SetClipFilter(ClipKindFilter filter)
    {
        if (!InClipboardScope || (filter == ClipFilter && ClipTag.Length == 0))
        {
            return;
        }
        ClipFilter = filter;
        ClipTag = "";
        Rerun();
    }

    /// <summary>Picks a clip tag (one of the picker's tag entries); the kind filter goes back to every kind, as on
    /// the Mac, and the scope's query runs again from the first clip.</summary>
    public void SetClipTag(string tag)
    {
        ArgumentNullException.ThrowIfNull(tag);
        if (!InClipboardScope || (tag == ClipTag && ClipFilter == ClipKindFilter.All))
        {
            return;
        }
        ClipFilter = ClipKindFilter.All;
        ClipTag = tag;
        Rerun();
    }

    // A changed filter is a new query: the old block's rows no longer answer it, and the selection starts over.
    private void Rerun()
    {
        ClearPending();
        Selection = 0;
        _staleRerun = false;
        _queryText = Text;
        _latestQueryNo = ScopeSearch(Text);
        Changed?.Invoke();
    }

    // A built-in scope's search with the scope's own filter. Typed text always reaches the core as typed: a tag is
    // only ever picked, so "#ff00aa" stays a colour query.
    private ulong ScopeSearch(string text) =>
        core.Search(text, Scope, ClipKindFilters.Kinds(ClipFilter), InClipboardScope ? ClipTag : EmojiCategory);

    // Every scope entry and exit starts its filters over, as the Mac app's scopes do.
    private void ResetFilters()
    {
        ClipFilter = ClipKindFilter.All;
        ClipTag = "";
        EmojiCategory = "";
        ClipTags = InClipboardScope ? ReadClipTags() : [];
    }

    // The core lists no tags, so the picker offers what the capture rules can put on a clip; read on each entry so
    // a rule added in Settings shows without a relaunch.
    private IReadOnlyList<string> ReadClipTags()
    {
        try
        {
            return ClipTagFilter.Tags(Toml.StringMap(core.GetSetting(ClipTagFilter.SettingKey)));
        }
        catch (FlashException e)
        {
            AppLog.Info($"clip tags not read kind={e.Kind}");
            return ClipTagFilter.Tags(null);
        }
    }

    // The emoji grid moves by tile and by grid line, a line being the session's column count of tiles.
    private int EmojiMove(GridMove move) =>
        EmojiGrid.Move(Selection, move, Block?.Count ?? 0, EmojiColumns);

    // Clipboard history and File Search open with the studio-sized split inspector; other built-in scopes keep the standard size.
    private static WindowPreset PresetFor(SearchScope scope) =>
        scope == SearchScope.Clipboard || Flash.Kit.Files.FilePreviewFormatter.IsFileInspectorScope(scope)
            ? WindowPreset.Studio
            : WindowPreset.Default;
}

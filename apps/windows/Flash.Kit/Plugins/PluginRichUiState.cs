using Flash.Core;

namespace Flash.Kit.Plugins;

/// <summary>A section heading in a plugin list result block.</summary>
/// <param name="StartRow">Zero-based block row index where this section begins.</param>
/// <param name="Count">Number of rows in this section.</param>
/// <param name="Title">Section heading label.</param>
public sealed record PluginRichSection(int StartRow, int Count, string Title);

/// <summary>One option in a plugin header filter dropdown.</summary>
/// <param name="Value">Opaque filter value sent back on search.</param>
/// <param name="Title">Display label.</param>
/// <param name="Selected">Whether this option is currently active.</param>
public sealed record PluginFilterOption(string Value, string Title, bool Selected);

/// <summary>One badge chip attached to a plugin result row.</summary>
/// <param name="Text">Badge text.</param>
/// <param name="Tone">Semantic tone index from core layout flags.</param>
/// <param name="Icon">Optional semantic token icon name.</param>
public sealed record PluginRowBadge(string Text, uint Tone, string Icon);

/// <summary>Custom empty-state view when a plugin block has zero rows.</summary>
/// <param name="Title">Primary heading.</param>
/// <param name="Description">Optional supporting text.</param>
/// <param name="Icon">Optional semantic token icon name.</param>
public sealed record PluginEmptyState(string Title, string Description, string Icon);

/// <summary>One display line in a sectioned plugin list (either a section header or a selectable row).</summary>
/// <param name="IsHeader">True for a non-selectable section header line.</param>
/// <param name="Row">Zero-based block row index when <paramref name="IsHeader"/> is false; -1 for headers.</param>
/// <param name="SectionIndex">Zero-based section index when <paramref name="IsHeader"/> is true; -1 for rows.</param>
/// <param name="HeaderTitle">Section heading text when <paramref name="IsHeader"/> is true.</param>
public readonly record struct PluginListItem(bool IsHeader, int Row, int SectionIndex, string HeaderTitle);

/// <summary>
/// Parsed M6 rich-UI layout metadata for the active plugin result block:
/// sections, header filter dropdown options, pagination cursor, custom empty state,
/// per-row badges, and per-row semantic icons.
/// </summary>
public sealed class PluginRichUiState
{
    /// <summary>Empty default state when no rich UI metadata is active.</summary>
    public static readonly PluginRichUiState Empty = new(
        new BlockLayoutInfo(BlockLayoutKind.List, 0, 0, 0, false),
        [],
        "",
        [],
        null,
        new Dictionary<int, IReadOnlyList<PluginRowBadge>>(),
        new Dictionary<int, string>(),
        "",
        PluginVisualsState.Empty);

    /// <summary>Block-level layout flags and grid/split settings.</summary>
    public BlockLayoutInfo Info { get; }

    /// <summary>Section headings for grouped plugin list rows.</summary>
    public IReadOnlyList<PluginRichSection> Sections { get; }

    /// <summary>Optional placeholder text for the header filter dropdown.</summary>
    public string FilterPlaceholder { get; }

    /// <summary>Options for the header filter dropdown.</summary>
    public IReadOnlyList<PluginFilterOption> FilterOptions { get; }

    /// <summary>Custom empty view when the block contains zero rows, or null.</summary>
    public PluginEmptyState? EmptyState { get; }

    /// <summary>Per-row badge chips keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, IReadOnlyList<PluginRowBadge>> BadgesByRow { get; }

    /// <summary>Per-row semantic icon names keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, string> IconsByRow { get; }

    /// <summary>Opaque pagination cursor for loading the next page, or empty.</summary>
    public string PaginationCursor { get; }

    /// <summary>Decoded API 1.14 composable visual primitives for this block.</summary>
    public PluginVisualsState Visuals { get; }

    /// <summary>Whether any rich plugin chrome is active for this block.</summary>
    public bool HasRichChrome =>
        Info.SplitView
        || Info.HasFilter
        || Info.HasMore
        || Info.HasEmptyView
        || Sections.Count > 0
        || !Visuals.IsEmpty;

    /// <summary>Whether the header filter dropdown should be displayed.</summary>
    public bool ShowsFilter => Info.HasFilter && FilterOptions.Count > 0;

    /// <summary>Whether the Load More pagination button should be displayed.</summary>
    public bool ShowsLoadMore => Info.HasMore && PaginationCursor.Length > 0;

    /// <summary>
    /// The filter option a dropdown shows: the one just chosen while its answer is on the way, else the one the
    /// block marks, else the first; -1 with no options. Without the chosen one the dropdown would go back to the
    /// option of the block it replaces until the plugin answers.
    /// </summary>
    public int ChosenFilterIndex(string? pending)
    {
        if (pending is not null)
        {
            for (var i = 0; i < FilterOptions.Count; i++)
            {
                if (FilterOptions[i].Value == pending)
                {
                    return i;
                }
            }
        }
        for (var i = 0; i < FilterOptions.Count; i++)
        {
            if (FilterOptions[i].Selected)
            {
                return i;
            }
        }
        return FilterOptions.Count > 0 ? 0 : -1;
    }

    private PluginRichUiState(
        BlockLayoutInfo info,
        IReadOnlyList<PluginRichSection> sections,
        string filterPlaceholder,
        IReadOnlyList<PluginFilterOption> filterOptions,
        PluginEmptyState? emptyState,
        IReadOnlyDictionary<int, IReadOnlyList<PluginRowBadge>> badgesByRow,
        IReadOnlyDictionary<int, string> iconsByRow,
        string paginationCursor,
        PluginVisualsState visuals)
    {
        Info = info;
        Sections = sections;
        FilterPlaceholder = filterPlaceholder;
        FilterOptions = filterOptions;
        EmptyState = emptyState;
        BadgesByRow = badgesByRow;
        IconsByRow = iconsByRow;
        PaginationCursor = paginationCursor;
        Visuals = visuals;
    }

    /// <summary>Parses a <see cref="PluginRichUiState"/> from a block's layout info and records.</summary>
    public static PluginRichUiState From(BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records)
    {
        ArgumentNullException.ThrowIfNull(info);
        ArgumentNullException.ThrowIfNull(records);

        var sections = new List<PluginRichSection>();
        var filterPlaceholder = "";
        var filterOptions = new List<PluginFilterOption>();
        PluginEmptyState? emptyState = null;
        var badges = new Dictionary<int, List<PluginRowBadge>>();
        var icons = new Dictionary<int, string>();
        var paginationCursor = "";

        foreach (var rec in records)
        {
            switch (rec.Kind)
            {
                case LayoutRecordKind.Section:
                    sections.Add(new PluginRichSection((int)rec.Row, (int)rec.Count, rec.Text));
                    break;
                case LayoutRecordKind.FilterOption:
                    // The core marks the chosen option in the row field; the flags carry a filter group's index,
                    // so reading them showed every answer's first option as chosen.
                    filterOptions.Add(new PluginFilterOption(rec.ImageRef, rec.Text, rec.Row != 0));
                    break;
                case LayoutRecordKind.FilterPlaceholder:
                    filterPlaceholder = rec.Text;
                    break;
                case LayoutRecordKind.EmptyState:
                    {
                        var nl = rec.Text.IndexOf('\n');
                        var title = nl < 0 ? rec.Text : rec.Text[..nl];
                        var desc = nl < 0 ? "" : rec.Text[(nl + 1)..];
                        emptyState = new PluginEmptyState(title, desc, rec.ImageRef);
                        break;
                    }
                case LayoutRecordKind.Badge:
                    {
                        var rowIdx = (int)rec.Row;
                        if (!badges.TryGetValue(rowIdx, out var list))
                        {
                            list = [];
                            badges[rowIdx] = list;
                        }
                        list.Add(new PluginRowBadge(rec.Text, rec.Flags, rec.ImageRef));
                        break;
                    }
                case LayoutRecordKind.RowIcon:
                    // The core sends the icon name in the image reference and leaves the text empty.
                    icons[(int)rec.Row] = rec.ImageRef;
                    break;
                case LayoutRecordKind.PaginationCursor:
                    paginationCursor = rec.Text;
                    break;
                default:
                    break;
            }
        }

        var readonlyBadges = new Dictionary<int, IReadOnlyList<PluginRowBadge>>(badges.Count);
        foreach (var (k, v) in badges)
        {
            readonlyBadges[k] = v;
        }

        return new PluginRichUiState(
            info,
            sections,
            filterPlaceholder,
            filterOptions,
            emptyState,
            readonlyBadges,
            icons,
            paginationCursor,
            PluginVisualsState.From(records));
    }

    /// <summary>
    /// Builds display lines (section headers + selectable row indices) for a plugin list block.
    /// Returns an empty list when no sections are declared.
    /// </summary>
    public IReadOnlyList<PluginListItem> BuildSectionItems(int rowCount)
    {
        if (Sections.Count == 0 || rowCount <= 0)
        {
            return [];
        }

        var items = new List<PluginListItem>(rowCount + Sections.Count);
        var covered = 0;
        for (var s = 0; s < Sections.Count; s++)
        {
            var sec = Sections[s];
            var start = Math.Clamp(sec.StartRow, 0, rowCount);
            if (start > covered)
            {
                for (var r = covered; r < start; r++)
                {
                    items.Add(new PluginListItem(false, r, -1, ""));
                }
                covered = start;
            }
            var end = Math.Clamp(start + Math.Max(sec.Count, 0), start, rowCount);
            if (end > start)
            {
                if (sec.Title.Length > 0)
                {
                    items.Add(new PluginListItem(true, -1, s, sec.Title));
                }
                for (var r = start; r < end; r++)
                {
                    items.Add(new PluginListItem(false, r, -1, ""));
                }
                covered = Math.Max(covered, end);
            }
        }

        for (var r = covered; r < rowCount; r++)
        {
            items.Add(new PluginListItem(false, r, -1, ""));
        }
        return items;
    }

    /// <summary>Returns the list index of block row <paramref name="row"/> inside <paramref name="items"/>, or -1.</summary>
    public static int ListIndexOf(IReadOnlyList<PluginListItem> items, int row)
    {
        for (var i = 0; i < items.Count; i++)
        {
            if (!items[i].IsHeader && items[i].Row == row)
            {
                return i;
            }
        }
        return -1;
    }

    /// <summary>Returns the block row at <paramref name="listIndex"/> inside <paramref name="items"/>, or -1.</summary>
    public static int RowAt(IReadOnlyList<PluginListItem> items, int listIndex) =>
        listIndex >= 0 && listIndex < items.Count && !items[listIndex].IsHeader ? items[listIndex].Row : -1;
}

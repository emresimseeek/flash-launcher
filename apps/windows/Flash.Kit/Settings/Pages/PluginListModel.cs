using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Settings.Pages;

/// <summary>How a plugin row's status reads at a glance.</summary>
public enum PluginRowTone
{
    /// <summary>Off, waiting or not for this machine: nothing to act on.</summary>
    Muted,

    /// <summary>Running or ready to run.</summary>
    Ready,

    /// <summary>The user has to act: review, set up, restart or replace it.</summary>
    Attention,
}

/// <summary>One row of the installed-plugin list, read once per reload so a keystroke only compares text.</summary>
/// <param name="Id">The plugin id; empty while the core is still loading it.</param>
/// <param name="Title">The name, else the id, else the folder.</param>
/// <param name="Status">The core's words for its state, else the state's label.</param>
/// <param name="Tone">How the status reads.</param>
/// <param name="HasSwitch">Whether the row offers an enable switch.</param>
/// <param name="IsOn">The switch's state.</param>
/// <param name="IconPath">The plugin's PNG icon, or empty.</param>
public sealed record PluginRow(string Id, string Title, string Status, PluginRowTone Tone, bool HasSwitch, bool IsOn, string IconPath)
{
    internal string TitleKey { get; init; } = "";

    internal string OtherKey { get; init; } = "";
}

/// <summary>
/// The installed-plugin list as the Plugins page shows it: the rows, the search over them and the
/// selection's place among the rows shown. Pure, so the ranking and the empty states are tested without a
/// window, and a keystroke never reaches the core.
/// </summary>
public sealed class PluginListModel
{
    /// <summary>The line when nothing is installed and installing needs Developer Mode.</summary>
    public const string NoneText = "No plugins installed yet. Turn on Developer Mode in Advanced settings to install a plugin folder.";

    /// <summary>The line when nothing is installed and the install buttons are shown.</summary>
    public const string NoneDeveloperText = "No plugins installed yet.";

    /// <summary>The detail pane's line when no plugin is selected.</summary>
    public const string SelectText = "Select a plugin to configure it.";

    // A title match outranks a match anywhere else, a start outranks a middle.
    private const int RankTitleStart = 0;
    private const int RankWordStart = 1;
    private const int RankTitle = 2;
    private const int RankOther = 3;
    private const int Ranks = 4;
    private const int NoMatch = -1;

    private static readonly char[] _wordBreaks = [' ', '-', '_', '.', '/'];

    private readonly List<int> _visible = [];
    private int[] _ranks = [];

    /// <summary>Every installed plugin in core order.</summary>
    public IReadOnlyList<PluginRow> Rows { get; private set; } = [];

    /// <summary>Indexes into <see cref="Rows"/> of the rows the search keeps, best match first.</summary>
    public IReadOnlyList<int> Visible => _visible;

    /// <summary>The trimmed search text.</summary>
    public string Query { get; private set; } = "";

    /// <summary>Takes a new list from the core and searches it again with the same text.</summary>
    public void SetPlugins(IReadOnlyList<InstalledPlugin> plugins)
    {
        ArgumentNullException.ThrowIfNull(plugins);
        var rows = new PluginRow[plugins.Count];
        for (var i = 0; i < rows.Length; i++)
        {
            rows[i] = RowOf(plugins[i]);
        }
        Rows = rows;
        if (_ranks.Length < rows.Length)
        {
            _ranks = new int[rows.Length];
        }
        Refilter();
    }

    /// <summary>Searches with <paramref name="query"/>; false when the rows shown stay the same.</summary>
    public bool SetQuery(string? query)
    {
        var trimmed = query?.Trim() ?? "";
        if (string.Equals(trimmed, Query, StringComparison.Ordinal))
        {
            return false;
        }
        Query = trimmed;
        var before = _visible.ToArray();
        Refilter();
        return !before.AsSpan().SequenceEqual(System.Runtime.InteropServices.CollectionsMarshal.AsSpan(_visible));
    }

    /// <summary>The position among the shown rows of the plugin <paramref name="id"/>, or -1.</summary>
    public int ShownIndexOf(string? id)
    {
        if (string.IsNullOrEmpty(id))
        {
            return -1;
        }
        for (var i = 0; i < _visible.Count; i++)
        {
            if (string.Equals(Rows[_visible[i]].Id, id, StringComparison.Ordinal))
            {
                return i;
            }
        }
        return -1;
    }

    /// <summary>The list's empty state, or null when it shows rows.</summary>
    public string? EmptyText(bool isDeveloperMode) =>
        Rows.Count == 0 ? (isDeveloperMode ? NoneDeveloperText : NoneText)
        : _visible.Count == 0 ? $"No plugins match “{Query}”."
        : null;

    /// <summary>The row of one installed plugin.</summary>
    public static PluginRow RowOf(InstalledPlugin plugin)
    {
        ArgumentNullException.ThrowIfNull(plugin);
        var title = plugin.Name.Length > 0 ? plugin.Name : plugin.Id.Length > 0 ? plugin.Id : plugin.Folder;
        var status = plugin.Detail.Length > 0 ? plugin.Detail : PluginsPageModel.StateLabel(plugin.State);
        // A duplicate or another OS's plugin cannot run here whatever the switch says.
        var hasSwitch = plugin.Id.Length > 0 && plugin.State is not (PluginState.Duplicate or PluginState.OtherOs);
        return new PluginRow(plugin.Id, title, status, ToneOf(plugin.State), hasSwitch,
            plugin.State is not (PluginState.Off or PluginState.Crashed), plugin.IconPath)
        {
            TitleKey = Fold(title),
            OtherKey = Fold(string.Join('\n', plugin.Id, plugin.Keyword, plugin.Author, plugin.Description)),
        };
    }

    /// <summary>The tone of a state.</summary>
    public static PluginRowTone ToneOf(PluginState state) => state switch
    {
        PluginState.Ready => PluginRowTone.Ready,
        PluginState.Crashed or PluginState.Changed or PluginState.NeedsSetup or PluginState.Invalid
            or PluginState.NoNode or PluginState.OldNode or PluginState.NeedsNewerFlash or PluginState.NoBox
            or PluginState.Revoked or PluginState.StartFailed => PluginRowTone.Attention,
        _ => PluginRowTone.Muted,
    };

    /// <summary>The status mark a tone draws, from the row icon table; none for a muted row.</summary>
    public static RowIcon? IconOf(PluginRowTone tone) => tone switch
    {
        PluginRowTone.Ready => new RowIcon(RowIcons.ByName["success"], MetricTone.Success),
        PluginRowTone.Attention => new RowIcon(RowIcons.ByName["warning"], MetricTone.Danger),
        _ => null,
    };

    private void Refilter()
    {
        _visible.Clear();
        if (Query.Length == 0)
        {
            for (var i = 0; i < Rows.Count; i++)
            {
                _visible.Add(i);
            }
            return;
        }
        var folded = Fold(Query);
        var terms = folded.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i < Rows.Count; i++)
        {
            _ranks[i] = RankOf(Rows[i], folded, terms);
        }
        // One pass per rank keeps core order inside a rank without a sort.
        for (var rank = 0; rank < Ranks; rank++)
        {
            for (var i = 0; i < Rows.Count; i++)
            {
                if (_ranks[i] == rank)
                {
                    _visible.Add(i);
                }
            }
        }
    }

    // Every word of the query must appear somewhere; the whole query against the title sets the rank.
    private static int RankOf(PluginRow row, string query, string[] terms)
    {
        foreach (var term in terms)
        {
            if (!row.TitleKey.Contains(term, StringComparison.Ordinal) && !row.OtherKey.Contains(term, StringComparison.Ordinal))
            {
                return NoMatch;
            }
        }
        var title = row.TitleKey;
        var at = title.IndexOf(query, StringComparison.Ordinal);
        if (at < 0)
        {
            return RankOther;
        }
        if (at == 0)
        {
            return RankTitleStart;
        }
        // The first place can sit inside a word ("photo tools" for "to") while a later one starts a word.
        for (; at > 0; at = title.IndexOf(query, at + 1, StringComparison.Ordinal))
        {
            if (Array.IndexOf(_wordBreaks, title[at - 1]) >= 0)
            {
                return RankWordStart;
            }
        }
        return RankTitle;
    }

    // Invariant, so a Turkish locale still matches "I" with "i" as the user typed it; runs of spaces fold
    // to one so the whole-query match sees the words the terms see.
    private static string Fold(string text) => string.Join(' ', text.ToLowerInvariant().Split(' ', StringSplitOptions.RemoveEmptyEntries));
}

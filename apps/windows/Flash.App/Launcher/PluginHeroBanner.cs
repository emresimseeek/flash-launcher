using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;

namespace Flash.App.Launcher;

/// <summary>
/// The hero banner over a plugin list or agenda, drawn again on every render; <see cref="HeroValueWatch"/>
/// decides when a changed value is announced.
/// </summary>
internal sealed class PluginHeroBanner
{
    private readonly HeroView _view = new();
    private HeroValueWatch? _watch;
    private bool _shown;

    /// <summary>The banner's element, placed by the list or the agenda above their rows.</summary>
    public UIElement Root => _view.Card;

    /// <summary>Connects the pacing of live value announcements.</summary>
    public void AttachAnnouncer(MetricAnnouncer announcer) => _watch = new HeroValueWatch(announcer);

    /// <summary>Binds the session's hero row; false, with the banner cleared, when the block has none.</summary>
    public bool Show(SearchSession session, Action<int> onPick)
    {
        var row = session.PluginHeroRow;
        if (session.Block is not { } block || row < 0 || row >= block.Count)
        {
            Clear();
            return false;
        }
        var record = block.Record(row);
        var metric = PluginMetrics.From(session.LayoutRecords, block.Count).GetValueOrDefault(row);
        _watch?.Show(session.PluginId, row, record.Title, metric, session.LiveRefresh);
        _shown = true;
        _view.Bind(
            new HeroBinding(
                new GridCell(row, record.Title, record.Subtitle, ""),
                metric,
                HeroView.SymbolOf(record),
                RowIcons.ForHero(session.RichUi, row, metric),
                session.Selection == row),
            onPick);
        return true;
    }

    /// <summary>Drops the hero shown, and any value still queued for it.</summary>
    public void Clear()
    {
        _watch?.Clear();
        if (_shown)
        {
            _shown = false;
            _view.Unbind();
        }
    }
}

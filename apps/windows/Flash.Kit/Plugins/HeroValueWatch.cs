namespace Flash.Kit.Plugins;

/// <summary>
/// The value a list or agenda hero banner shows, between renders. The banner is drawn again on every render,
/// so this keeps the value shown last and offers a changed one to the announcer only when a live refresh
/// of the same hero changed it; a new query or another hero starts quiet.
/// </summary>
public sealed class HeroValueWatch(MetricAnnouncer announcer)
{
    private string _plugin = "";
    private int _row = -1;
    private string? _value;

    /// <summary>The announcer the banner shares with the dashboard.</summary>
    public MetricAnnouncer Announcer => announcer;

    /// <summary>Takes over the hero shown now and announces its value when a live refresh changed it.</summary>
    public void Show(string plugin, int row, string title, PluginMetric? metric, bool live)
    {
        var same = row == _row && string.Equals(plugin, _plugin, StringComparison.Ordinal);
        if (!same)
        {
            announcer.Reset();
        }
        else if (live && metric is not null && _value is not null && !string.Equals(_value, metric.Value, StringComparison.Ordinal))
        {
            announcer.Offer(PluginMetrics.AutomationName(title, metric));
        }
        _plugin = plugin;
        _row = row;
        _value = metric?.Value;
    }

    /// <summary>
    /// The banner went away (another view, or the panel hid): a value still queued for it is dropped. With no
    /// hero shown it leaves the announcer alone, as the dashboard may be using it.
    /// </summary>
    public void Clear()
    {
        if (_row < 0)
        {
            return;
        }
        _plugin = "";
        _row = -1;
        _value = null;
        announcer.Reset();
    }
}

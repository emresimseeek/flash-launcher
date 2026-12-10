using Flash.Core;

namespace Flash.Kit.Plugins;

/// <summary>The semantic tone of a metric, in the core's order (the same tones as a row badge).</summary>
public enum MetricTone
{
    /// <summary>Tone 0, and any value the core may add later.</summary>
    Neutral,
    /// <summary>Tone 1.</summary>
    Accent,
    /// <summary>Tone 2.</summary>
    Success,
    /// <summary>Tone 3.</summary>
    Warning,
    /// <summary>Tone 4.</summary>
    Danger,
    /// <summary>Tone 5.</summary>
    Purple,
    /// <summary>Tone 6.</summary>
    Orange,
}

/// <summary>One row's KPI as the core sent it for a dashboard card or a hero.</summary>
/// <param name="Value">The formatted value, shown large.</param>
/// <param name="Tone">The tone of the value, its bar and its line.</param>
/// <param name="ProgressPermille">The bar's fill in 0..1000, or null for no bar.</param>
/// <param name="Sparkline">The line's points in 0..1000, oldest first; empty for no line.</param>
public sealed record PluginMetric(string Value, MetricTone Tone, int? ProgressPermille, IReadOnlyList<int> Sparkline);

/// <summary>Reads the core's metric and sparkline records into one <see cref="PluginMetric"/> per row.</summary>
public static class PluginMetrics
{
    /// <summary>The top of the core's progress and sparkline scale.</summary>
    public const int Scale = 1000;

    /// <summary>The most points the core sends for one sparkline.</summary>
    public const int MaxSparklinePoints = 32;

    /// <summary>The metrics by block row; rows outside the block and sparklines without a metric are dropped.</summary>
    public static IReadOnlyDictionary<int, PluginMetric> From(IReadOnlyList<LayoutRecord> records, int rowCount)
    {
        var metrics = new Dictionary<int, PluginMetric>();
        var lines = new Dictionary<int, IReadOnlyList<int>>();
        foreach (var record in records)
        {
            if (record.Row >= (uint)Math.Max(rowCount, 0))
            {
                continue;
            }
            var row = (int)record.Row;
            if (record.Kind == LayoutRecordKind.Metric)
            {
                var progress = record.ProgressPermille is { } p ? (int)p : (int?)null;
                _ = metrics.TryAdd(row, new PluginMetric(record.Text, ToneOf(record.Flags), progress, []));
            }
            else if (record.Kind == LayoutRecordKind.Sparkline)
            {
                _ = lines.TryAdd(row, SparklineOf(record));
            }
        }
        foreach (var (row, line) in lines)
        {
            if (metrics.TryGetValue(row, out var metric))
            {
                metrics[row] = metric with { Sparkline = line };
            }
        }
        return metrics;
    }

    /// <summary>The name a screen reader gives a card or the hero: its label, then its value.</summary>
    public static string AutomationName(string title, PluginMetric? metric) =>
        metric is null || metric.Value.Length == 0 ? title : $"{title}, {metric.Value}";

    /// <summary>
    /// What a live refresh announces, or null when no value changed: the selected row's change first, as
    /// that is what the user is on, then the hero's, then the first changed row's.
    /// </summary>
    public static string? ChangedAnnouncement(
        IReadOnlyDictionary<int, PluginMetric> before,
        IReadOnlyDictionary<int, PluginMetric> after,
        Func<int, string> titleOf,
        int selection,
        int heroRow)
    {
        bool Changed(int row) => after.TryGetValue(row, out var now)
            && (!before.TryGetValue(row, out var was) || !string.Equals(was.Value, now.Value, StringComparison.Ordinal));

        var row = Changed(selection) ? selection
            : Changed(heroRow) ? heroRow
            : after.Keys.Where(Changed).DefaultIfEmpty(-1).Min();
        return row < 0 ? null : AutomationName(titleOf(row), after[row]);
    }

    /// <summary>The tone the core's flags name; a value it may add later reads as neutral.</summary>
    public static MetricTone ToneOf(uint flags) =>
        flags <= (uint)MetricTone.Orange ? (MetricTone)flags : MetricTone.Neutral;

    // The core sends exactly Count points in 0..1000; anything else is drawn as no line rather than a
    // misleading shape. The parse itself is the record's own.
    private static IReadOnlyList<int> SparklineOf(LayoutRecord record)
    {
        if (record.Count is 0 or > MaxSparklinePoints)
        {
            return [];
        }
        var points = record.SparklineValues;
        if (points.Count != record.Count || record.Text.Split(',').Length != points.Count || points.Any(p => p > Scale))
        {
            return [];
        }
        return [.. points.Select(p => (int)p)];
    }
}

/// <summary>Where a sparkline's points fall in its box.</summary>
public static class SparklinePoints
{
    /// <summary>
    /// The points spread evenly across <paramref name="width"/>, 0 at the bottom and the scale's top at the
    /// top of <paramref name="height"/>; a single point is a flat line across the box.
    /// </summary>
    public static IReadOnlyList<(double X, double Y)> Layout(IReadOnlyList<int> values, double width, double height)
    {
        if (values.Count == 0 || width <= 0 || height <= 0)
        {
            return [];
        }
        double YOf(int value) => height - (height * Math.Clamp(value, 0, PluginMetrics.Scale) / PluginMetrics.Scale);
        if (values.Count == 1)
        {
            return [(0, YOf(values[0])), (width, YOf(values[0]))];
        }
        var step = width / (values.Count - 1);
        return [.. values.Select((v, i) => (i * step, YOf(v)))];
    }
}

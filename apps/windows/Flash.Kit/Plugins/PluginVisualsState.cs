using Flash.Core;

namespace Flash.Kit.Plugins;

/// <summary>Radial gauge visual primitive decoded from <see cref="LayoutRecordKind.Gauge"/>.</summary>
public sealed record PluginGauge(
    string Display,
    string Label,
    ushort Permille,
    ushort AngleDecideg,
    uint Tone,
    bool IsSpeedMbps);

/// <summary>Capsule range bar decoded from <see cref="LayoutRecordKind.RangeBar"/>.</summary>
public sealed record PluginRangeBar(
    ushort StartPermille,
    ushort EndPermille,
    string LowLabel,
    string HighLabel,
    uint Tone);

/// <summary>360-degree directional compass decoded from <see cref="LayoutRecordKind.Compass"/>.</summary>
public sealed record PluginCompass(ushort Degrees, string Label, string Sublabel, uint Tone);

/// <summary>Semicircular progress arc decoded from <see cref="LayoutRecordKind.ArcGauge"/>.</summary>
public sealed record PluginArcGauge(ushort Permille, string Label, uint Tone);

/// <summary>One item of a horizontal strip decoded from <see cref="LayoutRecordKind.Strip"/>.</summary>
public sealed record PluginStripItem(string Label, string Value, string Icon, uint Tone);

/// <summary>WCAG 2.1 contrast preview decoded from <see cref="LayoutRecordKind.Contrast"/>.</summary>
public sealed record PluginContrast(
    string ForegroundHex,
    string BackgroundHex,
    string Sample,
    uint RatioX100,
    uint PassFlags)
{
    /// <summary>True when contrast passes WCAG AA normal text (>= 4.5:1).</summary>
    public bool PassesAANormal => (PassFlags & 1) != 0;

    /// <summary>True when contrast passes WCAG AA large text (>= 3.0:1).</summary>
    public bool PassesAALarge => (PassFlags & 2) != 0;

    /// <summary>True when contrast passes WCAG AAA normal text (>= 7.0:1).</summary>
    public bool PassesAAANormal => (PassFlags & 4) != 0;

    /// <summary>Formatted ratio string such as <c>"21.00:1"</c>.</summary>
    public string FormattedRatio => $"{RatioX100 / 100}.{(RatioX100 % 100):D2}:1";
}

/// <summary>Image or sanitized inline SVG preview decoded from <see cref="LayoutRecordKind.ImagePreview"/>.</summary>
public sealed record PluginImagePreview(string Src, bool Checkerboard, string Caption);

/// <summary>Explicit Bento dashboard placement decoded from <see cref="LayoutRecordKind.Placement"/>.</summary>
public readonly record struct PluginPlacement(byte X, byte Y, byte W, byte H);

/// <summary>Block-level semantic backdrop token decoded from <see cref="LayoutRecordKind.Backdrop"/>.</summary>
public sealed record PluginBackdrop(uint TokenId, string Name);

/// <summary>Block-level live progress bar decoded from <see cref="LayoutRecordKind.Progress"/>.</summary>
public sealed record PluginProgress(ushort Permille, string Label, uint Tone);

/// <summary>Horizontal timeline decoded from <see cref="LayoutRecordKind.Timeline"/>.</summary>
public sealed record PluginTimeline(string StartLabel, string EndLabel, ushort Permille, uint Tone);

/// <summary>Host-ticked live countdown decoded from <see cref="LayoutRecordKind.Countdown"/>.</summary>
public sealed record PluginCountdown(long TargetEpochMs, uint TotalSecs, string Label, uint Tone)
{
    /// <summary>The latest target the decoder keeps: the last millisecond a calendar date can name.</summary>
    public static readonly long MaxTargetEpochMs = DateTimeOffset.MaxValue.ToUnixTimeMilliseconds();

    /// <summary>The target a plugin sent, held to 0..<see cref="MaxTargetEpochMs"/>.</summary>
    // A plugin can send any 64-bit number; out of that range the arithmetic below would wrap.
    public static long ClampTarget(long targetEpochMs) => Math.Clamp(targetEpochMs, 0L, MaxTargetEpochMs);

    /// <summary>
    /// The milliseconds left at <paramref name="nowEpochMs"/>, never negative. It saturates instead of
    /// wrapping, so a record built with an extreme target still reads as far off or as passed.
    /// </summary>
    public long RemainingMs(long nowEpochMs) =>
        TargetEpochMs <= nowEpochMs ? 0L : (long)Int128.Min((Int128)TargetEpochMs - nowEpochMs, long.MaxValue - 999L);

    /// <summary>Formats remaining time from <paramref name="nowEpochMs"/> without spending plugin update budget.</summary>
    public string FormattedRemaining(long nowEpochMs) => Format(RemainingMs(nowEpochMs));

    /// <summary>What the countdown shows at <paramref name="nowEpochMs"/>; the host ticks it, not the plugin.</summary>
    public CountdownTick Tick(long nowEpochMs)
    {
        // The text and the finished state come from one reading, so DONE never shows beside time left.
        var remainingMs = RemainingMs(nowEpochMs);
        double? ratio = null;
        if (TotalSecs > 0)
        {
            var totalMs = TotalSecs * 1000.0;
            ratio = Math.Clamp((totalMs - remainingMs) / totalMs, 0.0, 1.0);
        }
        return new CountdownTick(Format(remainingMs), remainingMs == 0, ratio);
    }

    // Whole seconds, rounded up, so the last second reads 00:01 until the target and 00:00 only at it.
    private static string Format(long remainingMs)
    {
        var remSecs = (remainingMs + 999L) / 1000L;
        var hours = remSecs / 3600L;
        var mins = (remSecs % 3600L) / 60L;
        var secs = remSecs % 60L;
        return hours > 0 ? $"{hours}:{mins:D2}:{secs:D2}" : $"{mins:D2}:{secs:D2}";
    }
}

/// <summary>One tick of a countdown.</summary>
/// <param name="Remaining">The time left, as <see cref="PluginCountdown.FormattedRemaining"/> writes it.</param>
/// <param name="Finished">Whether the target time has passed.</param>
/// <param name="ElapsedRatio">The share of the total time gone, 0..1, or null when the plugin sent no total.</param>
public readonly record struct CountdownTick(string Remaining, bool Finished, double? ElapsedRatio);

/// <summary>Document / PDF page preview decoded from <see cref="LayoutRecordKind.DocumentPage"/>.</summary>
public sealed record PluginDocumentPage(string Path, uint Page, uint TotalPages, string Caption);

/// <summary>Tree inspector row hierarchy decoded from <see cref="LayoutRecordKind.RowHierarchy"/>.</summary>
public readonly record struct PluginRowHierarchy(byte Indent, uint Disclosure);

/// <summary>Parsed API 1.14 composable visual primitives for a plugin result block.</summary>
public sealed class PluginVisualsState
{
    /// <summary>Empty visuals state.</summary>
    public static readonly PluginVisualsState Empty = From([]);

    /// <summary>Gauges keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginGauge> GaugesByRow { get; }
    /// <summary>Range bars keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginRangeBar> RangesByRow { get; }
    /// <summary>Compasses keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginCompass> CompassesByRow { get; }
    /// <summary>Arc gauges keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginArcGauge> ArcsByRow { get; }
    /// <summary>Horizontal strips keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, IReadOnlyList<PluginStripItem>> StripsByRow { get; }
    /// <summary>WCAG contrast previews keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginContrast> ContrastsByRow { get; }
    /// <summary>Image/SVG previews keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginImagePreview> ImagesByRow { get; }
    /// <summary>Explicit Bento placements keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginPlacement> PlacementsByRow { get; }
    /// <summary>Optional block-level semantic backdrop token.</summary>
    public PluginBackdrop? Backdrop { get; }
    /// <summary>Optional block-level live progress bar.</summary>
    public PluginProgress? Progress { get; }
    /// <summary>Timelines keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginTimeline> TimelinesByRow { get; }
    /// <summary>Host-ticked countdowns keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginCountdown> CountdownsByRow { get; }
    /// <summary>Document page previews keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginDocumentPage> DocumentPagesByRow { get; }
    /// <summary>Tree hierarchy metadata keyed by zero-based row index.</summary>
    public IReadOnlyDictionary<int, PluginRowHierarchy> HierarchyByRow { get; }

    /// <summary>True when no visual primitive records are present.</summary>
    public bool IsEmpty =>
        GaugesByRow.Count == 0
        && RangesByRow.Count == 0
        && CompassesByRow.Count == 0
        && ArcsByRow.Count == 0
        && StripsByRow.Count == 0
        && ContrastsByRow.Count == 0
        && ImagesByRow.Count == 0
        && PlacementsByRow.Count == 0
        && Backdrop is null
        && Progress is null
        && TimelinesByRow.Count == 0
        && CountdownsByRow.Count == 0
        && DocumentPagesByRow.Count == 0
        && HierarchyByRow.Count == 0;

    private PluginVisualsState(
        IReadOnlyDictionary<int, PluginGauge> gauges,
        IReadOnlyDictionary<int, PluginRangeBar> ranges,
        IReadOnlyDictionary<int, PluginCompass> compasses,
        IReadOnlyDictionary<int, PluginArcGauge> arcs,
        IReadOnlyDictionary<int, IReadOnlyList<PluginStripItem>> strips,
        IReadOnlyDictionary<int, PluginContrast> contrasts,
        IReadOnlyDictionary<int, PluginImagePreview> images,
        IReadOnlyDictionary<int, PluginPlacement> placements,
        PluginBackdrop? backdrop,
        PluginProgress? progress,
        IReadOnlyDictionary<int, PluginTimeline> timelines,
        IReadOnlyDictionary<int, PluginCountdown> countdowns,
        IReadOnlyDictionary<int, PluginDocumentPage> documentPages,
        IReadOnlyDictionary<int, PluginRowHierarchy> hierarchy)
    {
        GaugesByRow = gauges;
        RangesByRow = ranges;
        CompassesByRow = compasses;
        ArcsByRow = arcs;
        StripsByRow = strips;
        ContrastsByRow = contrasts;
        ImagesByRow = images;
        PlacementsByRow = placements;
        Backdrop = backdrop;
        Progress = progress;
        TimelinesByRow = timelines;
        CountdownsByRow = countdowns;
        DocumentPagesByRow = documentPages;
        HierarchyByRow = hierarchy;
    }

    /// <summary>Decodes API 1.14 visual records from a block's layout record list.</summary>
    public static PluginVisualsState From(IReadOnlyList<LayoutRecord> records)
    {
        var gauges = new Dictionary<int, PluginGauge>();
        var ranges = new Dictionary<int, PluginRangeBar>();
        var compasses = new Dictionary<int, PluginCompass>();
        var arcs = new Dictionary<int, PluginArcGauge>();
        var strips = new Dictionary<int, List<PluginStripItem>>();
        var contrasts = new Dictionary<int, PluginContrast>();
        var images = new Dictionary<int, PluginImagePreview>();
        var placements = new Dictionary<int, PluginPlacement>();
        PluginBackdrop? backdrop = null;
        PluginProgress? progress = null;
        var timelines = new Dictionary<int, PluginTimeline>();
        var countdowns = new Dictionary<int, PluginCountdown>();
        var docPages = new Dictionary<int, PluginDocumentPage>();
        var hierarchy = new Dictionary<int, PluginRowHierarchy>();

        foreach (var rec in records)
        {
            var row = (int)rec.Row;
            switch (rec.Kind)
            {
                case LayoutRecordKind.Gauge:
                    gauges[row] = new PluginGauge(
                        rec.Text,
                        rec.ImageRef,
                        (ushort)Math.Min(rec.Count & 0xFFFF, 1000u),
                        (ushort)Math.Min((rec.Count >> 16) & 0xFFFF, 3600u),
                        rec.Flags & 0xFF,
                        ((rec.Flags >> 8) & 0xFF) == 1);
                    break;
                case LayoutRecordKind.RangeBar:
                    ranges[row] = new PluginRangeBar(
                        (ushort)Math.Min((rec.Count >> 16) & 0xFFFF, 1000u),
                        (ushort)Math.Min(rec.Count & 0xFFFF, 1000u),
                        rec.Text,
                        rec.ImageRef,
                        rec.Flags);
                    break;
                case LayoutRecordKind.Compass:
                    compasses[row] = new PluginCompass((ushort)(rec.Count % 360), rec.Text, rec.ImageRef, rec.Flags);
                    break;
                case LayoutRecordKind.ArcGauge:
                    arcs[row] = new PluginArcGauge((ushort)Math.Min(rec.Count, 1000u), rec.Text, rec.Flags);
                    break;
                case LayoutRecordKind.Strip:
                    {
                        var tab = rec.Text.IndexOf('\t');
                        var lbl = tab < 0 ? rec.Text : rec.Text[..tab];
                        var val = tab < 0 ? "" : rec.Text[(tab + 1)..];
                        if (!strips.TryGetValue(row, out var list))
                        {
                            list = [];
                            strips[row] = list;
                        }
                        list.Add(new PluginStripItem(lbl, val, rec.ImageRef, rec.Flags));
                        break;
                    }
                case LayoutRecordKind.Contrast:
                    {
                        var tab = rec.Text.IndexOf('\t');
                        var fg = tab < 0 ? "#FFFFFF" : rec.Text[..tab];
                        var bg = tab < 0 ? "#000000" : rec.Text[(tab + 1)..];
                        contrasts[row] = new PluginContrast(
                            fg, bg, string.IsNullOrEmpty(rec.ImageRef) ? "Aa" : rec.ImageRef, rec.Count, rec.Flags);
                        break;
                    }
                case LayoutRecordKind.ImagePreview:
                    images[row] = new PluginImagePreview(rec.ImageRef, (rec.Flags & 1) != 0, rec.Text);
                    break;
                case LayoutRecordKind.Placement:
                    placements[row] = new PluginPlacement(
                        (byte)((rec.Flags >> 8) & 0xFF),
                        (byte)(rec.Flags & 0xFF),
                        (byte)((rec.Count >> 8) & 0xFF),
                        (byte)(rec.Count & 0xFF));
                    break;
                case LayoutRecordKind.Backdrop:
                    backdrop = new PluginBackdrop(rec.Flags, rec.Text);
                    break;
                case LayoutRecordKind.Progress:
                    progress = new PluginProgress((ushort)Math.Min(rec.Count, 1000u), rec.Text, rec.Flags);
                    break;
                case LayoutRecordKind.Timeline:
                    timelines[row] = new PluginTimeline(rec.Text, rec.ImageRef, (ushort)Math.Min(rec.Count, 1000u), rec.Flags);
                    break;
                case LayoutRecordKind.Countdown:
                    _ = long.TryParse(rec.Text, System.Globalization.CultureInfo.InvariantCulture, out var targetMs);
                    countdowns[row] = new PluginCountdown(PluginCountdown.ClampTarget(targetMs), rec.Count, rec.ImageRef, rec.Flags);
                    break;
                case LayoutRecordKind.DocumentPage:
                    docPages[row] = new PluginDocumentPage(rec.ImageRef, rec.Count, rec.Flags, rec.Text);
                    break;
                case LayoutRecordKind.RowHierarchy:
                    hierarchy[row] = new PluginRowHierarchy((byte)Math.Min(rec.Count, 8u), rec.Flags);
                    break;
                default:
                    break;
            }
        }

        var roStrips = new Dictionary<int, IReadOnlyList<PluginStripItem>>(strips.Count);
        foreach (var (k, v) in strips)
        {
            roStrips[k] = v;
        }

        return new PluginVisualsState(
            gauges, ranges, compasses, arcs, roStrips, contrasts, images, placements,
            backdrop, progress, timelines, countdowns, docPages, hierarchy);
    }
}

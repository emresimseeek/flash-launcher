using Flash.Core;

namespace Flash.Kit.Plugins;

/// <summary>A part of the speed-test surface that stands for one block row.</summary>
public enum SpeedTestPart
{
    /// <summary>The dial: the row carrying the speed gauge, the one Enter runs.</summary>
    Dial,
    /// <summary>The download reading.</summary>
    Download,
    /// <summary>The upload reading.</summary>
    Upload,
    /// <summary>The latency (ping) reading.</summary>
    Ping,
    /// <summary>The jitter reading.</summary>
    Jitter,
}

/// <summary>
/// Which block row each part of the speed-test surface shows, -1 for a part the block does not carry. The
/// rows are found by their titles, the only thing the host sees of a row's identity, as the Mac app does.
/// </summary>
public sealed record SpeedTestRows(int Dial, int Download, int Upload, int Ping, int Jitter)
{
    // A row's title starts with the word of the reading it carries ("Download: 94 Mbps").
    private static readonly (string Prefix, SpeedTestPart Part)[] _prefixes =
    [
        ("download", SpeedTestPart.Download),
        ("upload", SpeedTestPart.Upload),
        ("latency", SpeedTestPart.Ping),
        ("ping", SpeedTestPart.Ping),
        ("jitter", SpeedTestPart.Jitter),
    ];

    /// <summary>The row of <paramref name="part"/>, or -1.</summary>
    public int RowOf(SpeedTestPart part) => part switch
    {
        SpeedTestPart.Dial => Dial,
        SpeedTestPart.Download => Download,
        SpeedTestPart.Upload => Upload,
        SpeedTestPart.Ping => Ping,
        SpeedTestPart.Jitter => Jitter,
        _ => -1,
    };

    /// <summary>The part showing <paramref name="row"/>, or null for a row the surface does not show.</summary>
    public SpeedTestPart? PartOf(int row) =>
        row < 0 ? null
        : row == Dial ? SpeedTestPart.Dial
        : row == Download ? SpeedTestPart.Download
        : row == Upload ? SpeedTestPart.Upload
        : row == Ping ? SpeedTestPart.Ping
        : row == Jitter ? SpeedTestPart.Jitter
        : null;

    /// <summary>The reading a row's title names, or null for a title that names none.</summary>
    public static SpeedTestPart? PartOfTitle(string title)
    {
        var text = title.TrimStart();
        foreach (var (prefix, part) in _prefixes)
        {
            if (text.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                return part;
            }
        }
        return null;
    }

    /// <summary>
    /// The surface's rows for a block of <paramref name="rowCount"/> rows, or null when the block is not a
    /// speed test the surface can draw whole. It needs a dashboard whose lowest gauge on the speed scale
    /// (the dial) is inside the block, and every other row a reading of its own, named by its title and
    /// carrying a metric. Anything else keeps the plain dashboard, so no row is ever left undrawn.
    /// </summary>
    public static SpeedTestRows? Find(int rowCount, BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records, Func<int, string> titleOf)
    {
        if (info.Kind != BlockLayoutKind.Dashboard || rowCount <= 0)
        {
            return null;
        }
        var visuals = PluginVisualsState.From(records);
        var dial = visuals.GaugesByRow
            .Where(g => g.Key < rowCount && g.Value.IsSpeedMbps)
            .Select(g => g.Key)
            .DefaultIfEmpty(-1)
            .Min();
        if (dial < 0)
        {
            return null;
        }
        var metrics = PluginMetrics.From(records, rowCount);
        var rows = new Dictionary<SpeedTestPart, int> { [SpeedTestPart.Dial] = dial };
        for (var r = 0; r < rowCount; r++)
        {
            if (r == dial)
            {
                continue;
            }
            if (PartOfTitle(titleOf(r)) is not { } part || rows.ContainsKey(part) || !metrics.ContainsKey(r))
            {
                return null;
            }
            rows[part] = r;
        }
        int Row(SpeedTestPart part) => rows.GetValueOrDefault(part, -1);
        return new SpeedTestRows(dial, Row(SpeedTestPart.Download), Row(SpeedTestPart.Upload), Row(SpeedTestPart.Ping), Row(SpeedTestPart.Jitter));
    }

    /// <summary>
    /// The row a refreshed block selects when the user was on <paramref name="selection"/> of
    /// <paramref name="before"/>: the same part where the new block still has it, else the dial. A test
    /// moving from its live phase to its results changes which row is the dial, so a kept index would land
    /// on another reading.
    /// </summary>
    public static int CarrySelection(SpeedTestRows? before, int selection, SpeedTestRows after)
    {
        if (before is null)
        {
            return selection;
        }
        var part = before.PartOf(selection) ?? SpeedTestPart.Dial;
        var row = after.RowOf(part);
        return row >= 0 ? row : after.Dial;
    }
}

/// <summary>
/// One reading on the surface: its label, its number and unit apart, the row it opens (-1 for none), and
/// the tone the plugin paints it in (the part's own tone while the block lacks the reading).
/// </summary>
public readonly record struct SpeedStat(string Label, string Value, string Unit, int Row, MetricTone Tone = MetricTone.Neutral);

/// <summary>Everything the speed-test surface draws, read out of a block.</summary>
/// <param name="Download">The download reading.</param>
/// <param name="Upload">The upload reading.</param>
/// <param name="Ping">The latency reading.</param>
/// <param name="Jitter">The jitter reading.</param>
/// <param name="Readout">The dial's number, as the card of the reading it measures shows it.</param>
/// <param name="ReadoutUnit">The dial's unit.</param>
/// <param name="IsUpload">Whether the dial measures upload (the plugin paints it purple); else download.</param>
/// <param name="Tone">The dial's tone: that of the card of the reading it measures.</param>
/// <param name="Permille">How far the dial's lit arc reaches, 0..1000.</param>
/// <param name="NeedleDegrees">Where the needle points and the lit arc ends, in view degrees.</param>
/// <param name="Caption">The line under the dial: the phase while a test runs, else the gauge's label.</param>
/// <param name="Progress">The block's progress while a test runs, else null.</param>
public sealed record SpeedTestReading(
    SpeedStat Download,
    SpeedStat Upload,
    SpeedStat Ping,
    SpeedStat Jitter,
    string Readout,
    string ReadoutUnit,
    bool IsUpload,
    MetricTone Tone,
    ushort Permille,
    double NeedleDegrees,
    string Caption,
    PluginProgress? Progress)
{
    /// <summary>What a reading the block does not carry shows.</summary>
    public const string Missing = "—";

    /// <summary>The dial's tick labels in Mbps, at the speed scale's equal steps.</summary>
    /// <remarks>
    /// A copy of the core's <c>SPEED_MBPS_TICKS</c>, which places a reading between these ticks: neither the
    /// FFI nor the layout records carry the table, so a test reads the core's source to catch a drift.
    /// </remarks>
    public static readonly IReadOnlyList<string> TickLabels = ["0", "5", "10", "50", "100", "250", "500", "750", "1000"];

    /// <summary>Whether a test is running: the plugin sends a progress bar only then.</summary>
    public bool Running => Progress is not null;

    /// <summary>Reads the surface out of a block whose rows <paramref name="rows"/> found.</summary>
    public static SpeedTestReading Read(
        SpeedTestRows rows,
        PluginVisualsState visuals,
        IReadOnlyDictionary<int, PluginMetric> metrics,
        Func<int, string> titleOf,
        Func<int, string> subtitleOf)
    {
        SpeedStat Stat(int row, string fallback, MetricTone tone)
        {
            if (row < 0)
            {
                return new SpeedStat(fallback, Missing, "", -1, tone);
            }
            var title = VisualGeometry.TelemetryLabel(titleOf(row));
            var label = title.Length > 0 ? title : fallback;
            if (!metrics.TryGetValue(row, out var metric) || metric.Value.Length == 0)
            {
                return new SpeedStat(label, Missing, "", row, tone);
            }
            var (value, unit) = SplitUnit(metric.Value);
            return new SpeedStat(label, value, unit, row, metric.Tone);
        }

        var gauge = visuals.GaugesByRow[rows.Dial];
        var isUpload = PluginMetrics.ToneOf(gauge.Tone) == MetricTone.Purple;
        var download = Stat(rows.Download, "Download", MetricTone.Accent);
        var upload = Stat(rows.Upload, "Upload", MetricTone.Purple);
        var ping = Stat(rows.Ping, "Latency", MetricTone.Neutral);
        var jitter = Stat(rows.Jitter, "Jitter", MetricTone.Neutral);
        // While a test runs the plugin has no jitter row yet; it puts the figure under the latency instead.
        if (rows.Jitter < 0 && rows.Ping >= 0 && JitterOf(subtitleOf(rows.Ping)) is { } live)
        {
            var (value, unit) = SplitUnit(live);
            jitter = jitter with { Value = value, Unit = unit, Tone = ping.Tone };
        }
        // The dial repeats the card of the reading it measures, string for string and in its tone, so the
        // two never disagree; only while that card has no figure does the dial show the core's own format.
        var measured = isUpload ? upload : download;
        var hasFigure = measured.Value != Missing;
        var (readout, readoutUnit) = hasFigure ? (measured.Value, measured.Unit) : SplitUnit(gauge.Display);
        var progress = visuals.Progress;
        var caption = progress is { Label.Length: > 0 } ? progress.Label : gauge.Label;
        return new SpeedTestReading(
            download,
            upload,
            ping,
            jitter,
            readout.Length > 0 ? readout : "0",
            readoutUnit,
            isUpload,
            hasFigure ? measured.Tone : PluginMetrics.ToneOf(gauge.Tone),
            gauge.Permille,
            SpeedDial.Degrees(gauge.Permille),
            caption,
            progress);
    }

    /// <summary>
    /// A formatted value split into its number and unit at the last space (<c>"1.2 Gbps"</c> reads
    /// <c>1.2</c> and <c>Gbps</c>); a value with no unit after a number stays whole.
    /// </summary>
    public static (string Value, string Unit) SplitUnit(string text)
    {
        var trimmed = text.Trim();
        var space = trimmed.LastIndexOf(' ');
        if (space <= 0)
        {
            return (trimmed, "");
        }
        var head = trimmed[..space].TrimEnd();
        var tail = trimmed[(space + 1)..];
        // Only a number followed by a word is a value and a unit; "Measuring..." or "Run Again" stay whole.
        return head.Length > 0 && char.IsAsciiDigit(head[^1]) && !tail.Any(char.IsAsciiDigit)
            ? (head, tail)
            : (trimmed, "");
    }

    /// <summary>
    /// The jitter figure a latency row's subtitle carries (<c>"Jitter 3 ms"</c> or <c>"Jitter: 3 ms"</c>), or null.
    /// </summary>
    public static string? JitterOf(string subtitle)
    {
        const string Prefix = "jitter";
        var text = subtitle.Trim();
        if (!text.StartsWith(Prefix, StringComparison.OrdinalIgnoreCase))
        {
            return null;
        }
        var rest = text[Prefix.Length..];
        var figure = rest.TrimStart().TrimStart(':').Trim();
        // "Jitters" or "jitter3" is another word, not the label.
        return figure.Length > 0 && rest.Length > 0 && (rest[0] == ':' || char.IsWhiteSpace(rest[0])) ? figure : null;
    }

    /// <summary>Where tick <paramref name="index"/> sits on the dial, in view degrees.</summary>
    public static double TickDegrees(int index) =>
        VisualGeometry.GaugeStartDegrees + (index * VisualGeometry.GaugeSweepDegrees / (TickLabels.Count - 1));

    /// <summary>Whether the lit arc has reached tick <paramref name="index"/>.</summary>
    public static bool TickReached(int index, ushort permille) =>
        (long)permille * (TickLabels.Count - 1) >= (long)index * PluginMetrics.Scale;

    /// <summary>The screen reader name of a reading: its label, then its value.</summary>
    public static string StatName(SpeedStat stat) =>
        stat.Unit.Length == 0 ? $"{stat.Label}, {stat.Value}" : $"{stat.Label}, {stat.Value} {stat.Unit}";

    /// <summary>The screen reader name of the dial: its caption, then its readout.</summary>
    public string DialName()
    {
        var value = ReadoutUnit.Length == 0 ? Readout : $"{Readout} {ReadoutUnit}";
        return Caption.Length == 0 ? value : $"{Caption}, {value}";
    }

    /// <summary>The finished test read as one line: each reading the block carries, in the surface's order.</summary>
    public string Summary() => string.Join(", ", new[] { Download, Upload, Ping, Jitter }
        .Where(s => s.Value != Missing)
        .Select(s => s.Unit.Length == 0 ? $"{s.Label} {s.Value}" : $"{s.Label} {s.Value} {s.Unit}"));

    /// <summary>
    /// What showing <paramref name="now"/> after <paramref name="before"/> announces, or null: a new phase
    /// while a test runs, entering a running test included (<paramref name="before"/> null), and every
    /// reading once a test the user watched ends. Only a <paramref name="live"/> refresh of the same query
    /// ends a test: a typed filter or a fresh query shows readings that are already known, even when they
    /// come back without the progress of a test still running.
    /// </summary>
    public static string? Announcement(SpeedTestReading? before, SpeedTestReading now, bool live)
    {
        if (now.Running)
        {
            var phase = now.Progress!.Label;
            return phase.Length > 0 && !string.Equals(phase, before?.Progress?.Label, StringComparison.Ordinal) ? phase : null;
        }
        var summary = now.Summary();
        return live && before is { Running: true } && summary.Length > 0 ? summary : null;
    }
}

/// <summary>
/// What the surface announces as it shows one reading after another: it remembers the reading shown, and
/// forgets it when the surface is left or replaced, so coming back to a running test reads its phase.
/// </summary>
public sealed class SpeedTestNarrator
{
    private SpeedTestReading? _shown;

    /// <summary>Shows <paramref name="now"/>; returns what to announce, or null.</summary>
    public string? Show(SpeedTestReading now, bool live)
    {
        var before = _shown;
        _shown = now;
        return SpeedTestReading.Announcement(before, now, live);
    }

    /// <summary>The surface was left or replaced: the next reading shown is a first one.</summary>
    public void Forget() => _shown = null;
}

/// <summary>Where the speed-test dial sits in its box and how its needle moves.</summary>
public static class SpeedDial
{
    /// <summary>
    /// How long the needle takes to swing to a new reading. No design value names a motion length yet; this
    /// is short enough to keep up with a live reading and long enough to read as a swing.
    /// </summary>
    public const long SweepMs = 500;

    /// <summary>
    /// The dial's centre and radius in a <paramref name="width"/> by <paramref name="height"/> box with a
    /// band <paramref name="stroke"/> thick: as large as fits, centred. The arc reaches the top of its circle
    /// but only part way down, so the box's height holds less than a full diameter.
    /// </summary>
    public static (double Cx, double Cy, double Radius) Fit(double width, double height, double stroke)
    {
        // How far below the centre the arc's two ends reach, as a share of the radius.
        var below = Math.Max(Math.Sin(VisualGeometry.GaugeStartDegrees * Math.PI / 180.0), 0);
        var w = Math.Max(width - stroke, 0);
        var h = Math.Max(height - stroke, 0);
        var radius = Math.Max(Math.Min(w / 2, h / (1 + below)), 0);
        var top = (stroke / 2) + ((h - (radius * (1 + below))) / 2);
        return (width / 2, top + radius, radius);
    }

    /// <summary>
    /// Where a reading of <paramref name="permille"/> sits on the dial, in view degrees: where the needle
    /// points and the lit arc ends. Both come from the permille alone; the core's rounded needle angle would
    /// put the needle up to a tenth of a degree off the arc.
    /// </summary>
    public static double Degrees(ushort permille) =>
        VisualGeometry.GaugeStartDegrees
        + (VisualGeometry.GaugeSweepDegrees * Math.Clamp(permille / (double)PluginMetrics.Scale, 0, 1));

    /// <summary>
    /// The part of band segment <paramref name="index"/> a reading of <paramref name="permille"/> lights, in
    /// view degrees, or null when it lights none. The segment the reading ends in is lit only up to it, so
    /// the arc ends where the needle points rather than at the nearest whole segment.
    /// </summary>
    public static (double From, double To)? LitSpan(int index, ushort permille)
    {
        var from = VisualGeometry.GaugeSegmentStart(index);
        var to = Math.Min(VisualGeometry.GaugeSegmentStart(index + 1), Degrees(permille));
        return to > from ? (from, to) : null;
    }

    /// <summary>Where the lit arc of a reading of <paramref name="permille"/> ends, in view degrees.</summary>
    public static double LitEnd(ushort permille) =>
        Enumerable.Range(0, VisualGeometry.GaugeSegments)
            .Select(i => LitSpan(i, permille))
            .Aggregate(VisualGeometry.GaugeStartDegrees, (end, span) => span is { } s ? Math.Max(end, s.To) : end);

    /// <summary>
    /// The cubic ease-out the needle's animation uses, 1 - (1 - t)^3: an ease-out runs the cubic
    /// t^3 backwards, so the needle leaves fast and settles slowly.
    /// </summary>
    public static double EaseOut(double t)
    {
        var u = 1 - Math.Clamp(t, 0, 1);
        return 1 - (u * u * u);
    }
}

/// <summary>
/// The needle's swing, kept beside the animation that draws it: when a new reading lands mid-swing, the
/// next swing starts where the needle is now rather than jumping back to where the last one began.
/// </summary>
public sealed class NeedleTween
{
    private double _from;
    private long _startMs;

    /// <summary>Where the needle is heading, in degrees.</summary>
    public double To { get; private set; }

    /// <summary>Whether the needle has been placed since the last <see cref="Clear"/>.</summary>
    public bool Placed { get; private set; }

    /// <summary>Where the needle is at <paramref name="nowMs"/>.</summary>
    public double Sample(long nowMs)
    {
        var t = (nowMs - _startMs) / (double)SpeedDial.SweepMs;
        return _from + ((To - _from) * SpeedDial.EaseOut(t));
    }

    /// <summary>Starts a swing to <paramref name="to"/> from where the needle is at <paramref name="nowMs"/>; returns that start.</summary>
    public double Retarget(double to, long nowMs)
    {
        _from = Placed ? Sample(nowMs) : to;
        _startMs = nowMs;
        To = to;
        Placed = true;
        return _from;
    }

    /// <summary>Puts the needle at <paramref name="to"/> at once.</summary>
    public void Snap(double to)
    {
        // With both ends equal every sample is the target, whatever the time.
        _from = To = to;
        Placed = true;
    }

    /// <summary>Forgets the needle, so the next reading places it without a swing.</summary>
    public void Clear()
    {
        _from = To = 0;
        _startMs = 0;
        Placed = false;
    }
}

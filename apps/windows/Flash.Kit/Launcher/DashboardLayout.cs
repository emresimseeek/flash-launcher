using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Launcher;

/// <summary>What a visual line of a plugin grid or dashboard draws.</summary>
public enum GridLineKind
{
    /// <summary>A section header, the hero, or a row of grid cells or KPI cards.</summary>
    Plain,
    /// <summary>The block's live progress bar; it has no selectable position.</summary>
    Progress,
    /// <summary>A band of cards the plugin placed on its own grid columns.</summary>
    Band,
    /// <summary>A placed band of compact metrics, drawn as one strip of cells.</summary>
    Telemetry,
    /// <summary>One full-width card holding a visual primitive.</summary>
    Visual,
    /// <summary>One full-width row with a range bar.</summary>
    Range,
    /// <summary>One full-width row with no metric and no visual.</summary>
    Secondary,
}

/// <summary>
/// Where a cell sits on its line: its first column, how many columns it covers, and how many row units
/// tall it asks to be.
/// </summary>
public readonly record struct GridSpan(int Column, int Width, int Height);

/// <summary>The rules a dashboard with visual primitives follows, shared by the geometry and the views.</summary>
public static class DashboardVisuals
{
    /// <summary>The tallest a placed card may ask to be, in row units (the protocol's bound).</summary>
    public const int MaxRowUnits = 8;

    /// <summary>The fewest columns a visual dashboard lays out, as the Mac app reads them.</summary>
    public const int MinColumns = 2;

    /// <summary>The most columns a visual dashboard lays out.</summary>
    public const int MaxColumns = 6;

    /// <summary>The columns used when the core sends a value outside the range.</summary>
    public const int FallbackColumns = 3;

    /// <summary>The core's columns when they are in range, the fallback otherwise.</summary>
    public static int Columns(uint raw) => raw is >= MinColumns and <= MaxColumns ? (int)raw : FallbackColumns;

    /// <summary>Whether <paramref name="row"/> draws a visual primitive card (a range bar draws a range row).</summary>
    public static bool HasVisual(PluginVisualsState visuals, int row) =>
        visuals.GaugesByRow.ContainsKey(row)
        || visuals.CompassesByRow.ContainsKey(row)
        || visuals.ArcsByRow.ContainsKey(row)
        || visuals.StripsByRow.ContainsKey(row)
        || visuals.ContrastsByRow.ContainsKey(row)
        || visuals.ImagesByRow.ContainsKey(row)
        || visuals.TimelinesByRow.ContainsKey(row)
        || visuals.CountdownsByRow.ContainsKey(row);

    /// <summary>
    /// Whether a dashboard of <paramref name="rowCount"/> rows is laid out by its visual primitives: any
    /// row-level primitive or placement inside the block, or a block backdrop or progress bar. Without
    /// them it keeps the plain dashboard layout.
    /// </summary>
    public static bool Applies(PluginVisualsState visuals, int rowCount)
    {
        if (visuals.Backdrop is not null || visuals.Progress is not null)
        {
            return true;
        }
        bool Inside<T>(IReadOnlyDictionary<int, T> byRow) => byRow.Keys.Any(r => r >= 0 && r < rowCount);
        return Inside(visuals.GaugesByRow)
            || Inside(visuals.RangesByRow)
            || Inside(visuals.CompassesByRow)
            || Inside(visuals.ArcsByRow)
            || Inside(visuals.StripsByRow)
            || Inside(visuals.ContrastsByRow)
            || Inside(visuals.ImagesByRow)
            || Inside(visuals.TimelinesByRow)
            || Inside(visuals.CountdownsByRow)
            || Inside(visuals.PlacementsByRow);
    }

    /// <summary>
    /// Packs one band of placements, already in left-to-right order, onto <paramref name="columns"/>
    /// columns. A cell never starts left of the one before it, never runs past the last column, and one
    /// that would start past it wraps to a new line of the band. Returns each cell's line within the band
    /// and its span.
    /// </summary>
    public static IReadOnlyList<(int Line, GridSpan Span)> PackBand(IReadOnlyList<PluginPlacement> cells, int columns)
    {
        var cols = Math.Max(columns, 1);
        var packed = new List<(int, GridSpan)>(cells.Count);
        var line = 0;
        var cursor = 0;
        foreach (var cell in cells)
        {
            var x = Math.Max((int)cell.X, cursor);
            if (x >= cols)
            {
                line++;
                x = 0;
            }
            var width = Math.Clamp((int)cell.W, 1, cols - x);
            var height = Math.Clamp((int)cell.H, 1, MaxRowUnits);
            packed.Add((line, new GridSpan(x, width, height)));
            cursor = x + width;
        }
        return packed;
    }

    /// <summary>
    /// The spans of a telemetry strip's <paramref name="count"/> equal cells over <paramref name="columns"/>
    /// columns, so Up and Down land under the cell drawn there.
    /// </summary>
    public static GridSpan[] StripSpans(int count, int columns)
    {
        var cols = Math.Max(columns, 1);
        var spans = new GridSpan[Math.Max(count, 0)];
        for (var i = 0; i < spans.Length; i++)
        {
            var start = i * cols / spans.Length;
            var end = (i + 1) * cols / spans.Length;
            spans[i] = new GridSpan(Math.Min(start, cols - 1), Math.Max(end - start, 1), 1);
        }
        return spans;
    }
}

public sealed partial class GridGeometry
{
    /// <summary>Whether the lines follow a dashboard's visual primitives rather than its sections.</summary>
    public bool IsVisualDashboard { get; private init; }

    /// <summary>
    /// The row a new block of this shape starts on: on a visual dashboard its first gauge, else the first
    /// row shown; -1 elsewhere, where the hero or the first row is.
    /// </summary>
    public int StartRow { get; private init; } = -1;

    /// <summary>The rows of the speed-test surface this geometry lays out, or null for any other block.</summary>
    public SpeedTestRows? SpeedTest { get; private init; }

    /// <summary>
    /// The geometry for a block of <paramref name="rowCount"/> rows: a speed test the surface can draw
    /// (see <see cref="SpeedTestRows.Find"/>, which reads the row titles from <paramref name="titleOf"/>)
    /// is laid out as that surface, a dashboard with visual primitives (see
    /// <see cref="DashboardVisuals.Applies"/>) by them, every other grid or dashboard by its sections, as
    /// <see cref="Build"/> does.
    /// </summary>
    public static GridGeometry ForLayout(int rowCount, BlockLayoutInfo info, IReadOnlyList<LayoutRecord> records, Func<int, string>? titleOf = null)
    {
        if (info.Kind == BlockLayoutKind.Dashboard)
        {
            if (titleOf is not null && SpeedTestRows.Find(Math.Max(rowCount, 0), info, records, titleOf) is { } speed)
            {
                return BuildSpeedTest(speed);
            }
            var visuals = PluginVisualsState.From(records);
            if (DashboardVisuals.Applies(visuals, Math.Max(rowCount, 0)))
            {
                return BuildVisual(rowCount, info.Columns, records, visuals);
            }
        }
        return Build(rowCount, info.Columns, records);
    }

    /// <summary>
    /// Lays out a dashboard with visual primitives the way the Mac app does: the progress bar, the hero,
    /// the placed bands top to bottom, the cards with a visual and no place, the KPI cards by columns,
    /// then the range rows and the plain rows. Sections are not drawn.
    /// </summary>
    private static GridGeometry BuildVisual(int rowCount, uint columns, IReadOnlyList<LayoutRecord> records, PluginVisualsState visuals)
    {
        var cols = DashboardVisuals.Columns(columns);
        var rows = Math.Max(rowCount, 0);
        var hero = PluginHero.RowOf(records, rows);
        var metrics = PluginMetrics.From(records, rows);
        var lines = new List<GridLine>();
        var rowAt = new List<int>(rows);
        var lineOfPosition = new List<int>(rows);
        var spans = new List<GridSpan>(rows);
        var full = new GridSpan(0, cols, 1);

        void Add(GridLineKind kind, IReadOnlyList<(int Row, GridSpan Span)> cells, bool isHero = false)
        {
            var first = rowAt.Count;
            foreach (var (row, span) in cells)
            {
                rowAt.Add(row);
                lineOfPosition.Add(lines.Count);
                spans.Add(span);
            }
            lines.Add(isHero ? GridLine.HeroLine(first) : GridLine.Of(kind, first, cells.Count));
        }

        if (visuals.Progress is not null)
        {
            lines.Add(GridLine.Of(GridLineKind.Progress, 0, 0));
        }
        if (hero >= 0)
        {
            Add(GridLineKind.Plain, [(hero, full)], isHero: true);
        }

        var placed = new List<int>();
        var ranges = new List<int>();
        var standalone = new List<int>();
        var kpis = new List<int>();
        var secondary = new List<int>();
        for (var r = 0; r < rows; r++)
        {
            if (r == hero)
            {
                continue;
            }
            var list = visuals.PlacementsByRow.ContainsKey(r) ? placed
                : visuals.RangesByRow.ContainsKey(r) ? ranges
                : DashboardVisuals.HasVisual(visuals, r) ? standalone
                : metrics.ContainsKey(r) ? kpis
                : secondary;
            list.Add(r);
        }

        foreach (var band in placed
            .OrderBy(r => visuals.PlacementsByRow[r].Y)
            .ThenBy(r => visuals.PlacementsByRow[r].X)
            .ThenBy(r => r)
            .GroupBy(r => visuals.PlacementsByRow[r].Y))
        {
            var cells = band.ToList();
            if (cells.Count >= 2 && cells.All(r => !DashboardVisuals.HasVisual(visuals, r) && metrics.ContainsKey(r)))
            {
                var strip = DashboardVisuals.StripSpans(cells.Count, cols);
                Add(GridLineKind.Telemetry, [.. cells.Select((r, i) => (r, strip[i]))]);
                continue;
            }
            var packed = DashboardVisuals.PackBand([.. cells.Select(r => visuals.PlacementsByRow[r])], cols);
            foreach (var line in cells.Select((r, i) => (Row: r, packed[i].Line, packed[i].Span)).GroupBy(c => c.Line))
            {
                Add(GridLineKind.Band, [.. line.Select(c => (c.Row, c.Span))]);
            }
        }
        foreach (var r in standalone)
        {
            Add(GridLineKind.Visual, [(r, full)]);
        }
        for (var i = 0; i < kpis.Count; i += cols)
        {
            Add(GridLineKind.Plain, [.. kpis.Skip(i).Take(cols).Select((r, c) => (r, new GridSpan(c, 1, 1)))]);
        }
        foreach (var r in ranges)
        {
            Add(GridLineKind.Range, [(r, full)]);
        }
        foreach (var r in secondary)
        {
            Add(GridLineKind.Secondary, [(r, full)]);
        }

        var gauge = rowAt.FindIndex(visuals.GaugesByRow.ContainsKey);
        return new GridGeometry(cols, lines, [.. rowAt], [.. lineOfPosition], [.. spans])
        {
            IsVisualDashboard = true,
            StartRow = gauge >= 0 ? rowAt[gauge] : rowAt.Count > 0 ? rowAt[0] : 0,
        };
    }

    /// <summary>
    /// The lines of the speed-test surface, drawn as the dial on the left and the readings on the
    /// right: download and upload beside the dial's top, latency and jitter under them. The dial is the
    /// first column and covers both lines; a reading the block lacks leaves no cell, and a line left empty
    /// is dropped. A block starts on the dial, the row Enter runs.
    /// </summary>
    private static GridGeometry BuildSpeedTest(SpeedTestRows speed)
    {
        const int Columns = 3;
        var lines = new List<GridLine>();
        var rowAt = new List<int>();
        var lineOfPosition = new List<int>();
        var spans = new List<GridSpan>();

        void Add(params (int Row, GridSpan Span)[] cells)
        {
            var first = rowAt.Count;
            foreach (var (row, span) in cells.Where(c => c.Row >= 0))
            {
                rowAt.Add(row);
                lineOfPosition.Add(lines.Count);
                spans.Add(span);
            }
            if (rowAt.Count > first)
            {
                lines.Add(GridLine.Cells(first, rowAt.Count - first));
            }
        }

        Add((speed.Dial, new GridSpan(0, 1, 2)), (speed.Download, new GridSpan(1, 1, 1)), (speed.Upload, new GridSpan(2, 1, 1)));
        Add((speed.Ping, new GridSpan(1, 1, 1)), (speed.Jitter, new GridSpan(2, 1, 1)));
        return new GridGeometry(Columns, lines, [.. rowAt], [.. lineOfPosition], [.. spans])
        {
            SpeedTest = speed,
            StartRow = speed.Dial,
        };
    }

    /// <summary>
    /// An arrow on the speed-test surface goes to the part drawn next to the current one in its direction,
    /// and stays at an edge. The grid's own moves step in block order sideways, which would take Left from
    /// latency to upload past the dial drawn beside it; the dial covers both lines, so Up and Down keep it.
    /// </summary>
    private static int MoveOnSpeedTest(SpeedTestRows speed, int current, GridMove move)
    {
        int First(params int[] rows) => rows.FirstOrDefault(r => r >= 0, current);

        var part = speed.PartOf(current) ?? SpeedTestPart.Dial;
        return (part, move) switch
        {
            (SpeedTestPart.Dial, GridMove.Right) => First(speed.Download, speed.Upload, speed.Ping, speed.Jitter),
            (SpeedTestPart.Download or SpeedTestPart.Ping, GridMove.Left) => speed.Dial,
            (SpeedTestPart.Upload, GridMove.Left) => First(speed.Download, speed.Dial),
            (SpeedTestPart.Jitter, GridMove.Left) => First(speed.Ping, speed.Dial),
            (SpeedTestPart.Download, GridMove.Right) => First(speed.Upload),
            (SpeedTestPart.Ping, GridMove.Right) => First(speed.Jitter),
            (SpeedTestPart.Download, GridMove.Down) => First(speed.Ping, speed.Jitter),
            (SpeedTestPart.Upload, GridMove.Down) => First(speed.Jitter, speed.Ping),
            (SpeedTestPart.Ping, GridMove.Up) => First(speed.Download, speed.Upload),
            (SpeedTestPart.Jitter, GridMove.Up) => First(speed.Upload, speed.Download),
            _ => current,
        };
    }
}

using Flash.Core;
using Flash.Kit.Plugins;

namespace Flash.Kit.Launcher;

/// <summary>An arrow key inside a plugin grid.</summary>
public enum GridMove
{
    /// <summary>One visual row up.</summary>
    Up,
    /// <summary>One visual row down.</summary>
    Down,
    /// <summary>The previous row in block order.</summary>
    Left,
    /// <summary>The next row in block order.</summary>
    Right,
}

/// <summary>
/// One visual line of a plugin grid: a full-width section header, the full-width hero, or up to
/// <see cref="GridGeometry.Columns"/> cells. A line's cells are the shown positions <see cref="FirstRow"/> to
/// <see cref="FirstRow"/> + <see cref="Count"/> - 1; <see cref="GridGeometry.RowAt"/> names their block rows,
/// which are the same numbers unless a hero row was lifted to the top. A dashboard with visual primitives
/// also has the other <see cref="GridLineKind"/>s.
/// </summary>
public readonly record struct GridLine(
    bool IsHeader,
    string Title,
    int FirstRow,
    int Count,
    bool IsHero = false,
    GridLineKind Kind = GridLineKind.Plain)
{
    /// <summary>A section header line.</summary>
    public static GridLine Header(string title) => new(true, title, 0, 0);

    /// <summary>A line of cells.</summary>
    public static GridLine Cells(int firstRow, int count) => new(false, "", firstRow, count);

    /// <summary>The full-width hero banner, one selectable position.</summary>
    public static GridLine HeroLine(int position) => new(false, "", position, 1, IsHero: true);

    /// <summary>A line of a visual dashboard: <paramref name="count"/> positions from <paramref name="firstRow"/>.</summary>
    public static GridLine Of(GridLineKind kind, int firstRow, int count) => new(false, "", firstRow, count, Kind: kind);
}

/// <summary>
/// The section-aware shape of a plugin grid or dashboard and the arrow keys' moves through it. A hero row
/// the core names is lifted out of its place to a full-width line on top, so it shows once; each section
/// starts on a fresh visual line behind its header; rows no section claims form header-less runs. The same
/// lines feed the view, so what the arrows reach is exactly what is drawn around the selection.
/// </summary>
public sealed partial class GridGeometry
{
    private readonly int[] _rowAt;
    private readonly int[] _positionOf;
    private readonly int[] _lineOfPosition;
    private readonly GridSpan[] _spans;

    private GridGeometry(int columns, IReadOnlyList<GridLine> lines, int[] rowAt, int[] lineOfPosition, GridSpan[] spans)
    {
        Columns = columns;
        Lines = lines;
        _rowAt = rowAt;
        _lineOfPosition = lineOfPosition;
        _spans = spans;
        _positionOf = new int[rowAt.Length];
        for (var p = 0; p < rowAt.Length; p++)
        {
            _positionOf[rowAt[p]] = p;
        }
    }

    /// <summary>Cells per visual line: the core's value, at least 1 (as the Mac app reads it).</summary>
    public int Columns { get; }

    /// <summary>The visual lines, top to bottom.</summary>
    public IReadOnlyList<GridLine> Lines { get; }

    /// <summary>Rows in the block.</summary>
    public int RowCount => _rowAt.Length;

    /// <summary>
    /// Builds the lines for <paramref name="rowCount"/> rows from the core's columns and layout records
    /// (its sections and, on a list, agenda or dashboard, its hero).
    /// </summary>
    public static GridGeometry Build(int rowCount, uint columns, IReadOnlyList<LayoutRecord> records)
    {
        // The core sends 1-8 for a grid and 2-4 for a dashboard; only a missing value is guarded so a
        // division never sees zero.
        var cols = (int)Math.Max(1u, Math.Min(columns, int.MaxValue));
        var rows = Math.Max(rowCount, 0);
        var hero = PluginHero.RowOf(records, rows);
        var lines = new List<GridLine>();
        var rowAt = new List<int>(rows);
        var lineOfPosition = new List<int>(rows);
        if (hero >= 0)
        {
            rowAt.Add(hero);
            lineOfPosition.Add(0);
            lines.Add(GridLine.HeroLine(0));
        }
        var spans = new List<GridSpan>(rows);

        void AddRun(int start, int end)
        {
            var first = rowAt.Count;
            for (var r = start; r < end; r++)
            {
                if (r != hero)
                {
                    rowAt.Add(r);
                }
            }
            for (var p = first; p < rowAt.Count; p += cols)
            {
                var count = Math.Min(cols, rowAt.Count - p);
                for (var i = 0; i < count; i++)
                {
                    lineOfPosition.Add(lines.Count);
                }
                spans.AddRange(Enumerable.Range(0, count).Select(i => new GridSpan(i, 1, 1)));
                lines.Add(GridLine.Cells(p, count));
            }
        }

        var cursor = 0;
        foreach (var section in records
            .Where(r => r.Kind == LayoutRecordKind.Section)
            .OrderBy(r => r.Row))
        {
            var start = (int)Math.Min(section.Row, (uint)rows);
            var end = (int)Math.Min((ulong)section.Row + section.Count, (ulong)rows);
            // A section overlapping the one before keeps only its rows not shown yet.
            start = Math.Max(start, cursor);
            end = Math.Max(end, start);
            AddRun(cursor, start);
            // A section whose only row became the hero has nothing left under its header. An empty
            // section is still headed, as before, since the core sent it that way.
            if (!(end - start == 1 && start == hero))
            {
                lines.Add(GridLine.Header(section.Text));
            }
            AddRun(start, end);
            cursor = end;
        }
        AddRun(cursor, rows);
        // The hero sits in the first column for the arrows, as it always has.
        if (hero >= 0)
        {
            spans.Insert(0, new GridSpan(0, 1, 1));
        }
        return new GridGeometry(cols, lines, [.. rowAt], [.. lineOfPosition], [.. spans]);
    }

    /// <summary>Whether <paramref name="other"/> draws the same lines with the same rows in them.</summary>
    public bool HasSameShape(GridGeometry other) =>
        Columns == other.Columns
        && IsVisualDashboard == other.IsVisualDashboard
        && Equals(SpeedTest, other.SpeedTest)
        && Lines.SequenceEqual(other.Lines)
        && _rowAt.AsSpan().SequenceEqual(other._rowAt)
        && _spans.AsSpan().SequenceEqual(other._spans);

    /// <summary>The block row shown at <paramref name="position"/> (top to bottom, left to right).</summary>
    public int RowAt(int position) => _rowAt[Math.Clamp(position, 0, Math.Max(RowCount - 1, 0))];

    /// <summary>The visual line showing <paramref name="row"/>.</summary>
    public int LineOf(int row) => _lineOfPosition[PositionOf(row)];

    /// <summary>The column of <paramref name="row"/> on its line.</summary>
    public int ColumnOf(int row)
    {
        var at = PositionOf(row);
        return at - Lines[_lineOfPosition[at]].FirstRow;
    }

    /// <summary>Where the cell at <paramref name="position"/> sits on its line, in columns and row units.</summary>
    public GridSpan SpanAt(int position) => _spans[Math.Clamp(position, 0, Math.Max(RowCount - 1, 0))];

    private int PositionOf(int row) => _positionOf[Math.Clamp(row, 0, Math.Max(RowCount - 1, 0))];

    /// <summary>
    /// The row an arrow moves to from <paramref name="current"/>. Up and Down go to the nearest line of
    /// cells or the hero above or below (headers and the progress bar are skipped) to the cell covering the
    /// same column, or else the last cell that starts before it. With nothing above, Up stays; with nothing
    /// below, Down goes to the last shown row. Left and Right step one position in the shown order and clamp
    /// at the ends. The Mac app's grid (GridView.nextIndex) moves the same way.
    /// </summary>
    public int Move(int current, GridMove move)
    {
        if (RowCount == 0)
        {
            return 0;
        }
        if (SpeedTest is { } speed)
        {
            return MoveOnSpeedTest(speed, current, move);
        }
        var at = PositionOf(current);
        switch (move)
        {
            case GridMove.Left:
                return _rowAt[Math.Max(at - 1, 0)];
            case GridMove.Right:
                return _rowAt[Math.Min(at + 1, RowCount - 1)];
        }
        var line = _lineOfPosition[at];
        var column = _spans[at].Column;
        var step = move == GridMove.Up ? -1 : 1;
        for (var next = line + step; next >= 0 && next < Lines.Count; next += step)
        {
            var target = Lines[next];
            if (!target.IsHeader && target.Count > 0)
            {
                return _rowAt[Covering(target, column)];
            }
        }
        return _rowAt[move == GridMove.Down ? RowCount - 1 : at];
    }

    // A line's cells run left to right, so the last one starting at or before the column is the nearest.
    private int Covering(GridLine line, int column)
    {
        var best = line.FirstRow;
        for (var p = line.FirstRow; p < line.FirstRow + line.Count; p++)
        {
            var span = _spans[p];
            if (span.Column <= column && column < span.Column + span.Width)
            {
                return p;
            }
            if (span.Column <= column)
            {
                best = p;
            }
        }
        return best;
    }
}

/// <summary>When Left and Right belong to the grid rather than the search field's caret.</summary>
public static class GridKeys
{
    /// <summary>
    /// Whether <paramref name="move"/> moves the grid selection: Up and Down always; Left only on an empty
    /// query or with the caret at the start and nothing selected; Right likewise at the end. Otherwise the
    /// key moves the caret, as on the Mac app's emoji grid.
    /// </summary>
    public static bool MovesCell(GridMove move, int textLength, int selectionStart, int selectionLength) => move switch
    {
        GridMove.Left => textLength == 0 || (selectionStart == 0 && selectionLength == 0),
        GridMove.Right => textLength == 0 || (selectionStart >= textLength && selectionLength == 0),
        _ => true,
    };
}

/// <summary>How a cell's image fits its well.</summary>
public enum GridImageFit
{
    /// <summary>The whole image shows, letterboxed (the protocol's default <c>contain</c>).</summary>
    Contain,
    /// <summary>The image fills the well and its edges are cropped (<c>fill</c>).</summary>
    Fill,
}

/// <summary>Cell sizes for a plugin grid, in view pixels unless named otherwise.</summary>
public static class GridMetrics
{
    /// <summary>The width of one cell when <paramref name="columns"/> cells and their gaps share <paramref name="available"/>.</summary>
    public static double CellWidth(double available, int columns, double gap)
    {
        var cols = Math.Max(columns, 1);
        return Math.Max(Math.Floor((available - (gap * (cols - 1))) / cols), 0);
    }

    /// <summary>The image well's height for a cell <paramref name="width"/> wide at the core's aspect (1:1 when unset).</summary>
    public static double ImageHeight(double width, uint aspectW, uint aspectH)
    {
        var w = Math.Max(aspectW, 1u);
        var h = Math.Max(aspectH, 1u);
        return Math.Floor(width * h / w);
    }

    /// <summary>
    /// The decode width in physical pixels: the well's longer side at <paramref name="scale"/>, so a decoded
    /// image never holds more pixels than its cell can show (the Mac app sizes its thumbnails the same way).
    /// </summary>
    public static int DecodePixels(double width, double height, double scale) =>
        Math.Max((int)Math.Ceiling(Math.Max(width, height) * Math.Max(scale, 0)), 1);

    /// <summary>The fit the core asked for through its fill flag.</summary>
    public static GridImageFit FitOf(BlockLayoutInfo info) => info.FitFill ? GridImageFit.Fill : GridImageFit.Contain;
}

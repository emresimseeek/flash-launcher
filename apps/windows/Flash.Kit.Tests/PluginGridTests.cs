using Flash.Core;
using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

/// <summary>
/// The plugin grid's geometry, keys, cell sizes and image states, without a window: what the Windows
/// launcher shows and how the arrows move through it for a block with <c>layout.kind == grid</c>.
/// </summary>
public sealed class PluginGridTests
{
    private static LayoutRecord Section(uint row, uint count, string title = "S") =>
        new(LayoutRecordKind.Section, 0, row, count, title, "");

    private static LayoutRecord Item(uint row, string image) => new(LayoutRecordKind.Item, 0, row, 0, "", image);

    private static GridGeometry Flat(int rows, uint columns) => GridGeometry.Build(rows, columns, []);

    [Theory]
    [InlineData(1u)]
    [InlineData(2u)]
    [InlineData(3u)]
    [InlineData(4u)]
    [InlineData(5u)]
    [InlineData(6u)]
    [InlineData(7u)]
    [InlineData(8u)]
    public void ColumnsComeFromTheCoreValue(uint columns)
    {
        var grid = Flat(20, columns);
        Assert.Equal((int)columns, grid.Columns);
        Assert.Equal((20 + (int)columns - 1) / (int)columns, grid.Lines.Count);
        Assert.All(grid.Lines.Take(grid.Lines.Count - 1), line => Assert.Equal((int)columns, line.Count));
    }

    [Theory]
    [InlineData(1u)]
    [InlineData(2u)]
    [InlineData(3u)]
    [InlineData(4u)]
    [InlineData(5u)]
    [InlineData(6u)]
    [InlineData(7u)]
    [InlineData(8u)]
    public void UpAndDownMoveOneVisualRowInTheSameColumn(uint columns)
    {
        var cols = (int)columns;
        var grid = Flat(cols * 4, columns);
        for (var row = 0; row < cols * 3; row++)
        {
            Assert.Equal(row + cols, grid.Move(row, GridMove.Down));
            Assert.Equal(row, grid.Move(row + cols, GridMove.Up));
        }
    }

    [Fact]
    public void ColumnsAboveEightAreNotClampedByTheHost()
    {
        var grid = Flat(30, 10);
        Assert.Equal(10, grid.Columns);
        Assert.Equal(13, grid.Move(3, GridMove.Down));
    }

    [Fact]
    public void ZeroColumnsFallsBackToOneLikeTheMacApp()
    {
        var grid = Flat(3, 0);
        Assert.Equal(1, grid.Columns);
        Assert.Equal(1, grid.Move(0, GridMove.Down));
    }

    [Fact]
    public void DownIntoAPartialLastRowLandsOnItsLastCell()
    {
        // 5 columns, 7 rows: the last visual row holds rows 5 and 6 only.
        var grid = Flat(7, 5);
        Assert.Equal(5, grid.Move(0, GridMove.Down));
        Assert.Equal(6, grid.Move(1, GridMove.Down));
        Assert.Equal(6, grid.Move(4, GridMove.Down));
    }

    [Fact]
    public void EdgesFollowTheMacGrid()
    {
        var grid = Flat(7, 5);
        // Up on the first row and Left on the first cell stay; Right on the last cell stays.
        Assert.Equal(2, grid.Move(2, GridMove.Up));
        Assert.Equal(0, grid.Move(0, GridMove.Left));
        Assert.Equal(6, grid.Move(6, GridMove.Right));
        // Down with nothing below goes to the last row, as the Mac GridView.nextIndex does.
        Assert.Equal(6, grid.Move(6, GridMove.Down));
        Assert.Equal(6, grid.Move(5, GridMove.Down));
        Assert.Equal(19, Flat(20, 4).Move(17, GridMove.Down));
    }

    [Fact]
    public void LeftAndRightStepThroughRowOrderAcrossVisualRows()
    {
        var grid = Flat(7, 5);
        Assert.Equal(5, grid.Move(4, GridMove.Right));
        Assert.Equal(4, grid.Move(5, GridMove.Left));
    }

    [Fact]
    public void SingleItemNeverMoves()
    {
        var grid = Flat(1, 4);
        foreach (var move in Enum.GetValues<GridMove>())
        {
            Assert.Equal(0, grid.Move(0, move));
        }
    }

    [Fact]
    public void EmptyBlockHasNoLinesAndStaysAtZero()
    {
        var grid = Flat(0, 4);
        Assert.Empty(grid.Lines);
        Assert.Equal(0, grid.Move(0, GridMove.Down));
    }

    [Fact]
    public void OutOfRangeSelectionIsClampedFirst()
    {
        var grid = Flat(7, 5);
        Assert.Equal(6, grid.Move(99, GridMove.Right));
        Assert.Equal(0, grid.Move(-3, GridMove.Left));
    }

    [Fact]
    public void SectionsStartOnAFreshRowBehindAFullWidthHeader()
    {
        // 3 columns; "A" has 4 rows (two visual rows, the second partial), "B" has 2.
        var grid = GridGeometry.Build(6, 3, [Section(0, 4, "A"), Section(4, 2, "B")]);
        Assert.Collection(
            grid.Lines,
            l => Assert.Equal(GridLine.Header("A"), l),
            l => Assert.Equal(GridLine.Cells(0, 3), l),
            l => Assert.Equal(GridLine.Cells(3, 1), l),
            l => Assert.Equal(GridLine.Header("B"), l),
            l => Assert.Equal(GridLine.Cells(4, 2), l));
        Assert.Equal(4, grid.LineOf(4));
        Assert.Equal(0, grid.ColumnOf(4));
    }

    [Fact]
    public void UpAndDownCrossUnevenSectionsKeepingTheColumnWherePossible()
    {
        var grid = GridGeometry.Build(6, 3, [Section(0, 4, "A"), Section(4, 2, "B")]);
        // Row 3 is alone on A's last visual row; Down goes to B's first row, same column 0.
        Assert.Equal(4, grid.Move(3, GridMove.Down));
        // Row 2 (column 2) goes down to A's partial row, which has only column 0.
        Assert.Equal(3, grid.Move(2, GridMove.Down));
        // Row 5 (column 1) goes up to A's last row, which has only column 0.
        Assert.Equal(3, grid.Move(5, GridMove.Up));
        // Row 4 (column 0) goes up to row 3.
        Assert.Equal(3, grid.Move(4, GridMove.Up));
        // Nothing below B's row: Down goes to the last row.
        Assert.Equal(5, grid.Move(5, GridMove.Down));
        Assert.Equal(5, grid.Move(4, GridMove.Down));
    }

    [Fact]
    public void EmptySectionsShowAHeaderAndAreSkippedByTheKeys()
    {
        var grid = GridGeometry.Build(4, 2, [Section(0, 2, "A"), Section(2, 0, "Empty"), Section(2, 2, "C")]);
        Assert.Collection(
            grid.Lines,
            l => Assert.Equal(GridLine.Header("A"), l),
            l => Assert.Equal(GridLine.Cells(0, 2), l),
            l => Assert.Equal(GridLine.Header("Empty"), l),
            l => Assert.Equal(GridLine.Header("C"), l),
            l => Assert.Equal(GridLine.Cells(2, 2), l));
        Assert.Equal(3, grid.Move(1, GridMove.Down));
        Assert.Equal(0, grid.Move(2, GridMove.Up));
    }

    [Fact]
    public void RowsOutsideAnySectionFormHeaderlessRuns()
    {
        // Rows 0-1 have no section, 2-4 are "B", 5-6 have none again.
        var grid = GridGeometry.Build(7, 2, [Section(2, 3, "B")]);
        Assert.Collection(
            grid.Lines,
            l => Assert.Equal(GridLine.Cells(0, 2), l),
            l => Assert.Equal(GridLine.Header("B"), l),
            l => Assert.Equal(GridLine.Cells(2, 2), l),
            l => Assert.Equal(GridLine.Cells(4, 1), l),
            l => Assert.Equal(GridLine.Cells(5, 2), l));
        Assert.Equal(2, grid.Move(0, GridMove.Down));
        Assert.Equal(5, grid.Move(4, GridMove.Down));
        Assert.Equal(4, grid.Move(6, GridMove.Up));
    }

    [Fact]
    public void MalformedSectionsAreTrimmedToTheBlock()
    {
        // Out of order, overlapping and past the end: every row still appears exactly once.
        var grid = GridGeometry.Build(5, 2, [Section(3, 9, "Late"), Section(0, 4, "First")]);
        var shown = grid.Lines.Where(l => !l.IsHeader).SelectMany(l => Enumerable.Range(l.FirstRow, l.Count)).ToList();
        Assert.Equal([0, 1, 2, 3, 4], shown);
    }

    [Fact]
    public void NonSectionRecordsDoNotShapeTheGrid()
    {
        var grid = GridGeometry.Build(3, 3, [Item(0, "a.png"), new(LayoutRecordKind.Badge, 1, 1, 0, "New", "")]);
        Assert.Equal([GridLine.Cells(0, 3)], grid.Lines);
    }

    [Theory]
    [InlineData(GridMove.Up, 3, 1, 0, true)]
    [InlineData(GridMove.Down, 3, 1, 2, true)]
    [InlineData(GridMove.Left, 0, 0, 0, true)]
    [InlineData(GridMove.Right, 0, 0, 0, true)]
    [InlineData(GridMove.Left, 3, 0, 0, true)]
    [InlineData(GridMove.Left, 3, 1, 0, false)]
    [InlineData(GridMove.Left, 3, 0, 2, false)]
    [InlineData(GridMove.Right, 3, 3, 0, true)]
    [InlineData(GridMove.Right, 3, 2, 0, false)]
    [InlineData(GridMove.Right, 3, 1, 2, false)]
    [InlineData(GridMove.Right, 3, 0, 3, false)]
    public void ArrowsMoveCellsOnlyWhenTheCaretAllows(GridMove move, int textLength, int selectionStart, int selectionLength, bool expected) =>
        Assert.Equal(expected, GridKeys.MovesCell(move, textLength, selectionStart, selectionLength));

    [Theory]
    [InlineData(1u, 1u, 100.0, 100.0)]
    [InlineData(16u, 9u, 160.0, 90.0)]
    [InlineData(2u, 3u, 100.0, 150.0)]
    [InlineData(0u, 0u, 100.0, 100.0)]
    public void ImageHeightFollowsTheCoreAspect(uint aspectW, uint aspectH, double width, double expected) =>
        Assert.Equal(expected, GridMetrics.ImageHeight(width, aspectW, aspectH));

    [Fact]
    public void CellWidthSplitsTheRowAcrossTheCoreColumns()
    {
        Assert.Equal(100.0, GridMetrics.CellWidth(316, 3, 8));
        Assert.Equal(316.0, GridMetrics.CellWidth(316, 1, 8));
        Assert.Equal(0.0, GridMetrics.CellWidth(10, 8, 8));
    }

    [Fact]
    public void DecodeSizeIsTheCellsLongerSideInPhysicalPixels()
    {
        Assert.Equal(150, GridMetrics.DecodePixels(100, 150, 1.0));
        Assert.Equal(300, GridMetrics.DecodePixels(150, 100, 2.0));
        Assert.Equal(151, GridMetrics.DecodePixels(100.2, 100, 1.5));
        Assert.Equal(1, GridMetrics.DecodePixels(0, 0, 1.0));
    }

    [Theory]
    [InlineData(false, GridImageFit.Contain)]
    [InlineData(true, GridImageFit.Fill)]
    public void FitFlagMapsToTheCellFit(bool fitFill, GridImageFit expected) =>
        Assert.Equal(expected, GridMetrics.FitOf(new BlockLayoutInfo(BlockLayoutKind.Grid, 3, 1, 1, fitFill)));

    [Fact]
    public void ImageStatesMapToWhatTheCellShows()
    {
        Assert.Equal(GridImageState.Ready, GridImages.StateOf(new ImageOpenResult(ImageOpenState.Ready, PluginImageType.Png, 10, "C:\\x.png")));
        Assert.Equal(GridImageState.Placeholder, GridImages.StateOf(new ImageOpenResult(ImageOpenState.Ready, PluginImageType.Png, 10, "")));
        Assert.Equal(GridImageState.Loading, GridImages.StateOf(new ImageOpenResult(ImageOpenState.Loading, PluginImageType.None, 0, "")));
        Assert.Equal(GridImageState.Placeholder, GridImages.StateOf(new ImageOpenResult(ImageOpenState.Refused, PluginImageType.None, 0, "")));
        Assert.Equal(GridImageState.Placeholder, GridImages.StateOf(null));
    }
}

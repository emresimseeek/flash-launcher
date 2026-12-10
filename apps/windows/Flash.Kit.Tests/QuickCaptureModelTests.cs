using Flash.Kit.QuickCapture;

namespace Flash.Kit.Tests;

public sealed class QuickCaptureModelTests
{
    private static QuickCaptureModel Started(double width = 1000, double height = 600)
    {
        var model = new QuickCaptureModel();
        model.Start(width, height, isInstantCopy: false);
        return model;
    }

    private static QuickCaptureModel WithSelection(CaptureRect rect)
    {
        var model = Started();
        model.BeginSelection(new(rect.X, rect.Y));
        model.UpdateSelection(new(rect.Right, rect.Bottom));
        model.EndSelection();
        return model;
    }

    [Fact]
    public void SelectionDraggedBackwardsIsNormalized()
    {
        var model = Started();
        model.BeginSelection(new(400, 300));
        model.UpdateSelection(new(200, 150));
        model.EndSelection();
        Assert.Equal(new CaptureRect(200, 150, 200, 150), model.Selection);
    }

    [Fact]
    public void SelectionIsClampedToTheCanvas()
    {
        var model = Started();
        model.BeginSelection(new(900, 500));
        model.UpdateSelection(new(1500, 900));
        model.EndSelection();
        Assert.Equal(new CaptureRect(900, 500, 100, 100), model.Selection);
    }

    [Fact]
    public void SelectionSmallerThanTheMinimumIsDropped()
    {
        var model = Started();
        model.BeginSelection(new(10, 10));
        model.UpdateSelection(new(10 + QuickCaptureLimits.SelectionMinSize - 1, 300));
        model.EndSelection();
        Assert.Null(model.Selection);
    }

    [Fact]
    public void FullScreenSelectsTheWholeCanvas()
    {
        var model = Started();
        model.SelectFullScreen();
        Assert.Equal(new CaptureRect(0, 0, 1000, 600), model.Selection);
    }

    [Fact]
    public void MovingKeepsTheSelectionInsideTheCanvas()
    {
        var model = WithSelection(new(100, 100, 320, 210));
        model.MoveSelection(5000, 5000);
        Assert.Equal(new CaptureRect(680, 390, 320, 210), model.Selection);
        model.MoveSelection(-5000, -5000);
        Assert.Equal(new CaptureRect(0, 0, 320, 210), model.Selection);
    }

    [Theory]
    [InlineData(QuickCaptureHandle.TopLeft, 50, 60, 50, 60, 250, 240)]
    [InlineData(QuickCaptureHandle.Top, 50, 60, 100, 60, 200, 240)]
    [InlineData(QuickCaptureHandle.TopRight, 400, 60, 100, 60, 300, 240)]
    [InlineData(QuickCaptureHandle.Right, 400, 60, 100, 100, 300, 200)]
    [InlineData(QuickCaptureHandle.BottomRight, 400, 500, 100, 100, 300, 400)]
    [InlineData(QuickCaptureHandle.Bottom, 400, 500, 100, 100, 200, 400)]
    [InlineData(QuickCaptureHandle.BottomLeft, 50, 500, 50, 100, 250, 400)]
    [InlineData(QuickCaptureHandle.Left, 50, 500, 50, 100, 250, 200)]
    public void EachHandleMovesOnlyItsOwnEdges(QuickCaptureHandle handle, double px, double py, double x, double y, double w, double h)
    {
        var model = WithSelection(new(100, 100, 200, 200));
        model.ResizeSelection(handle, new(px, py));
        Assert.Equal(new CaptureRect(x, y, w, h), model.Selection);
    }

    [Fact]
    public void ResizingPastTheOppositeEdgeKeepsTheMinimumSize()
    {
        var model = WithSelection(new(100, 100, 200, 200));
        model.ResizeSelection(QuickCaptureHandle.Left, new(900, 150));
        Assert.Equal(new CaptureRect(300 - QuickCaptureLimits.SelectionMinSize, 100, QuickCaptureLimits.SelectionMinSize, 200), model.Selection);
    }

    [Fact]
    public void HandlesAreFoundInTopDownCoordinates()
    {
        var model = WithSelection(new(100, 100, 200, 200));
        Assert.Equal(QuickCaptureHandle.TopLeft, model.HitHandle(new(105, 104)));
        Assert.Equal(QuickCaptureHandle.BottomRight, model.HitHandle(new(300, 300)));
        Assert.Equal(QuickCaptureHandle.Bottom, model.HitHandle(new(200, 309)));
        Assert.Null(model.HitHandle(new(200, 200)));
    }

    [Theory]
    [InlineData(QuickCaptureTool.Pen, QuickCaptureMark.Pen)]
    [InlineData(QuickCaptureTool.Line, QuickCaptureMark.Line)]
    [InlineData(QuickCaptureTool.Arrow, QuickCaptureMark.Arrow)]
    [InlineData(QuickCaptureTool.Rectangle, QuickCaptureMark.Rectangle)]
    [InlineData(QuickCaptureTool.Marker, QuickCaptureMark.Marker)]
    [InlineData(QuickCaptureTool.Blur, QuickCaptureMark.Blur)]
    public void EachDrawingToolCommitsItsMark(QuickCaptureTool tool, QuickCaptureMark mark)
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.SelectTool(tool);
        model.BeginAnnotation(new(100, 100));
        model.ContinueAnnotation(new(150, 160), isSnapped: false);
        model.EndAnnotation();
        var committed = Assert.Single(model.Annotations);
        Assert.Equal(mark, committed.Mark);
        Assert.Equal(new CapturePoint(100, 100), committed.Points[0]);
        Assert.Equal(new CapturePoint(150, 160), committed.Points[^1]);
        Assert.Equal(new QuickCaptureStyle(QuickCaptureInk.Crimson, QuickCaptureLimits.DefaultThickness), committed.Style);
    }

    [Fact]
    public void AStrokeGrowsUntilItsCapAndKeepsItsPointsOnceCommitted()
    {
        var model = WithSelection(new(0, 0, 5000, 500));
        model.SelectTool(QuickCaptureTool.Marker);
        model.BeginAnnotation(new(0, 10));
        for (var x = 1; x <= QuickCaptureLimits.MaxPointsPerStroke + 10; x++)
        {
            model.ContinueAnnotation(new(x, 10), isSnapped: false);
        }
        Assert.Equal(QuickCaptureLimits.MaxPointsPerStroke, model.Active!.Points.Count);
        model.EndAnnotation();
        var committed = Assert.Single(model.Annotations);
        model.BeginAnnotation(new(5, 20));
        model.ContinueAnnotation(new(6, 20), isSnapped: false);
        Assert.Equal(QuickCaptureLimits.MaxPointsPerStroke, committed.Points.Count);
        Assert.Equal(new CapturePoint(0, 10), committed.Points[0]);
    }

    [Fact]
    public void TheToolbarHasTheMacsSevenToolsInOrder()
    {
        Assert.Equal(
            new[] { QuickCaptureTool.Pen, QuickCaptureTool.Line, QuickCaptureTool.Arrow, QuickCaptureTool.Rectangle, QuickCaptureTool.Marker, QuickCaptureTool.Text, QuickCaptureTool.Blur },
            QuickCaptureTitles.DrawingTools);
    }

    [Fact]
    public void SelectAndTextDrawNothingOnAPress()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.BeginAnnotation(new(10, 10));
        Assert.Null(model.Active);
        model.SelectTool(QuickCaptureTool.Text);
        model.BeginAnnotation(new(10, 10));
        Assert.Null(model.Active);
    }

    [Fact]
    public void PickingTheActiveToolAgainGoesBackToSelect()
    {
        var model = Started();
        model.SelectTool(QuickCaptureTool.Arrow);
        Assert.Equal(QuickCaptureTool.Arrow, model.Tool);
        model.SelectTool(QuickCaptureTool.Arrow);
        Assert.Equal(QuickCaptureTool.Select, model.Tool);
    }

    [Fact]
    public void ShiftSnapsALineToTheNearest45Degrees()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.SelectTool(QuickCaptureTool.Line);
        model.BeginAnnotation(new(100, 100));
        model.ContinueAnnotation(new(200, 108), isSnapped: true);
        model.EndAnnotation();
        var end = model.Annotations[0].Points[1];
        Assert.Equal(100, end.Y, 6);
        Assert.Equal(100 + Math.Sqrt((100 * 100) + (8 * 8)), end.X, 6);
    }

    [Fact]
    public void ClicksTooSmallToBeShapesAreDiscarded()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.SelectTool(QuickCaptureTool.Rectangle);
        model.BeginAnnotation(new(100, 100));
        model.ContinueAnnotation(new(102, 150), isSnapped: false);
        model.EndAnnotation();
        model.SelectTool(QuickCaptureTool.Arrow);
        model.BeginAnnotation(new(100, 100));
        model.ContinueAnnotation(new(101, 101), isSnapped: false);
        model.EndAnnotation();
        Assert.Empty(model.Annotations);
    }

    [Fact]
    public void ThicknessStaysWithinItsLimits()
    {
        var model = Started();
        Assert.Equal(QuickCaptureLimits.MaxThickness, model.AdjustThickness(100));
        Assert.Equal(QuickCaptureLimits.MinThickness, model.AdjustThickness(-100));
    }

    [Fact]
    public void TextIsTrimmedAndSizedByThickness()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.AdjustThickness(QuickCaptureLimits.ThicknessStep);
        model.AddText("  Invoice  ", new(20, 30));
        model.AddText("   ", new(20, 30));
        var note = Assert.Single(model.Annotations);
        Assert.Equal("Invoice", note.Text);
        Assert.Equal(15 + ((5 - 2) * 1.6), note.FontSize, 6);
    }

    [Fact]
    public void UndoDropsTheStrokeInProgressBeforeACommittedOne()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.SelectTool(QuickCaptureTool.Pen);
        model.BeginAnnotation(new(10, 10));
        model.EndAnnotation();
        model.BeginAnnotation(new(20, 20));
        Assert.True(model.Undo());
        Assert.Null(model.Active);
        Assert.Single(model.Annotations);
        Assert.True(model.Undo());
        Assert.Empty(model.Annotations);
        Assert.False(model.Undo());
        Assert.True(model.Redo());
        Assert.Single(model.Annotations);
        Assert.False(model.Redo());
    }

    [Fact]
    public void ANewMarkClearsTheRedoList()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.AddText("one", new(1, 1));
        model.Undo();
        model.AddText("two", new(1, 1));
        Assert.False(model.Redo());
        Assert.Equal("two", Assert.Single(model.Annotations).Text);
    }

    [Fact]
    public void TheOldestMarkDropsPastTheLimit()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        for (var i = 0; i <= QuickCaptureLimits.MaxAnnotations; i++)
        {
            model.AddText($"n{i}", new(1, 1));
        }
        Assert.Equal(QuickCaptureLimits.MaxAnnotations, model.Annotations.Count);
        Assert.Equal("n1", model.Annotations[0].Text);
    }

    [Fact]
    public void InkCyclesThroughAllSixAndWraps()
    {
        var seen = new List<QuickCaptureInk>();
        var ink = QuickCaptureInk.Crimson;
        for (var i = 0; i < 7; i++)
        {
            seen.Add(ink);
            ink = QuickCaptureInks.Next(ink);
        }
        Assert.Equal(
            new[] { QuickCaptureInk.Crimson, QuickCaptureInk.Amber, QuickCaptureInk.Emerald, QuickCaptureInk.Sky, QuickCaptureInk.Champagne, QuickCaptureInk.Black, QuickCaptureInk.Crimson },
            seen);
    }

    [Fact]
    public void StopForgetsTheWorkButStartKeepsInkAndThickness()
    {
        var model = WithSelection(new(0, 0, 500, 500));
        model.SelectInk(QuickCaptureInk.Sky);
        model.AdjustThickness(QuickCaptureLimits.ThicknessStep);
        model.AddText("x", new(1, 1));
        model.Stop();
        Assert.False(model.IsActive);
        Assert.Null(model.Selection);
        Assert.Empty(model.Annotations);
        model.Start(100, 100, isInstantCopy: true);
        Assert.Equal(QuickCaptureInk.Sky, model.Ink);
        Assert.Equal(QuickCaptureLimits.DefaultThickness + QuickCaptureLimits.ThicknessStep, model.Thickness);
        Assert.True(model.Snapshot().Flags.IsInstantCopy);
    }
}

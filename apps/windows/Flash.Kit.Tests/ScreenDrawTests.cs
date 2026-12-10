using Flash.Core;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class ScreenDrawTests
{
    private sealed class FakeDriver : IScreenDrawDriver
    {
        public int Shows { get; private set; }
        public int Refreshes { get; private set; }
        public int Hides { get; private set; }

        public bool ShowOverlay()
        {
            Shows++;
            return true;
        }

        public void RefreshOverlay() => Refreshes++;

        public void HideOverlay() => Hides++;
    }

    [Fact]
    public void Strokes_SupportAllFourToolsUndoAndClear()
    {
        var model = new ScreenDrawModel();
        var driver = new FakeDriver();

        Assert.True(model.Activate(driver));

        // Freehand
        model.BeginStroke(new DrawPoint(10, 10), driver);
        model.ExtendStroke(new DrawPoint(20, 20), driver);
        model.ExtendStroke(new DrawPoint(30, 25), driver);
        model.EndStroke(driver);

        // Arrow (2 endpoints)
        model.SelectTool(DrawTool.Arrow, driver);
        model.BeginStroke(new DrawPoint(50, 50), driver);
        model.ExtendStroke(new DrawPoint(100, 50), driver);
        model.ExtendStroke(new DrawPoint(150, 50), driver);
        model.EndStroke(driver);

        // Rectangle
        model.SelectTool(DrawTool.Rectangle, driver);
        model.BeginStroke(new DrawPoint(10, 100), driver);
        model.ExtendStroke(new DrawPoint(80, 160), driver);
        model.EndStroke(driver);

        // Highlight
        model.SelectTool(DrawTool.Highlight, driver);
        model.BeginStroke(new DrawPoint(5, 5), driver);
        model.ExtendStroke(new DrawPoint(25, 5), driver);
        model.EndStroke(driver);

        Assert.Equal(4, model.StrokeCount);
        Assert.Equal(3, model.Strokes[0].Points.Count);
        Assert.Equal(2, model.Strokes[1].Points.Count);
        Assert.Equal(new DrawPoint(150, 50), model.Strokes[1].End);
        Assert.Equal(DrawTool.Rectangle, model.Strokes[2].Tool);
        Assert.Equal(DrawTool.Highlight, model.Strokes[3].Tool);

        Assert.True(model.Undo(driver));
        Assert.Equal(3, model.StrokeCount);

        model.Clear(driver);
        Assert.Equal(0, model.StrokeCount);
        Assert.False(model.Undo(driver));
    }

    [Fact]
    public void ComputeArrowHead_ComputesSymmetricWingsBackFromTip()
    {
        var start = new DrawPoint(0, 100);
        var end = new DrawPoint(100, 100);
        var head = ScreenDrawModel.ComputeArrowHead(start, end, wingLength: 20.0, wingAngleRad: 0.5);

        Assert.Equal(end, head.Tip);
        Assert.True(head.LeftWing.X < end.X);
        Assert.True(head.RightWing.X < end.X);
        Assert.Equal(head.LeftWing.X, head.RightWing.X);
        Assert.True(head.LeftWing.Y > end.Y);
        Assert.True(head.RightWing.Y < end.Y);
        Assert.Equal(head.LeftWing.Y - end.Y, end.Y - head.RightWing.Y);
    }

    [Fact]
    public void ThicknessClampAndCaps_Enforce2To12PxAnd200Strokes()
    {
        Assert.Equal(2, ScreenDrawModel.ClampThickness(0));
        Assert.Equal(4, ScreenDrawModel.ClampThickness(4));
        Assert.Equal(12, ScreenDrawModel.ClampThickness(40));

        var model = new ScreenDrawModel();
        var driver = new FakeDriver();
        Assert.True(model.Activate(driver));

        Assert.Equal(2, model.AdjustThickness(-10, driver));
        Assert.Equal(12, model.AdjustThickness(50, driver));

        for (var i = 0; i < 205; i++)
        {
            model.BeginStroke(new DrawPoint(i, 0), driver);
            model.ExtendStroke(new DrawPoint(i + 5, 5), driver);
            model.EndStroke(driver);
        }

        Assert.Equal(ScreenDrawMetrics.MaxStrokes, model.StrokeCount);
        Assert.Equal(new DrawPoint(5, 0), model.Strokes[0].Start);
    }

    [Fact]
    public void CycleToolInkAndFormatSummary_MatchExpectedFormat()
    {
        var model = new ScreenDrawModel();
        var driver = new FakeDriver();
        Assert.True(model.Activate(driver));

        Assert.Equal(DrawTool.Arrow, model.CycleTool(driver));
        Assert.Equal(DrawInk.Amber, model.CycleInk(driver));
        for (var i = 0; i < 3; i++)
        {
            model.BeginStroke(new DrawPoint(0, i), driver);
            model.ExtendStroke(new DrawPoint(10, i), driver);
            model.EndStroke(driver);
        }

        Assert.Equal("Screen Draw \u00B7 Arrow \u00B7 Amber \u00B7 4px \u00B7 3 strokes", model.FormatSummary());
        Assert.Equal(ScreenDrawMetrics.AmberColorRef, ScreenDrawMetrics.InkColorRef(DrawInk.Amber));
    }

    [Fact]
    public void ToolbarBoundsActionsAndShutdown_HandleNegativeMonitorsAndTeardown()
    {
        var virtualScreen = new DrawRect(-1920, -200, 3840, 1280);
        var primaryScreen = new DrawRect(0, 0, 1920, 1080);
        var bar = ScreenDrawModel.ToolbarBounds(virtualScreen, primaryScreen);

        Assert.Equal(1920 + ((1920 - ScreenDrawMetrics.ToolbarWidth) / 2), bar.X);
        Assert.Equal(200 + ScreenDrawMetrics.ToolbarTopMargin, bar.Y);

        var actions = ScreenDrawAction.CreateRowActions();
        Assert.Single(actions);
        Assert.Equal(new Shortcut('A', Primary: true, Shift: false, Alt: true), actions[0].Shortcut);
        Assert.Equal(ScreenDrawActionKind.ToggleOverlay, ScreenDrawAction.Match(actions[0]));

        var model = new ScreenDrawModel();
        var driver = new FakeDriver();
        Assert.True(model.Toggle(driver));
        model.Shutdown(driver);
        Assert.False(model.IsActive);
        Assert.Equal(0, model.StrokeCount);
        Assert.Equal(1, driver.Hides);
    }
}

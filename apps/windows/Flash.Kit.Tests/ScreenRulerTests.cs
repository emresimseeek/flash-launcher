using Flash.Kit.ScreenRuler;

namespace Flash.Kit.Tests;

public sealed class ScreenRulerTests
{
    [Fact]
    public void Measurement_ComputesDipPxDiagonalAngleAndAspectRatio()
    {
        var m = new ScreenRulerMeasurement(
            new ScreenRulerPoint(10, 20),
            new ScreenRulerPoint(330, 200),
            dpiScale: 2.0);

        Assert.Equal(320, m.RoundedWidthDip);
        Assert.Equal(180, m.RoundedHeightDip);
        Assert.Equal(640, m.WidthPx);
        Assert.Equal(360, m.HeightPx);
        Assert.Equal(367, m.RoundedDiagonalDip);
        Assert.Equal(734, m.DiagonalPx);
        Assert.Equal((16, 9), m.AspectRatio);
        Assert.Equal("16:9", m.AspectRatioText);
        Assert.Equal("2x", m.ScaleLabel);
        Assert.Equal(29.4, m.AngleDegrees);
        Assert.Equal("29.4\u00B0", m.AngleText);
    }

    [Fact]
    public void Measurement_FormatsAllDpiScalesAndCopyFormats()
    {
        var m125 = new ScreenRulerMeasurement(
            new ScreenRulerPoint(0, 0),
            new ScreenRulerPoint(100, 100),
            dpiScale: 1.25);
        Assert.Equal("1.25x", m125.ScaleLabel);
        Assert.Equal("125 \u00D7 125 px @1.25x", m125.PxSummary);
        Assert.Equal("1:1", m125.AspectRatioText);

        var m15 = new ScreenRulerMeasurement(
            new ScreenRulerPoint(0, 0),
            new ScreenRulerPoint(320, 180),
            dpiScale: 1.5);
        Assert.Equal("1.5x", m15.ScaleLabel);
        Assert.Equal("320\u00D7180", m15.Format(ScreenRulerCopyFormat.CompactDimensions));
        Assert.Equal("320 \u00D7 180 dip", m15.Format(ScreenRulerCopyFormat.DimensionsDip));
        Assert.Equal("480 \u00D7 270 px @1.5x", m15.Format(ScreenRulerCopyFormat.DimensionsPx));
        Assert.Equal("width: 320px; height: 180px;", m15.Format(ScreenRulerCopyFormat.Css));
        Assert.Equal("new Size(320, 180)", m15.Format(ScreenRulerCopyFormat.XamlSize));
    }

    [Fact]
    public void ApplyAxisLock_SnapsHorizontalOrVerticalWhenShiftHeld()
    {
        var start = new ScreenRulerPoint(100, 100);

        var (freePt, freeLock) = ScreenRulerMeasurement.ApplyAxisLock(start, new ScreenRulerPoint(180, 130), shiftHeld: false);
        Assert.Equal(ScreenRulerAxisLock.None, freeLock);
        Assert.Equal(new ScreenRulerPoint(180, 130), freePt);

        var (hPt, hLock) = ScreenRulerMeasurement.ApplyAxisLock(start, new ScreenRulerPoint(180, 130), shiftHeld: true);
        Assert.Equal(ScreenRulerAxisLock.Horizontal, hLock);
        Assert.Equal(new ScreenRulerPoint(180, 100), hPt);

        var (vPt, vLock) = ScreenRulerMeasurement.ApplyAxisLock(start, new ScreenRulerPoint(120, 260), shiftHeld: true);
        Assert.Equal(ScreenRulerAxisLock.Vertical, vLock);
        Assert.Equal(new ScreenRulerPoint(100, 260), vPt);
    }

    [Fact]
    public void AspectRatio_HandlesZeroEdgeAndCommonRatios()
    {
        var flat = new ScreenRulerMeasurement(
            new ScreenRulerPoint(0, 50),
            new ScreenRulerPoint(200, 50),
            axisLock: ScreenRulerAxisLock.Horizontal);
        Assert.Null(flat.AspectRatio);
        Assert.Null(flat.AspectRatioText);
        Assert.Contains("H-lock", flat.DetailSummary);

        var fourThree = new ScreenRulerMeasurement(
            new ScreenRulerPoint(0, 0),
            new ScreenRulerPoint(800, 600));
        Assert.Equal("4:3", fourThree.AspectRatioText);
    }

    [Fact]
    public void Model_CapsSavedMeasurementsAtEightAndIgnoresTinyDrags()
    {
        var model = new ScreenRulerModel(dpiScale: 1.5);
        Assert.Equal(ScreenRulerMetrics.MaxMeasurements, model.MaxMeasurements);

        // Sub-threshold drag is ignored.
        model.BeginDrag(new ScreenRulerPoint(10, 10), shiftHeld: false);
        Assert.Null(model.EndDrag(new ScreenRulerPoint(11, 10), shiftHeld: false));
        Assert.Empty(model.SavedMeasurements);

        for (var i = 1; i <= 10; i++)
        {
            model.BeginDrag(new ScreenRulerPoint(0, 0), shiftHeld: false);
            model.UpdateDrag(new ScreenRulerPoint(i * 10, i * 5), shiftHeld: false);
            Assert.NotNull(model.ActiveMeasurement);
            var recorded = model.EndDrag(new ScreenRulerPoint(i * 10, i * 5), shiftHeld: false);
            Assert.NotNull(recorded);
        }

        Assert.Equal(8, model.SavedMeasurements.Count);
        Assert.Equal(100, model.SavedMeasurements[0].RoundedWidthDip);
        Assert.Equal(30, model.SavedMeasurements[^1].RoundedWidthDip);

        model.ClearSaved();
        Assert.Empty(model.SavedMeasurements);
        Assert.Null(model.CurrentMeasurement);

        model.BeginDrag(new ScreenRulerPoint(5, 5), shiftHeld: true);
        model.Reset();
        Assert.False(model.IsDragging);
        Assert.False(model.IsShiftHeld);
    }

    [Fact]
    public void ScreenRulerAction_MatchesSyntheticEntry()
    {
        var action = ScreenRulerAction.CreateRowAction();
        Assert.True(ScreenRulerAction.IsMatch(action));
        Assert.Equal("Screen Ruler", action.Title);
    }
}
